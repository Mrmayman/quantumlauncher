use std::time::{Duration, Instant};

use iced::Task;
use ql_auth::{AccountData, AccountType};
use ql_core::IntoStringError;

use crate::{
    menu_renderer::back_to_launch_screen,
    state::{
        AccountMessage, AccountState, AutoSaveKind, Launcher, LittleSkinOauth, MenuLoginAlternate,
        MenuLoginMS, Message, ProgressBar, State,
    },
};

impl Launcher {
    pub fn update_account(&mut self, msg: AccountMessage) -> Task<Message> {
        match msg {
            // Depends on ql_auth::yggdrasil::Error::IncorrectPassword's Display output
            AccountMessage::AltLoginResponse(Err(err)) if err.contains("incorrect password") => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.is_incorrect_password = true;
                    menu.is_loading = false;
                }
            }

            AccountMessage::Response1 { r: Err(err), .. }
            | AccountMessage::Response2(Err(err))
            | AccountMessage::Response3(Err(err))
            | AccountMessage::AltLoginResponse(Err(err)) => {
                self.set_error(err);
            }
            AccountMessage::RefreshComplete(Err(err)) => {
                self.is_launching_game = false;
                self.java_recv = None;
                self.library_recv = None;
                self.set_error(err);
            }
            AccountMessage::Selected(account) => self.account_selected(account),
            AccountMessage::Response1 {
                r: Ok(code),
                is_from_welcome_screen,
            } => {
                return self.account_response_1(code, is_from_welcome_screen);
            }
            AccountMessage::Response2(Ok(token)) => {
                return self.account_response_2(token);
            }
            AccountMessage::Response3(Ok(data)) => {
                return self.account_response_3(data);
            }
            AccountMessage::LogoutCheck => {
                self.state = State::ConfirmAction {
                    msg1: format!("log out of your account: {}", self.accounts.selected),
                    msg2: "You can always log in later".to_owned(),
                    yes: AccountMessage::LogoutConfirm.into(),
                    no: back_to_launch_screen(None),
                }
            }
            AccountMessage::LittleSkinDeviceCodeReady {
                user_code,
                verification_uri,
                expires_in,
                interval,
                device_code,
            } => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.oauth = Some(LittleSkinOauth {
                        // device_code: device_code.clone(),
                        user_code: user_code.clone(),
                        verification_uri: verification_uri.clone(),
                        device_code_expires_at: Instant::now() + Duration::from_secs(expires_in),
                    });
                    menu.is_loading = false;
                }

                // Start polling for token
                let device_code_clone = device_code.clone();
                return Task::perform(
                    ql_auth::yggdrasil::oauth::poll_device_token(
                        device_code_clone,
                        interval,
                        expires_in,
                    ),
                    |resp| match resp {
                        Ok(account) => AccountMessage::AltLoginResponse(Ok(account)).into(),
                        Err(e) => AccountMessage::LittleSkinDeviceCodeError(e.to_string()).into(),
                    },
                );
            }
            AccountMessage::LittleSkinDeviceCodeError(err_msg) => {
                // Depends on ql_auth::alt::OauthError::DeviceCodeExpired's Display output
                if err_msg.contains("device code expired") {
                    if let State::LoginAlternate(menu) = &mut self.state {
                        menu.oauth = None;
                        menu.device_code_error = None;
                    }
                    return self.update_account(AccountMessage::LittleSkinOauthButtonClicked);
                }
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.is_loading = false;
                    menu.device_code_error = Some(err_msg);
                }
            }
            AccountMessage::LogoutConfirm => {
                self.autosave.remove(&AutoSaveKind::LauncherConfig);
                if let Err(err) = self.accounts.logout_confirm(&mut self.config) {
                    self.set_error(err);
                } else {
                    return self.go_to_main_menu(None);
                }
            }
            AccountMessage::RefreshComplete(Ok(data)) => {
                self.accounts.insert(data.clone());
                return Task::batch([self.go_to_main_menu(None), self.launch_game(Some(data))]);
            }

            AccountMessage::OpenMenu {
                is_from_welcome_screen,
                kind,
            } => match kind {
                AccountType::Microsoft => {
                    self.state = State::GenericMessage("Loading Login...".to_owned());
                    return Task::perform(ql_auth::ms::login_1_link(), move |n| {
                        AccountMessage::Response1 {
                            r: n.strerr(),
                            is_from_welcome_screen,
                        }
                        .into()
                    });
                }
                AccountType::ElyBy | AccountType::LittleSkin => {
                    self.state = State::LoginAlternate(MenuLoginAlternate {
                        username: String::new(),
                        password: String::new(),
                        is_loading: false,
                        otp: None,
                        show_password: false,
                        is_from_welcome_screen,
                        is_incorrect_password: false,

                        is_littleskin: matches!(kind, AccountType::LittleSkin),
                        device_code_error: None,
                        oauth: None,
                    });
                }
            },

            AccountMessage::AltUsernameInput(username) => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.username = username;
                }
            }
            AccountMessage::AltPasswordInput(password) => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.password = password;
                }
            }
            AccountMessage::AltOtpInput(otp) => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.otp = Some(otp);
                }
            }
            AccountMessage::AltShowPassword(t) => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.show_password = t;
                }
            }

            AccountMessage::AltLogin => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    if menu.username.trim().is_empty() || menu.password.is_empty() {
                        return Task::none();
                    }
                    menu.is_incorrect_password = false;
                    let mut password = menu.password.clone();
                    if let Some(otp) = &menu.otp
                        && !otp.trim().is_empty()
                    {
                        password.push(':');
                        password.push_str(otp.trim());
                    }
                    menu.is_loading = true;

                    return Task::perform(
                        ql_auth::yggdrasil::login_new(
                            menu.username.trim().to_owned(),
                            password,
                            if menu.is_littleskin {
                                AccountType::LittleSkin
                            } else {
                                AccountType::ElyBy
                            },
                        ),
                        |n| AccountMessage::AltLoginResponse(n.strerr()).into(),
                    );
                }
            }
            AccountMessage::AltLoginResponse(Ok(acc)) => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.is_loading = false;
                    match acc {
                        ql_auth::yggdrasil::Account::Account(data) => {
                            return self.account_response_3(data);
                        }
                        ql_auth::yggdrasil::Account::NeedsOTP => {
                            menu.otp = Some(String::new());
                        }
                    }
                }
            }

            AccountMessage::LittleSkinOauthButtonClicked => {
                if let State::LoginAlternate(menu) = &mut self.state {
                    menu.is_loading = true;
                    menu.is_incorrect_password = false;
                    menu.device_code_error = None;
                }

                return Task::perform(ql_auth::yggdrasil::oauth::request_device_code(), |resp| {
                    Message::Account(match resp {
                        Ok(code) => AccountMessage::LittleSkinDeviceCodeReady {
                            user_code: code.user_code,
                            verification_uri: code.verification_uri,
                            expires_in: code.expires_in,
                            interval: code.interval,
                            device_code: code.device_code,
                        },
                        Err(e) => AccountMessage::LittleSkinDeviceCodeError(e.to_string()),
                    })
                });
            }
        }
        Task::none()
    }

    fn account_selected(&mut self, account: String) {
        if account == AccountState::NEW_ACCOUNT_NAME {
            self.state = State::AccountLogin;
        } else {
            if account != AccountState::OFFLINE_ACCOUNT_NAME {
                self.config.account_selected = Some(account.clone());
            }
            self.accounts.selected = account;
        }
    }

    pub fn account_refresh(&mut self, account: &AccountData) -> Task<Message> {
        match account.account_type {
            AccountType::Microsoft => {
                let (sender, receiver) = std::sync::mpsc::channel();
                self.state = State::AccountLoginProgress(ProgressBar::with_recv(receiver));

                Task::perform(
                    ql_auth::ms::login_refresh(
                        account.username.clone(),
                        account.refresh_token.clone(),
                        Some(sender),
                    ),
                    |n| AccountMessage::RefreshComplete(n.strerr()).into(),
                )
            }
            AccountType::ElyBy | AccountType::LittleSkin => Task::perform(
                ql_auth::yggdrasil::login_refresh(
                    account.username.clone(),
                    account.refresh_token.clone(),
                    account.account_type,
                ),
                |n| AccountMessage::RefreshComplete(n.strerr()).into(),
            ),
        }
    }

    fn account_response_3(&mut self, data: AccountData) -> Task<Message> {
        self.autosave.remove(&AutoSaveKind::LauncherConfig);
        self.accounts.logged_in(&mut self.config, data);
        self.go_to_main_menu(None)
    }

    fn account_response_2(&mut self, token: ql_auth::ms::AuthTokenResponse) -> Task<Message> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.state = State::AccountLoginProgress(ProgressBar::with_recv(receiver));
        Task::perform(ql_auth::ms::login_3_xbox(token, Some(sender), true), |n| {
            AccountMessage::Response3(n.strerr()).into()
        })
    }

    fn account_response_1(
        &mut self,
        code: ql_auth::ms::AuthCodeResponse,
        is_from_welcome_screen: bool,
    ) -> Task<Message> {
        let (task, handle) = Task::perform(ql_auth::ms::login_2_wait(code.clone()), |n| {
            AccountMessage::Response2(n.strerr()).into()
        })
        .abortable();

        self.state = State::LoginMS(MenuLoginMS {
            url: code.verification_uri,
            code: code.user_code,
            is_from_welcome_screen,
            _cancel_handle: handle.abort_on_drop(),
        });

        task
    }
}
