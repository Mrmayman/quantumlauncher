use ql_core::{IntoIoError, IoError, LAUNCHER_DIR};

const BYTES: &[u8] = include_bytes!("../../../../../assets/binaries/glfw_fix/glfw-icon-fix.jar");

pub async fn agent() -> Result<String, IoError> {
    let file = LAUNCHER_DIR.join("glfw-icon-fix.jar");
    let up_to_date = tokio::fs::read(&file)
        .await
        .is_ok_and(|existing| existing == BYTES);

    if !up_to_date {
        tokio::fs::write(&file, BYTES).await.path(&file)?;
    }
    Ok(format!("-javaagent:{}", file.display()))
}
