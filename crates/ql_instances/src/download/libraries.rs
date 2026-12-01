use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::Mutex,
};

use owo_colors::OwoColorize;
use ql_core::{
    DownloadProgress, IntoIoError, IoError, download, err, file_utils, info,
    json::version::{Arch, Library, LibraryDownloadArtifact},
    pt,
};
use tokio::fs;

use super::{DownloadError, GameDownloader};

const MACOS_X64_LWJGL_294: &str = "https://libraries.minecraft.net/org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-osx.jar";
const MACOS_ARM_LWJGL_294: &str = "https://github.com/Dungeons-Guide/lwjgl/releases/download/2.9.4-20150209-mmachina.2-syeyoung.1/lwjgl-platform-2.9.4-nightly-20150209-natives-osx-arm64.jar";

impl GameDownloader {
    pub async fn download_libraries(&mut self) -> Result<(), DownloadError> {
        info!("Downloading libraries");
        self.prepare_library_directories().await?;

        let total_libraries = self.version_json.libraries.len();
        let num_library = Mutex::new(0);

        let results = self
            .version_json
            .libraries
            .iter()
            .map(|lib| self.download_library_fn(lib, &num_library, total_libraries));

        // (a) Synchronous downloader. WAY slower,
        // but easier to debug/inspect,
        // if you're working on the library downloader

        // for job in results {
        //     job.await?;
        // }

        // (b) Concurrent downloader, downloads multiple libs at the same time
        // WAY faster but harder to debug/inspect
        _ = ql_core::do_jobs(results).await?;

        self.cleanup_junk().await;

        Ok(())
    }

    async fn cleanup_junk(&self) {
        let natives_dir = self.instance_dir.join("libraries/natives");
        _ = fs::remove_dir_all(natives_dir.join("META-INF")).await;
        _ = fs::remove_file(natives_dir.join("INDEX.LIST")).await;
        _ = fs::remove_file(natives_dir.join("MANIFEST.MF")).await;

        if let Err(err) = finalize_natives_directory(&natives_dir, &natives_dir).await {
            err!("While cleaning up libraries/natives/: {err}");
        }
    }

    async fn download_library_fn(
        &self,
        library: &Library,
        library_i: &Mutex<usize>,
        library_len: usize,
    ) -> Result<(), DownloadError> {
        if !library.is_allowed() {
            pt!("{} {library:?}", "Skipping".underline());
            return Ok(());
        }

        self.download_library(library, None).await?;

        {
            let mut library_i = library_i.lock().unwrap();
            self.send_progress(
                DownloadProgress::DownloadingLibraries {
                    progress: *library_i,
                    out_of: library_len,
                },
                true,
            );
            *library_i += 1;
        }

        Ok(())
    }

    async fn prepare_library_directories(&self) -> Result<(), IoError> {
        let library_path = self.instance_dir.join("libraries");
        fs::create_dir_all(&library_path)
            .await
            .path(&library_path)?;
        let natives_path = library_path.join("natives");
        fs::create_dir_all(&natives_path).await.path(natives_path)?;
        Ok(())
    }

    pub async fn download_library(
        &self,
        library: &Library,
        artifact_fallback: Option<&LibraryDownloadArtifact>,
    ) -> Result<(), DownloadError> {
        let libraries_dir = self.instance_dir.join("libraries");

        let artifact = library
            .downloads
            .as_ref()
            .and_then(|d| d.artifact.as_ref())
            .or(artifact_fallback);

        // 1. Download the main artifact, extracting natives from it if needed.
        if let Some(artifact) = artifact {
            self.download_library_artifact(library, &libraries_dir, artifact)
                .await?;
        }

        // 2. Download and extract the native classifier (lwjgl2 / theofficialgman).
        if let Some(url) = library.get_native_url() {
            self.download_native_classifier(url).await?;
        }

        Ok(())
    }

    async fn download_library_artifact(
        &self,
        library: &Library,
        libraries_dir: &Path,
        artifact: &LibraryDownloadArtifact,
    ) -> Result<(), DownloadError> {
        pt!(
            "{} {}:\n  {}",
            "Downloading".underline(),
            library.name.as_deref().unwrap_or_default(),
            artifact.url.bright_black()
        );
        let jar_file = self
            .download_library_normal(artifact, libraries_dir)
            .await?;

        self.extract_natives_from_jar(library, jar_file, artifact)
            .await?;
        Ok(())
    }

    async fn download_library_normal(
        &self,
        artifact: &LibraryDownloadArtifact,
        libraries_dir: &Path,
    ) -> Result<Vec<u8>, DownloadError> {
        let lib_file_path = libraries_dir.join(PathBuf::from(artifact.get_path()));

        let lib_dir_path = lib_file_path
            .parent()
            .expect(
                "Downloaded java library does not have parent module like the sun in com.sun.java",
            )
            .to_path_buf();

        fs::create_dir_all(&lib_dir_path).await.path(lib_dir_path)?;
        let library_downloaded = file_utils::download_file_to_bytes(&artifact.url, false).await?;

        fs::write(&lib_file_path, &library_downloaded)
            .await
            .path(lib_file_path)?;

        Ok(library_downloaded)
    }

    pub(crate) async fn download_native_classifier(
        &self,
        url: String,
    ) -> Result<(), DownloadError> {
        pt!(
            "  Natives ({}):\n    {}",
            "2: .natives".purple(),
            url.bright_black()
        );
        self.extract_file(url).await
    }

