use ql_core::{DownloadFileError, IntoIoError, LAUNCHER_DIR, download, pt};

/// Gets the java argument to start the authlib injector.
///
/// Authlib Injector allows the game to use alternative
/// authentication methods such as <https://ely.by>.
///
/// This function automatically downloads it from
/// [GitHub](https://github.com/yushijinhun/authlib-injector)
/// and sets it up if not present, and then returns
/// `-javaagent:YOUR_LAUNCHER_DIR/downloads/authlib_injector.jar=ely.by`
pub async fn get_authlib_injector(url: &str) -> Result<String, DownloadFileError> {
    const URL: &str = "https://github.com/yushijinhun/authlib-injector/releases/download/v1.2.8/authlib-injector-1.2.8.jar";

    let dir = LAUNCHER_DIR.join("downloads");
    tokio::fs::create_dir_all(&dir).await.path(&dir)?;

    let path = dir.join("authlib_injector.jar");
    let already_valid = tokio::fs::metadata(&path)
        .await
        .is_ok_and(|m| m.is_file() && m.len() > 0);
    if !already_valid {
        pt!("Downloading authlib-injector...");
        download(URL).path(&path).await?;
    }

    Ok(format!("-javaagent:{}={url}", path.to_string_lossy()))
}
