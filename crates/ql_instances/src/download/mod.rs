use std::sync::mpsc::Sender;

use ql_core::{
    DownloadProgress, Instance, IntoIoError, IntoStringError, LAUNCHER_DIR, LAUNCHER_VERSION_NAME,
    ListEntry,
    file_utils::exists,
    info,
    json::{FabricJSON, VersionDetails},
    sanitize_instance_name,
};

mod downloader;
mod libraries;

pub use downloader::DownloadError;
pub(crate) use downloader::GameDownloader;

/// Name of the lockfile created while an instance is being downloaded.
///
/// It is deleted once the download completes successfully, so its
/// presence means the instance is incomplete.
pub const DOWNLOAD_LOCK_FILE: &str = ".ql_download_lock";

/// Returns whether an instance was fully downloaded.
///
/// An instance is considered downloaded if its directory exists and
/// its download lockfile is gone.
#[must_use]
pub async fn is_instance_downloaded(instance: &Instance) -> bool {
    let path = instance.get_instance_path();
    exists(&path).await && !exists(path.join(DOWNLOAD_LOCK_FILE)).await
}

/// Creates a Minecraft instance.
///
/// # Arguments
/// - `instance_name` : Name of the instance (for example: "my cool instance")
/// - `version` : Version of the game to download (for example: "1.21.1", "1.12.2", "b1.7.3", etc.)
/// - `progress_sender` : If you want, you can create an `mpsc::channel()` of [`DownloadProgress`],
///   provide the receiver and keep polling the sender for progress updates. *If not needed, leave as `None`*
/// - `download_assets` : Whether to download the assets. Default: true. Disable this if you want to speed
///   up the download or reduce file size. *Disabling this will make the game completely silent;
///   No sounds or music will play*
///
/// # Returns
/// The instance name that you passed in.
///
/// # Errors
/// Anything and everything in [`DownloadError`].
/// Too vast to pin down.
pub async fn create_instance(
    instance_name: String,
    version: ListEntry,
    progress_sender: Option<Sender<DownloadProgress>>,
    download_assets: bool,
) -> Result<String, DownloadError> {
    let instance_name = sanitize_instance_name(instance_name);
    if instance_name.is_empty() {
        return Err(DownloadError::InvalidName);
    }

    info!(
        "Started creating instance: {instance_name} (version: {}, kind: {})",
        version.name, version.kind
    );

    // An empty asset directory
    if !download_assets {
        let assets_dir = LAUNCHER_DIR.join("assets/null");
        tokio::fs::create_dir_all(&assets_dir)
            .await
            .path(assets_dir)?;
    }

    let mut game_downloader =
        GameDownloader::new(&instance_name, &version, progress_sender).await?;

    tokio::try_join!(
        game_downloader.download_logging_config(),
        game_downloader.download_jar()
    )?;
    game_downloader.download_libraries().await?;
    game_downloader.library_extras().await?;

    if download_assets {
        game_downloader.download_assets().await?;
    }

    game_downloader
        .version_json
        .save_to_dir(&game_downloader.instance_dir)
        .await?;
    game_downloader.create_config_json().await?;

    let version_file_path = LAUNCHER_DIR
        .join("instances")
        .join(&instance_name)
        .join("launcher_version.txt");
    tokio::fs::write(&version_file_path, LAUNCHER_VERSION_NAME)
        .await
        .path(version_file_path)?;

    let mods_dir = LAUNCHER_DIR
        .join("instances")
        .join(&instance_name)
        .join(".minecraft/mods");
    tokio::fs::create_dir_all(&mods_dir).await.path(mods_dir)?;

    game_downloader.remove_lockfile().await?;

    info!("Finished creating instance: {instance_name}");

    Ok(instance_name)
}

pub async fn repeat_stage(
    instance: Instance,
    stage: DownloadProgress,
    sender: Option<Sender<DownloadProgress>>,
) -> Result<(), String> {
    debug_assert!(!instance.is_server());

    info!("Redownloading part of instance ({stage})");
    let instance_dir = instance.get_instance_path();
    let mut downloader = GameDownloader::with_existing_instance(
        VersionDetails::load(&instance).await.strerr()?,
        instance_dir.clone(),
        sender,
    );

    match stage {
        DownloadProgress::DownloadingLibraries { .. } => {
            // Natives are extracted per-instance, so clear them to force a
            // fresh extraction. The shared libraries themselves are kept.
            let natives_dir = instance_dir.join("libraries/natives");
            _ = tokio::fs::remove_dir_all(&natives_dir).await;

            downloader.force_library_redownload = true;
            downloader.download_libraries().await.strerr()?;
            downloader.library_extras().await.strerr()?;

            // Fabric libraries are listed in fabric.json, not the vanilla
            // version JSON, so redownload them separately.
            let fabric_json_path = instance_dir.join("fabric.json");
            if exists(&fabric_json_path).await {
                let json = tokio::fs::read_to_string(&fabric_json_path)
                    .await
                    .path(&fabric_json_path)
                    .strerr()?;
                let fabric_json: FabricJSON = serde_json::from_str(&json).strerr()?;
                let libraries_dir = ql_core::libraries::get_libraries_dir();
                let out_of = fabric_json.libraries.len();

                for (i, library) in fabric_json.libraries.iter().enumerate() {
                    library
                        .download(&libraries_dir, &downloader.version_json)
                        .await
                        .strerr()?;
                    downloader.send_progress(
                        DownloadProgress::DownloadingLibraries {
                            progress: i,
                            out_of,
                        },
                        true,
                    );
                }
            }
        }
        DownloadProgress::DownloadingAssets { .. } => {
            downloader.download_assets().await.strerr()?;
        }
        DownloadProgress::DownloadingJar(_) => {
            downloader.download_jar().await.strerr()?;
        }
        DownloadProgress::DownloadingJsonManifest | DownloadProgress::DownloadingVersionJson => {
            // Can't do anything about that :/
        }
    }
    info!("Finished redownloading");

    Ok(())
}
