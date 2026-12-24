//! Launcher-wide storage for vanilla and Fabric libraries.
//!
//! Libraries used to be stored separately inside every instance. They are
//! now stored once in `LAUNCHER_DIR/libraries`, using the same Maven-like
//! layout as before, so multiple instances can share them.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

use tokio::sync::Mutex;

use crate::{DownloadFileError, IntoIoError, IoError, LAUNCHER_DIR, download, file_utils::exists};

/// The launcher-wide directory where vanilla and Fabric libraries are stored.
#[must_use]
pub fn get_libraries_dir() -> PathBuf {
    LAUNCHER_DIR.join("libraries")
}

/// Downloads a library file into the shared libraries directory.
///
/// - If the file already exists, does nothing.
/// - If another task in this process is already downloading the same file,
///   waits for that download instead of starting a second one.
/// - Downloads to a temporary file and atomically renames it into place, so
///   an interrupted download never leaves a corrupt library behind.
pub async fn download_library_file(url: &str, dest: &Path) -> Result<(), DownloadFileError> {
    download_library_file_inner(url, dest, None, false).await
}

pub async fn download_library_file_with_size(
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
) -> Result<(), DownloadFileError> {
    download_library_file_inner(url, dest, expected_size, false).await
}

/// Like [`download_library_file`], but always downloads the file, even if it
/// already exists. Used by "Reinstall Libraries".
pub async fn redownload_library_file(url: &str, dest: &Path) -> Result<(), DownloadFileError> {
    download_library_file_inner(url, dest, None, true).await
}

pub async fn redownload_library_file_with_size(
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
) -> Result<(), DownloadFileError> {
    download_library_file_inner(url, dest, expected_size, true).await
}

async fn is_valid_existing(dest: &Path, expected_size: Option<u64>) -> bool {
    if !exists(dest).await {
        return false;
    }
    if let Some(expected) = expected_size {
        match tokio::fs::metadata(dest).await {
            Ok(meta) => meta.len() == expected,
            Err(_) => false,
        }
    } else {
        true
    }
}

async fn download_library_file_inner(
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
    force: bool,
) -> Result<(), DownloadFileError> {
    if !force && is_valid_existing(dest, expected_size).await {
        return Ok(());
    }

    let lock = {
        let mut in_flight = IN_FLIGHT.lock().await;
        in_flight
            .entry(dest.to_path_buf())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    };

    let result = download_locked(url, dest, expected_size, force, &lock).await;

    drop(lock);
    let mut in_flight = IN_FLIGHT.lock().await;
    if let Some(entry) = in_flight.get(dest)
        && Arc::strong_count(entry) == 1
    {
        in_flight.remove(dest);
    }

    result
}

async fn download_locked(
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
    force: bool,
    lock: &Mutex<()>,
) -> Result<(), DownloadFileError> {
    let _guard = lock.lock().await;

    if !force && is_valid_existing(dest, expected_size).await {
        return Ok(());
    }

    let parent = dest.parent().ok_or_else(|| IoError::Io {
        error: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "library path has no parent directory",
        ),
        path: dest.to_path_buf(),
    })?;
    tokio::fs::create_dir_all(parent).await.path(parent)?;

    let temp = temp_path(dest);
    _ = tokio::fs::remove_file(&temp).await;

    if let Err(err) = download(url)
        .uncached()
        .path_with_size(&temp, expected_size)
        .await
    {
        _ = tokio::fs::remove_file(&temp).await;
        return Err(err);
    }

    tokio::fs::rename(&temp, dest).await.path(dest)?;
    Ok(())
}

fn temp_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Downloads currently in progress, keyed by destination path.
static IN_FLIGHT: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