    async fn extract_file(&self, mut url: String) -> Result<(), DownloadError> {
        if url
            == "https://github.com/theofficialgman/lwjgl3-binaries-arm64/raw/lwjgl-3.1.6/lwjgl-jemalloc-natives-linux.jar"
        {
            "https://github.com/theofficialgman/lwjgl3-binaries-arm64/raw/lwjgl-3.1.6/lwjgl-jemalloc-patched-natives-linux-arm64.jar".clone_into(&mut url);
        }
        if (cfg!(target_arch = "aarch64") && url == MACOS_X64_LWJGL_294)
            || url
                == "https://github.com/MinecraftMachina/lwjgl/releases/download/2.9.4-20150209-mmachina.2/lwjgl-platform-2.9.4-nightly-20150209-natives-osx.jar"
        {
            MACOS_ARM_LWJGL_294.clone_into(&mut url);
        }

        #[cfg(any(
            feature = "simulate_linux_arm64",
            all(target_os = "linux", target_arch = "aarch64")
        ))]
        if url.ends_with("lwjgl-core-natives-linux.jar") {
            url = url.replace(
                "lwjgl-core-natives-linux.jar",
                "lwjgl-natives-linux-arm64.jar",
            );
        }

        if !self
            .already_downloaded_natives
            .lock()
            .await
            .insert(url.clone())
        {
            return Ok(());
        }
        let file_bytes = match download(&url).bytes().await {
            Ok(n) => n,
            #[cfg(any(
                all(target_os = "linux", target_arch = "aarch64"),
                feature = "simulate_linux_arm64"
            ))]
            Err(ql_core::RequestError::DownloadError { code, .. }) if code.as_u16() == 404 => {
                download(&url.replace("linux.jar", "linux-arm64.jar"))
                    .bytes()
                    .await?
            }
            Err(err) => Err(err)?,
        };

        let extract_path = self.instance_dir.join("libraries/natives");
        file_utils::extract_zip_archive_filtered(
            Cursor::new(file_bytes),
            &extract_path,
            true,
            move |p| !p.starts_with("META-INF"),
        )
        .await
        .map_err(|n| DownloadError::NativesExtractError(n, url.clone()))?;
        Ok(())
    }

    /// Extracts native libraries from an already-downloaded library jar.
    ///
    /// There are two formats to handle:
    /// - lwjgl2-style libraries, whose main jar contains the natives.
    /// - lwjgl3-style native variants, where the artifact itself is the
    ///   native jar.
    pub(crate) async fn extract_natives_from_jar(
        &self,
        library: &Library,
        jar_file: Vec<u8>,
        artifact: &LibraryDownloadArtifact,
    ) -> Result<(), DownloadError> {
        let name = library.name.as_deref().unwrap_or_default();
        let natives_path = self.instance_dir.join("libraries/natives");

        // lwjgl2-style: the main jar may contain the natives.
        if library.has_native_for_platform() {
            // TODO: Somehow obtain aarch64 natives for ca.weblite:java-objc-bridge:1.0.0
            // Bridge 1.1 has them but 1.0 doesn't
            if name != "ca.weblite:java-objc-bridge:1.0.0" {
                pt!(
                    "  Natives ({}): {}",
                    "1: main jar".cyan(),
                    name.bright_black()
                );

                if let Err(err) =
                    file_utils::extract_zip_archive(Cursor::new(jar_file), &natives_path, true)
                        .await
                {
                    err!("Couldn't extract main jar: {err}");
                }
            }
            return Ok(());
        }

        // lwjgl3-style: the artifact itself is a native jar.
        if name.contains("native") && Arch::current().matches_name(name) {
            pt!(
                "  Natives ({}): {}",
                "3: based on name".yellow(),
                name.bright_black()
            );
            self.extract_file(artifact.url.clone()).await?;
        }

        Ok(())
    }
}

async fn finalize_natives_directory(dir: &Path, root: &Path) -> Result<(), IoError> {
    async fn is_dir_empty(dir: &Path) -> Result<bool, IoError> {
        let mut entries = fs::read_dir(dir).await.path(dir)?;
        Ok(entries.next_entry().await.path(dir)?.is_none())
    }

    const NATIVE_EXTENSIONS: &[&str] = &["dylib", "so", "dll"];

    let mut entries = fs::read_dir(dir).await.path(dir)?;

    let is_root = dir == root;

    while let Some(entry) = entries.next_entry().await.path(dir)? {
        let path = entry.path();
        let file_type = entry.file_type().await.path(&path)?;

        if file_type.is_dir() {
            Box::pin(finalize_natives_directory(&path, root)).await?;

            // After recursing, try to remove if empty
            if is_dir_empty(&path).await? {
                fs::remove_dir(&path).await.path(path)?;
            }
        } else if file_type.is_file() {
            let Some(extension) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            // Check if `.class` file
            if extension.eq_ignore_ascii_case("class") {
                fs::remove_file(&path).await.path(path)?;
            // Check if native library
            } else if !is_root
                && (NATIVE_EXTENSIONS
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(extension)))
            {
                // Move to the root of the natives directory, since LWJGL expects that
                // (Hopefully fixes macOS ARM crashes).
                if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                    let new_path = root.join(file_name);
                    fs::rename(&path, &new_path).await.path(&new_path)?;
                }
            }
        }
    }

    Ok(())
}
