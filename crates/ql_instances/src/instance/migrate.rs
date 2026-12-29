use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use ql_core::{
    CLASSPATH_SEPARATOR, IntoIoError, IoError, LAUNCHER_DIR, LAUNCHER_VERSION,
    LAUNCHER_VERSION_NAME,
    file_utils::exists,
    info,
    json::{VersionDetails, version::LibraryDownloads},
};

use crate::download::GameDownloader;

use super::launch::{GameLauncher, error::GameLaunchError};

impl GameLauncher {
    pub async fn migrate_old_instances(&mut self) -> Result<(), GameLaunchError> {
        self.cleanup_junk_files().await?;
        self.migrate_libraries().await?;

        let version = self.migrate_get_version().await?;

        self.migrate_natives(&version).await?;
        self.migrate_classpath_to_relative(&version).await?;

        if version <= ver(0, 5, 1) {
            // Force it to download the new version (1.2.8),
            // upgrading from 1.2.5/1.2.7
            let old_authlib_version = LAUNCHER_DIR.join("downloads/authlib_injector.jar");
            _ = tokio::fs::remove_file(&old_authlib_version).await;
        }

        Ok(())
    }

    /// Moves libraries from the old per-instance `libraries` folder into the
    /// launcher-wide `libraries` folder.
    ///
    /// The `natives` folder is left in place because natives are extracted
    /// per-instance. This is a no-op if the old folder doesn't exist.
    async fn migrate_libraries(&self) -> Result<(), GameLaunchError> {
        let old_dir = self.instance_dir.join("libraries");
        if !exists(&old_dir).await {
            return Ok(());
        }

        let new_dir = ql_core::libraries::get_libraries_dir();
        tokio::fs::create_dir_all(&new_dir).await.path(&new_dir)?;

        let mut entries = tokio::fs::read_dir(&old_dir).await.path(&old_dir)?;
        while let Some(entry) = entries.next_entry().await.path(&old_dir)? {
            if entry.file_name().to_str() == Some("natives") {
                continue;
            }

            let src = entry.path();
            let dst = new_dir.join(entry.file_name());
            let file_type = entry.file_type().await.path(&src)?;

            if file_type.is_dir() {
                Box::pin(merge_move_dir(&src, &dst)).await?;
            } else if !exists(&dst).await {
                move_file(&src, &dst).await?;
            } else {
                tokio::fs::remove_file(&src).await.path(&src)?;
            }
        }

        // Only removes the folder if nothing is left.
        _ = tokio::fs::remove_dir(&old_dir).await;
        Ok(())
    }

    /// Gets the `semver::Version` of the launcher from
    /// the last time it was opened. Useful for migration.
    ///
    /// You can compare it with [`LAUNCHER_VERSION`] to
    /// see if the user upgraded to a new version.
    ///
    /// Note: **you can only call this once**
    /// before the version value gets overwritten.
    async fn migrate_get_version(&self) -> Result<semver::Version, GameLaunchError> {
        let launcher_version_path = self.instance_dir.join("launcher_version.txt");
        let mut version = if exists(&launcher_version_path).await {
            tokio::fs::read_to_string(&launcher_version_path)
                .await
                .path(&launcher_version_path)?
        } else {
            // launcher_version.txt was added in v0.2
            // so if it doesn't exist, this is v0.1
            tokio::fs::write(&launcher_version_path, "0.1")
                .await
                .path(&launcher_version_path)?;
            "0.1".to_owned()
        };
        if version.split('.').count() == 2 {
            version.push_str(".0");
        }
        let version = semver::Version::parse(&version)?;
        if version < LAUNCHER_VERSION {
            tokio::fs::write(&launcher_version_path, LAUNCHER_VERSION_NAME)
                .await
                .path(launcher_version_path)?;
        }
        Ok(version)
    }

    /// Download missing native libraries (affects launcher version 0.1 and 0.2)
    async fn migrate_natives(&self, version: &semver::Version) -> Result<(), GameLaunchError> {
        if version < &ver(0, 3, 0) {
            self.migrate_download_missing_native_libs().await?;
        }
        Ok(())
    }

