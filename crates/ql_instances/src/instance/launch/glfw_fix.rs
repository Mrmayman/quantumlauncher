use ql_core::{IntoIoError, IoError, LAUNCHER_DIR, file_utils::exists};

const BYTES: &[u8] =
    include_bytes!("../../../../../assets/binaries/macos_glfw_fix/glfw-icon-fix.jar");

pub async fn agent() -> Result<String, IoError> {
    let file = LAUNCHER_DIR.join("glfw-icon-fix.jar");
    if !exists(&file).await {
        tokio::fs::write(&file, BYTES).await.path(&file)?;
    }
    Ok(format!("-javaagent:{}", file.display()))
}
