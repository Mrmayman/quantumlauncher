use crate::alt::AccountResponse;

use super::{AccountData, AccountType};
use ql_core::{IntoJsonError, RequestError, info, pt, request::CLIENT_UNCACHED};
use reqwest::StatusCode;
use serde::Serialize;

pub use super::alt::{Account, AccountResponseError, Error};

pub mod oauth;

const CLIENT_ID: &str = "1160";

#[derive(Serialize)]
struct Agent {
    name: &'static str,
    version: u8,
}
const AGENT: Agent = Agent {
    name: "Minecraft",
    version: 1,
};

pub async fn login_new(
    email_or_username: String,
    password: String,
    account_type: AccountType,
) -> Result<Account, Error> {
    if email_or_username.trim().is_empty() || password.is_empty() {
        return Err(Error::EmptyCredentials);
    }
    info!("Logging into {account_type}... ({email_or_username})");
    let mut value = serde_json::json!({
        "username": &email_or_username,
        "password": &password,
        "clientToken": account_type.get_client_id()
    });
    insert_agent_field(account_type, &mut value);

    let url = account_type.yggdrasil_authenticate();
    let response = CLIENT_UNCACHED.post(url).json(&value).send().await?;
    let status = response.status();
    let text = response.text().await?;

    let account_response = match parse_authenticate_response(status, url, text)? {
        AuthenticateResponse::NeedsOtp => return Ok(Account::NeedsOTP),
        AuthenticateResponse::Account(account_response) => account_response,
    };

    let entry = account_type.get_keyring_entry(&email_or_username)?;
    entry.set_password(&account_response.accessToken)?;

    Ok(Account::Account(AccountData {
        access_token: Some(account_response.accessToken.clone()),
        uuid: account_response.selectedProfile.id,

        username: email_or_username,
        nice_username: account_response.selectedProfile.name,

        refresh_token: account_response.accessToken,
        needs_refresh: false,
        account_type,
    }))
}

enum AuthenticateResponse {
    Account(AccountResponse),
    NeedsOtp,
}

fn parse_authenticate_response(
    status: StatusCode,
    url: &str,
    text: String,
) -> Result<AuthenticateResponse, Error> {
    if !status.is_success() {
        if let Ok(res_err) = serde_json::from_str::<AccountResponseError>(&text) {
            let message = res_err.errorMessage.to_lowercase();
            if res_err.error == "ForbiddenOperationException" && message.contains("two factor") {
                return Ok(AuthenticateResponse::NeedsOtp);
            }
            if message.contains("invalid credentials")
                || message.contains("invalid password")
                || (message.contains("incorrect") && message.contains("password"))
                || message.contains("密码错误")
            {
                return Err(Error::IncorrectPassword);
            }
            return Err(Error::Response(res_err));
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(Error::IncorrectPassword);
        }
        if let Ok(url) = reqwest::Url::parse(url) {
            return Err(RequestError::DownloadError { code: status, url }.into());
        }
    }

    let account_response = match serde_json::from_str::<AccountResponse>(&text) {
        Ok(n) => n,
        Err(err) => {
            if let Ok(res_err) = serde_json::from_str::<AccountResponseError>(&text) {
                return Err(Error::Response(res_err));
            }
            return Err(err.json(text).into());
        }
    };
    Ok(AuthenticateResponse::Account(account_response))
}

fn insert_agent_field(account_type: AccountType, value: &mut serde_json::Value) {
    if account_type.yggdrasil_needs_agent_field()
        && let (Some(value), Ok(insert)) = (value.as_object_mut(), serde_json::to_value(AGENT))
    {
        value.insert("agent".to_owned(), insert);
    }
}

pub async fn login_refresh(
    email_or_username: String,
    refresh_token: String,
    account_type: AccountType,
) -> Result<AccountData, Error> {
    pt!("Refreshing {account_type} account...");
    let entry = account_type.get_keyring_entry(&email_or_username)?;

    let mut value = serde_json::json!({
        "accessToken": refresh_token,
        "clientToken": account_type.get_client_id()
    });
    insert_agent_field(account_type, &mut value);
    let url = account_type.yggdrasil_refresh();
    let response = CLIENT_UNCACHED.post(url).json(&value).send().await?;
    let status = response.status();
    let text = response.text().await?;

    if !status.is_success() {
        if let Ok(res_err) = serde_json::from_str::<AccountResponseError>(&text) {
            return Err(Error::Response(res_err));
        }
        if let Ok(url) = reqwest::Url::parse(url) {
            return Err(RequestError::DownloadError { code: status, url }.into());
        }
    }

    let account_response = match serde_json::from_str::<AccountResponse>(&text) {
        Ok(n) => n,
        Err(err) => {
            if let Ok(res_err) = serde_json::from_str::<AccountResponseError>(&text) {
                return Err(Error::Response(res_err));
            }
            return Err(err.json(text).into());
        }
    };
    entry.set_password(&account_response.accessToken)?;

    Ok(AccountData {
        access_token: Some(account_response.accessToken.clone()),
        uuid: account_response.selectedProfile.id,

        username: email_or_username,
        nice_username: account_response.selectedProfile.name,

        refresh_token: account_response.accessToken,
        needs_refresh: false,
        account_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(status: u16, body: &str) -> Result<AuthenticateResponse, Error> {
        parse_authenticate_response(
            StatusCode::from_u16(status).unwrap(),
            "https://authserver.ely.by/auth/authenticate",
            body.to_owned(),
        )
    }

    #[test]
    fn parses_success_response() {
        let body = r#"{
            "accessToken": "token123",
            "clientToken": "quantumlauncher1",
            "selectedProfile": {
                "id": "ffc8fdc95824509e8a57c99b940fb996",
                "name": "ErickSkrauch"
            }
        }"#;
        match parse(200, body).unwrap() {
            AuthenticateResponse::Account(account) => {
                assert_eq!(account.accessToken, "token123");
                assert_eq!(
                    account.selectedProfile.id,
                    "ffc8fdc95824509e8a57c99b940fb996"
                );
                assert_eq!(account.selectedProfile.name, "ErickSkrauch");
            }
            AuthenticateResponse::NeedsOtp => panic!("expected account, got OTP request"),
        }
    }

    #[test]
    fn detects_two_factor_authentication() {
        let body = r#"{
            "error": "ForbiddenOperationException",
            "errorMessage": "Account protected with two factor auth."
        }"#;
        assert!(matches!(
            parse(401, body).unwrap(),
            AuthenticateResponse::NeedsOtp
        ));
    }

    #[test]
    fn detects_incorrect_credentials() {
        let body = r#"{
            "error": "ForbiddenOperationException",
            "errorMessage": "Invalid credentials. Invalid username or password."
        }"#;
        assert!(matches!(parse(401, body), Err(Error::IncorrectPassword)));
    }

    #[test]
    fn detects_incorrect_credentials_littleskin() {
        let body = r#"{
            "error": "ForbiddenOperationException",
            "errorMessage": "用户名或密码错误。Incorrect username or password."
        }"#;
        assert!(matches!(parse(403, body), Err(Error::IncorrectPassword)));
        assert!(matches!(parse(401, body), Err(Error::IncorrectPassword)));
    }

    #[test]
    fn reports_other_api_errors() {
        let body = r#"{
            "error": "IllegalArgumentException",
            "errorMessage": "credentials can not be null."
        }"#;
        match parse(400, body) {
            Err(Error::Response(res_err)) => {
                assert_eq!(res_err.error, "IllegalArgumentException");
            }
            _ => panic!("expected API response error"),
        }
    }
}