    async fn migrate_classpath_to_relative(
        &self,
        version: &semver::Version,
    ) -> Result<(), GameLaunchError> {
        let v0_4_0 = ver(0, 4, 0);

        let c_path = self.instance_dir.join("forge/classpath.txt");
        if !exists(&c_path).await {
            return Ok(()); // Forge isn't installed
        }

        let sep = CLASSPATH_SEPARATOR.to_string();

        if version < &v0_4_0 {
            info!("Migrating Forge Classpath");
            let classpath = tokio::fs::read_to_string(&c_path).await.path(&c_path)?;

            let new_classpath = classpath
                .split(CLASSPATH_SEPARATOR)
                .map(|item| {
                    // migrate the absolute paths to relative paths, to fix renaming instances
                    if let Some(index) = item
                        .find("forge/libraries")
                        .or_else(|| item.find(r"forge\libraries"))
                    {
                        let substring = &item[index..];
                        format!("../{substring}")
                    } else {
                        item.to_string()
                    }
                })
                .collect::<Vec<String>>()
                .join(&sep);

            tokio::fs::write(&c_path, &new_classpath)
                .await
                .path(&c_path)?;

            let bak_path = self.instance_dir.join("forge/classpath.txt.bak");
            tokio::fs::write(&bak_path, &classpath)
                .await
                .path(&bak_path)?;
        }

        if version <= &v0_4_0 {
            let classpath = tokio::fs::read_to_string(&c_path).await.path(&c_path)?;

            let new_classpath = classpath_v0_3_1_to_v0_4(&classpath);
            tokio::fs::write(&c_path, &new_classpath)
                .await
                .path(&c_path)?;

            let bak_path = self.instance_dir.join("forge/classpath.txt.2.bak");
            tokio::fs::write(&bak_path, &classpath)
                .await
                .path(&bak_path)?;
        }

        Ok(())
    }

    /// Extracts native libraries from an already-downloaded library jar.
    ///
    /// This is only used to migrate from QuantumLauncher
    /// v0.1/0.2 to 0.3 or above.
    async fn migrate_download_missing_native_libs(&self) -> Result<(), GameLaunchError> {
        info!("Downloading missing native libraries");

        for library in &self.version_json.libraries {
            if !library.is_allowed() {
                continue;
            }

            if let Some(LibraryDownloads {
                artifact: Some(artifact),
                ..
            }) = &library.downloads
            {
                let library_path =
                    ql_core::libraries::get_libraries_dir().join(artifact.get_path());
                let library_file = tokio::fs::read(&library_path).await.path(library_path)?;

                let d = GameDownloader::with_existing_instance(
                    VersionDetails::load_from_path(&self.instance_dir).await?,
                    self.instance_dir.clone(),
                    None,
                );

                d.extract_natives_from_jar(library, library_file, artifact)
                    .await?;

                if let Some(url) = library.get_native_url() {
                    d.download_native_classifier(url).await?;
                }
            }
        }

        Ok(())
    }

    /// Old Quantum Launcher versions didn't have
    /// `classpath_entries` for Forge libraries.
    /// So this is just migration to fix a dumb
    /// mistake I made in the past.
    ///
    /// What are `classpath_entries`? Well,
    /// see the comment in [`GameLauncher::get_class_path`]
    /// for more info.
    pub async fn migrate_create_forge_clean_classpath(
        &self,
        forge_classpath: String,
        classpath_entries: &mut HashSet<String>,
        classpath_entries_path: PathBuf,
    ) -> Result<(), GameLaunchError> {
        let forge_libs_dir = self.instance_dir.join("forge/libraries");
        let forge_libs_dir = forge_libs_dir
            .to_str()
            .ok_or(GameLaunchError::PathBufToString(forge_libs_dir.clone()))?;
        let mut temp_forge_classpath_entries = String::new();

        for entry in forge_classpath
            .split(CLASSPATH_SEPARATOR)
            .filter(|n| n.split_whitespace().any(|n| !n.is_empty()))
        {
            let clean_entry = if let Some(rel) = entry
                .strip_prefix(forge_libs_dir)
                .or_else(|| entry.strip_prefix("../forge/libraries"))
                .or_else(|| entry.strip_prefix(r"..\forge\libraries"))
            {
                // /net/minecraftforge/forge/1.21.1-52.0.28/forge-1.21.1-52.0.28-universal.jar
                // -> net.minecraftforge:forge
                transform_path(rel).ok_or(GameLaunchError::ForgeInstallUpgradeTransformPathError)?
            } else if entry.starts_with("../forge/") || entry.starts_with(r"..\forge\") {
                // 1.1 - 1.11.2 built-in forge jar
                "net.minecraftforge:forge".to_owned()
            } else {
                return Err(GameLaunchError::ForgeInstallUpgradeStripPrefixError);
            };

            classpath_entries.insert(clean_entry.clone());
            temp_forge_classpath_entries.push_str(&clean_entry);
            temp_forge_classpath_entries.push('\n');
        }
        tokio::fs::write(&classpath_entries_path, temp_forge_classpath_entries)
            .await
            .path(classpath_entries_path)?;
        Ok(())
    }
}

