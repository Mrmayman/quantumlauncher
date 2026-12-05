use std::path::{Path, PathBuf};

use ql_core::{eeprintln, print};

pub fn set_terminal(terminal: bool) {
    print::set_config(print::LogConfig {
        terminal,
        file: false,
    });
}

pub fn get_test_dir() -> PathBuf {
    PathBuf::from(file!())
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("QuantumLauncher")
}

pub fn setup_dir(dir: &Path) {
    let logs_dir = dir.join("logs");
    _ = std::fs::remove_dir_all(&logs_dir);
    unsafe {
        std::env::set_var("QL_DIR", dir);
    }
}

pub async fn clean(dir: &Path) {
    if !dir.exists() {
        println!("Nothing to clean");
        return;
    }

    let size = ql_core::clean::size_of_path(dir).await.unwrap_or(0);
    match tokio::fs::remove_dir_all(dir).await {
        Ok(()) => println!("Deleted {}", format_size(size)),
        Err(err) => eeprintln!("Failed to clean: {err}"),
    }
}

#[allow(clippy::cast_precision_loss)]
fn format_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    let bytes = bytes as f64;
    if bytes >= GB {
        format!("{:.2} GB", bytes / GB)
    } else {
        format!("{:.1} MB", bytes / MB)
    }
}