/// Converts a relative library path into `group:artifact`:
/// `"/net/minecraftforge/forge/1.21.1-52.0.28/forge-1.21.1-52.0.28-universal.jar"`
/// -> `"net.minecraftforge:forge"`
fn transform_path(input: &str) -> Option<String> {
    let components: Vec<&str> = Path::new(input)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();

    if components.len() < 3 {
        return None;
    }

    let meaningful_parts = &components[..components.len() - 2];
    let mut result = meaningful_parts.join(".");
    let last_dot = result.rfind('.')?;
    result.replace_range(last_dot..=last_dot, ":");

    Some(result)
}

fn classpath_v0_3_1_to_v0_4(input: &str) -> String {
    let sep = CLASSPATH_SEPARATOR.to_string();
    let mut parts: Vec<String> = input
        .split(CLASSPATH_SEPARATOR)
        .map(str::to_owned)
        .collect();

    if let Some(first) = parts.get_mut(0)
        && let Some(index) = first
            .find("forge/libraries")
            .or_else(|| first.find(r"forge\libraries"))
    {
        let trimmed = &first[index..];
        *first = format!("../{trimmed}");
    }

    parts.join(&sep)
}

/// Recursively moves `src` into `dst`, merging with an existing `dst`.
///
/// Files that already exist in `dst` are kept, and the duplicate in `src` is
/// removed.
async fn merge_move_dir(src: &Path, dst: &Path) -> Result<(), IoError> {
    if !exists(dst).await {
        if let Some(parent) = dst.parent() {
            tokio::fs::create_dir_all(parent).await.path(parent)?;
        }
        if tokio::fs::rename(src, dst).await.is_ok() {
            return Ok(());
        }
        // Rename can fail across filesystems; fall back to a recursive merge.
        tokio::fs::create_dir_all(dst).await.path(dst)?;
    }

    let mut entries = tokio::fs::read_dir(src).await.path(src)?;
    while let Some(entry) = entries.next_entry().await.path(src)? {
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let file_type = entry.file_type().await.path(&src_path)?;

        if file_type.is_dir() {
            Box::pin(merge_move_dir(&src_path, &dst_path)).await?;
        } else if !exists(&dst_path).await {
            move_file(&src_path, &dst_path).await?;
        } else {
            tokio::fs::remove_file(&src_path).await.path(&src_path)?;
        }
    }

    _ = tokio::fs::remove_dir(src).await;
    Ok(())
}

async fn move_file(src: &Path, dst: &Path) -> Result<(), IoError> {
    if let Some(parent) = dst.parent() {
        tokio::fs::create_dir_all(parent).await.path(parent)?;
    }
    if tokio::fs::rename(src, dst).await.is_err() {
        tokio::fs::copy(src, dst).await.path(src)?;
        tokio::fs::remove_file(src).await.path(src)?;
    }
    Ok(())
}

const fn ver(major: u64, minor: u64, patch: u64) -> semver::Version {
    semver::Version {
        major,
        minor,
        patch,
        pre: semver::Prerelease::EMPTY,
        build: semver::BuildMetadata::EMPTY,
    }
}
