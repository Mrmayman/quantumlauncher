use error::Is404NotFound;
use owo_colors::OwoColorize;
use ql_core::{
    CLASSPATH_SEPARATOR, GenericProgress, Instance, InstanceKind, IntoIoError, IntoJsonError,
    IoError, Loader, Progress, do_jobs, download, err, info,
    json::{
        VersionDetails,
        forge::{ForgeDetailsJson, ForgeInstallProfile, ForgeVersionsJson, JsonDetailsLibrary},
        instance_config::ModTypeInfo,
    },
    pt,
};
use ql_java_handler::{JAVA, JavaVersion, get_java_binary};
use std::{
    future::Future,
    io::Cursor,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::Sender,
    },
};
use tokio::{fs, process::Command};

use crate::loaders::{FORGE_INSTALLER_CLIENT, FORGE_INSTALLER_SERVER, change_instance_type};

mod error;
mod server;
pub use server::install_server;
mod uninstall;

pub use error::ForgeInstallError;
pub use uninstall::uninstall;

struct ForgeInstaller {
    f_progress: Option<Sender<ForgeInstallProgress>>,

    version: String,
    norm_forge_version: String,
    short_version: String,
    mc_branch_version: String,
    major_version: usize,

    instance_dir: PathBuf,
    forge_dir: PathBuf,
    kind: InstanceKind,
    version_json: VersionDetails,
}

impl ForgeInstaller {
    async fn delete(&self, path: &str) -> Result<(), IoError> {
        let delete_path = self.forge_dir.join(path);
        if fs::try_exists(&delete_path).await.path(&delete_path)? {
            fs::remove_file(&delete_path).await.path(delete_path)?;
        }
        Ok(())
    }

    async fn new(
        forge_version: Option<String>, // example: "11.15.1.2318" for 1.8.9
        f_progress: Option<Sender<ForgeInstallProgress>>,
        instance: Instance,
    ) -> Result<Self, ForgeInstallError> {
        let instance_dir = instance.get_instance_path();
        let forge_dir = if instance.is_server() {
            instance_dir.clone()
        } else {
            get_forge_dir(&instance_dir).await?
        };

        let version_json = VersionDetails::load(&instance).await?;
        let minecraft_version = version_json.get_id();

        create_mods_dir(&instance_dir).await?;

        pt!("Downloading JSON");
        if let Some(progress) = &f_progress {
            let _ = progress.send(ForgeInstallProgress::P2DownloadingJson);
        }

        let version = if let Some(n) = forge_version {
            n
        } else {
            get_forge_version(&minecraft_version).await?
        };

        pt!("{}: {version}", "Version".underline());

        let norm_version = {
            let number_of_full_stops = minecraft_version.chars().filter(|c| *c == '.').count();
            if number_of_full_stops == 1 {
                format!("{minecraft_version}.0")
            } else {
                minecraft_version.clone().into_owned()
            }
        };
        let short_version = format!("{minecraft_version}-{version}");
        let norm_forge_version = format!("{short_version}-{norm_version}");
        let mc_branch_version = format!("{short_version}-mc{}", minecraft_version.replace('.', ""));
        let major_version: usize = version.split('.').next().unwrap_or(&version).parse()?;

        Ok(Self {
            f_progress,

            version,
            norm_forge_version,
            short_version,
            mc_branch_version,
            major_version,

            instance_dir,
            forge_dir,
            kind: instance.kind,
            version_json,
        })
    }

    async fn download_forge_installer(
        &self,
    ) -> Result<(Vec<u8>, String, PathBuf), ForgeInstallError> {
        let (file_type, file_type_flipped) =
            if self.major_version < 14 && matches!(self.kind, InstanceKind::Client) {
                ("universal", "installer")
            } else {
                ("installer", "universal")
            };

        info!("Downloading Installer");

        let (installer_file, installer_name) = self.try_downloading_from_urls(&[
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type}.jar", ver = self.short_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type}.jar", ver = self.norm_forge_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type}.jar", ver = self.mc_branch_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type_flipped}.jar", ver = self.short_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type_flipped}.jar", ver = self.norm_forge_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{ver}/forge-{ver}-{file_type_flipped}.jar", ver = self.mc_branch_version),
            // Minecraft 1.1 to 1.5.1: Install as jarmod
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{}/forge-{}-client.zip", self.short_version, self.short_version),
            &format!("https://files.minecraftforge.net/maven/net/minecraftforge/forge/{}/forge-{}-client.zip", self.norm_forge_version, self.norm_forge_version),
            // TODO: Use <https://maven.minecraftforge.net/net/minecraftforge/forge/1.5.2-7.8.1.738/forge-1.5.2-7.8.1.738-installer.jar>
            &format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{}/forge-{}-universal.zip", self.short_version, self.short_version),
            &format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{}/forge-{}-universal.zip", self.norm_forge_version, self.norm_forge_version),
        ]).await?;

        let installer_path = self.forge_dir.join(&installer_name);
        fs::write(&installer_path, &installer_file)
            .await
            .path(&installer_path)?;
        Ok((installer_file, installer_name, installer_path))
    }

    fn send_progress(&self, message: ForgeInstallProgress) {
        if let Some(progress) = &self.f_progress {
            let _ = progress.send(message);
        }
    }

    async fn try_downloading_from_urls(
        &self,
        urls: &[&str],
    ) -> Result<(Vec<u8>, String), ForgeInstallError> {
        let num_urls = urls.len();
        for (i, url) in urls.iter().enumerate() {
            match download(url)
                .bytes_with_progress(|percent| {
                    self.send_progress(ForgeInstallProgress::P3DownloadingInstaller(percent));
                })
                .await
            {
                Ok(file) => {
                    pt!("{}: {}", "Url".underline(), url.bright_black());
                    let filename = url
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("forge-installer.jar")
                        .to_owned();
                    return Ok((file, filename));
                }
                Err(err) if err.is_not_found() && i + 1 < num_urls => continue,
                Err(err) => return Err(ForgeInstallError::Request(err)),
            }
        }
        Err(ForgeInstallError::NoForgeVersionFound)
    }

    async fn run_installer_and_get_classpath(
        &self,
        installer_name: &str,
        j_progress: Option<&Sender<GenericProgress>>,
    ) -> Result<(PathBuf, String), ForgeInstallError> {
        let libraries_dir = self.forge_dir.join("libraries");
        fs::create_dir_all(&libraries_dir)
            .await
            .path(&libraries_dir)?;

        let classpath = if self.major_version >= 14 {
            // 1.12+
            self.run_installer(j_progress, installer_name).await?;

            if self.major_version < 39 {
                // 1.12 - 1.18
                format!(
                    "../forge/libraries/net/minecraftforge/forge/{}/forge-{}.jar{CLASSPATH_SEPARATOR}",
                    self.short_version, self.short_version
                )
            } else {
                // 1.18.1+
                String::new()
            }
        } else {
            // 1.1 - 1.11.2
            format!("../forge/{installer_name}{CLASSPATH_SEPARATOR}")
        };
        Ok((libraries_dir, classpath))
    }

    async fn run_installer(
        &self,
        j_progress: Option<&Sender<GenericProgress>>,
        installer_name: &str,
    ) -> Result<(), ForgeInstallError> {
        let installer = match self.kind {
            InstanceKind::Client => FORGE_INSTALLER_CLIENT,
            InstanceKind::Server => FORGE_INSTALLER_SERVER,
        };
        let installer_class = self.forge_dir.join("ForgeInstaller.class");
        fs::write(&installer_class, installer)
            .await
            .path(installer_class)?;

        self.run_installer_create_garbage_files().await?;

        // Pre-seed forge/versions/<mc_id>/<mc_id>.jar so Forge's ClientInstall
        // doesn't hit piston-meta.mojang.com to re-download the vanilla client jar.
        if matches!(self.kind, InstanceKind::Client) {
            let mc_id = self.version_json.get_id();
            let vanilla_src =
                ql_core::get_jar_path(&self.version_json, &self.instance_dir, None, None);
            let vanilla_dest = self
                .forge_dir
                .join("versions")
                .join(&*mc_id)
                .join(format!("{mc_id}.jar"));

            if fs::metadata(&vanilla_src).await.is_ok_and(|m| m.len() > 0)
                && !fs::try_exists(&vanilla_dest).await.path(&vanilla_dest)?
            {
                if let Some(parent) = vanilla_dest.parent() {
                    fs::create_dir_all(parent).await.path(parent)?;
                }
                if fs::hard_link(&vanilla_src, &vanilla_dest).await.is_err() {
                    fs::copy(&vanilla_src, &vanilla_dest)
                        .await
                        .path(&vanilla_dest)?;
                }
            }
        }

        let java_version = if cfg!(target_os = "windows") {
            // WTF: No clue why this is needed, but it won't work without this.
            // Hey, that's what you get for not using PrismLauncher!
            self.version_json
                .javaVersion
                .clone()
                .map_or(JavaVersion::Java8, JavaVersion::from)
        } else {
            JavaVersion::Java8
        };

        self.run_installer_with_java(j_progress, installer_name, java_version, true, 2)
            .await?;

        self.delete("ForgeInstaller.class").await?;
        if matches!(self.kind, InstanceKind::Client) {
            self.delete("launcher_profiles.json").await?;
            self.delete("launcher_profiles_microsoft_store.json")
                .await?;
            let versions_dir = self.forge_dir.join("versions");
            if fs::try_exists(&versions_dir).await.path(&versions_dir)? {
                fs::remove_dir_all(&versions_dir)
                    .await
                    .path(&versions_dir)?;
            }
        }

        Ok(())
    }

    fn run_installer_with_java<'a>(
        &'a self,
        j_progress: Option<&'a Sender<GenericProgress>>,
        installer_name: &'a str,
        java_version: JavaVersion,
        allow_fallback: bool,
        network_retries_left: u8,
    ) -> Pin<Box<dyn Future<Output = Result<(), ForgeInstallError>> + Send + 'a>> {
        Box::pin(async move {
            let java_path = get_java_binary(java_version, JAVA, j_progress).await?;
            info!("Running Installer...");
            self.send_progress(ForgeInstallProgress::P4RunningInstaller);
            pt!(
                "{}: {:?}",
                "Install Path".underline(),
                self.forge_dir.bright_black()
            );

            let mut command = Command::new(&java_path);
            command
                .args([
                    "-Duser.timezone=GMT",
                    "-cp",
                    &format!("{installer_name}{CLASSPATH_SEPARATOR}."),
                    "ForgeInstaller",
                ])
                .current_dir(&self.forge_dir);

            let output = command.output().await.path(java_path)?;
            if !output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

                if allow_fallback
                    && (stderr.contains("UnsupportedClassVersionError")
                        || stdout.contains("UnsupportedClassVersionError"))
                {
                    let fallback_java = self
                        .version_json
                        .javaVersion
                        .clone()
                        .map_or(JavaVersion::Java21, JavaVersion::from);
                    if fallback_java != java_version {
                        info!(
                            "Installer rejected {java_version:?}, retrying with {fallback_java:?}..."
                        );
                        return self
                            .run_installer_with_java(
                                j_progress,
                                installer_name,
                                fallback_java,
                                false,
                                network_retries_left,
                            )
                            .await;
                    }
                }

                if allow_fallback
                    && java_version != JavaVersion::Java8
                    && (stdout.contains("Processor failed, invalid outputs")
                        || stderr.contains("Processor failed, invalid outputs"))
                {
                    info!(
                        "Processor checksum mismatch on {java_version:?}, retrying with Java 8..."
                    );
                    return self
                        .run_installer_with_java(
                            j_progress,
                            installer_name,
                            JavaVersion::Java8,
                            false,
                            network_retries_left,
                        )
                        .await;
                }

                if network_retries_left > 0
                    && (stderr.contains("SocketTimeoutException")
                        || stderr.contains("ConnectException")
                        || stderr.contains("SocketException"))
                {
                    let delay_secs = u64::from(3 - network_retries_left);
                    info!(
                        "Installer hit a transient network error, retrying in {delay_secs}s ({network_retries_left} retries left)..."
                    );
                    tokio::time::sleep(std::time::Duration::from_secs(delay_secs)).await;
                    return self
                        .run_installer_with_java(
                            j_progress,
                            installer_name,
                            java_version,
                            allow_fallback,
                            network_retries_left - 1,
                        )
                        .await;
                }

                return Err(ForgeInstallError::InstallerError(stdout, stderr));
            }
            Ok(())
        })
    }

    async fn run_installer_create_garbage_files(&self) -> Result<(), ForgeInstallError> {
        if matches!(self.kind, InstanceKind::Client) {
            let launcher_profiles_json_path = self.forge_dir.join("launcher_profiles.json");
            fs::write(&launcher_profiles_json_path, "{}")
                .await
                .path(launcher_profiles_json_path)?;
            let launcher_profiles_json_microsoft_store_path = self
                .forge_dir
                .join("launcher_profiles_microsoft_store.json");
            fs::write(&launcher_profiles_json_microsoft_store_path, "{}")
                .await
                .path(launcher_profiles_json_microsoft_store_path)?;
        }
        Ok(())
    }

    fn get_forge_json(
        &self,
        installer_file: &[u8],
    ) -> Result<(ForgeDetailsJson, String), ForgeInstallError> {
        let mut zip = zip::ZipArchive::new(Cursor::new(installer_file))?;

        if let Ok(mut file) = zip.by_name("version.json") {
            let forge_json = std::io::read_to_string(&mut file);
            let forge_json = forge_json
                .map_err(|n| ForgeInstallError::ZipIoError(n, "version.json".to_owned()))?;

            let forge_json_parsed: ForgeDetailsJson =
                serde_json::from_str(&forge_json).json(forge_json.clone())?;

            return Ok((forge_json_parsed, forge_json));
        }
        if let Ok(mut file) = zip.by_name("install_profile.json") {
            let forge_json = std::io::read_to_string(&mut file);
            let forge_json = forge_json
                .map_err(|n| ForgeInstallError::ZipIoError(n, "install_profile.json".to_owned()))?;

            return if let Ok(forge_json_parsed) = serde_json::from_str(&forge_json) {
                let forge_json_parsed: ForgeInstallProfile = forge_json_parsed;

                let to_string = serde_json::to_string(&forge_json_parsed.versionInfo)
                    .unwrap_or(forge_json.clone());
                Ok((forge_json_parsed.versionInfo, to_string))
            } else {
                let forge_json_parsed: ForgeDetailsJson =
                    serde_json::from_str(&forge_json).json(forge_json.clone())?;
                Ok((forge_json_parsed, forge_json))
            };
        }
        Err(ForgeInstallError::NoInstallJson(
            self.version_json.get_id().into_owned(),
        ))
    }

    async fn download_library(
        &self,
        idx: usize,
        library: JsonDetailsLibrary,
        library_i: &AtomicUsize,
        num_libraries: usize,
        libraries_dir: &Path,
        results: &Mutex<Vec<Option<(String, String)>>>,
    ) -> Result<(), ForgeInstallError> {
        let parts: Vec<&str> = library.name.split(':').collect();
        if parts.len() < 3 {
            err!("Invalid library coordinate '{}', skipping...", library.name);
            return Ok(());
        }
        let class = parts[0];
        let lib = parts[1];
        let ver_and_ext = parts[2];
        let classifier_and_ext = parts.get(3).copied();

        if class == "net.minecraftforge" && lib == "forge" && self.major_version < 49 {
            pt!("(_/{num_libraries}): built-in forge library, skipping...");
            return Ok(());
        }

        let (file, path) =
            Self::get_filename_and_path(lib, ver_and_ext, classifier_and_ext, &library, class)?;

        let url = if let Some(downloads) = &library.downloads {
            downloads.artifact.url.clone()
        } else {
            let baseurl = library
                .url
                .as_deref()
                .unwrap_or("https://libraries.minecraft.net/");
            let baseurl = if baseurl.ends_with('/') {
                baseurl.to_owned()
            } else {
                format!("{baseurl}/")
            };
            format!("{baseurl}{path}/{file}")
        };

        let lib_dir_path = libraries_dir.join(&path);
        fs::create_dir_all(&lib_dir_path)
            .await
            .path(&lib_dir_path)?;

        let dest = lib_dir_path.join(&file);
        let already_valid = fs::metadata(&dest).await.is_ok_and(|m| m.len() > 0);
        if !already_valid {
            if url.is_empty() {
                pt!(
                    "(_/{num_libraries}): local-only library '{}' missing, skipping...",
                    library.name
                );
                return Ok(());
            }
            let result = download(&url).path(&dest).await;
            if result.is_not_found() {
                err!("Error 404 not found ({url}). Skipping...");
                return Ok(());
            }
            result?;
        }

        let i = library_i.fetch_add(1, Ordering::Relaxed) + 1;
        pt!("({i}/{num_libraries}): {}", library.name.bright_black());

        self.send_progress(ForgeInstallProgress::P5DownloadingLibrary {
            num: i,
            out_of: num_libraries,
        });

        let classpath_item = format!("../forge/libraries/{path}/{file}{CLASSPATH_SEPARATOR}");
        let clean_item = format!("{class}:{lib}");
        results.lock().unwrap()[idx] = Some((classpath_item, clean_item));

        Ok(())
    }

    fn get_filename_and_path(
        lib: &str,
        ver_and_ext: &str,
        classifier_and_ext: Option<&str>,
        library: &JsonDetailsLibrary,
        class: &str,
    ) -> Result<(String, String), ForgeInstallError> {
        let (file, path) = if let Some(downloads) = &library.downloads {
            let artifact_path = PathBuf::from(&downloads.artifact.path);
            let parent = artifact_path
                .parent()
                .ok_or(ForgeInstallError::LibraryParentError)?
                .to_owned();
            let file_name = artifact_path
                .file_name()
                .ok_or(ForgeInstallError::LibraryParentError)?
                .to_string_lossy()
                .to_string();
            (
                file_name,
                parent
                    .to_str()
                    .ok_or(ForgeInstallError::PathBufToStr(parent.clone()))?
                    .to_owned(),
            )
        } else {
            let (ver, ver_ext) = ver_and_ext
                .split_once('@')
                .map_or((ver_and_ext, None), |(v, e)| (v, Some(e)));
            let (classifier, ext) = match classifier_and_ext {
                Some(c) => match c.split_once('@') {
                    Some((cls, e)) => (Some(cls), e),
                    None => (Some(c), ver_ext.unwrap_or("jar")),
                },
                None => (None, ver_ext.unwrap_or("jar")),
            };

            let file = match classifier {
                Some(cls) if !cls.is_empty() => format!("{lib}-{ver}-{cls}.{ext}"),
                _ => format!("{lib}-{ver}.{ext}"),
            };
            (file, format!("{}/{lib}/{ver}", class.replace('.', "/")))
        };
        Ok((file, path))
    }
}

async fn get_forge_version(minecraft_version: &str) -> Result<String, ForgeInstallError> {
    let json = ForgeVersionsJson::download().await?;
    let version = json
        .get_forge_version(minecraft_version)
        .ok_or(ForgeInstallError::NoForgeVersionFound)?;
    Ok(version)
}

async fn get_forge_dir(instance_dir: &Path) -> Result<PathBuf, ForgeInstallError> {
    let forge_dir = instance_dir.join("forge");
    fs::create_dir_all(&forge_dir).await.path(&forge_dir)?;
    Ok(forge_dir)
}

async fn create_mods_dir(instance_dir: &Path) -> Result<(), ForgeInstallError> {
    let mods_dir_path = instance_dir.join(".minecraft/mods");
    fs::create_dir_all(&mods_dir_path)
        .await
        .path(mods_dir_path)?;
    Ok(())
}

pub async fn install(
    forge_version: Option<String>, // example: "11.15.1.2318" for 1.8.9
    instance: Instance,
    f_progress: Option<Sender<ForgeInstallProgress>>,
    j_progress: Option<Sender<GenericProgress>>,
) -> Result<(), ForgeInstallError> {
    match instance.kind {
        InstanceKind::Client => {
            install_client(forge_version, instance, f_progress, j_progress).await
        }
        InstanceKind::Server => {
            install_server(forge_version, instance, j_progress, f_progress).await
        }
    }
}

#[derive(Default, Clone, Copy)]
pub enum ForgeInstallProgress {
    #[default]
    P1Start,
    P2DownloadingJson,
    P3DownloadingInstaller(f32),
    P4RunningInstaller,
    P5DownloadingLibrary {
        num: usize,
        out_of: usize,
    },
    P6Done,
}

impl Progress for ForgeInstallProgress {
    fn get_num(&self) -> f32 {
        match self {
            ForgeInstallProgress::P1Start | ForgeInstallProgress::P2DownloadingJson => 0.0,
            ForgeInstallProgress::P3DownloadingInstaller(percent) => 1.0 + (*percent / 50.0),
            ForgeInstallProgress::P4RunningInstaller => 3.0,
            ForgeInstallProgress::P5DownloadingLibrary { num, out_of } => {
                if *out_of == 0 {
                    7.0
                } else {
                    5.0 + (*num as f32 * 2.0 / *out_of as f32)
                }
            }
            ForgeInstallProgress::P6Done => 8.0,
        }
    }

    fn get_message(&self) -> Option<String> {
        Some(match self {
            ForgeInstallProgress::P1Start => "Installing forge...".to_owned(),
            ForgeInstallProgress::P2DownloadingJson => "Downloading JSON".to_owned(),
            ForgeInstallProgress::P3DownloadingInstaller(percent) => {
                format!("Downloading installer: {percent:.0}%")
            }
            ForgeInstallProgress::P4RunningInstaller => {
                "Running Installer (this might take a while)".to_owned()
            }
            ForgeInstallProgress::P5DownloadingLibrary { num, out_of } => {
                format!("Downloading Library ({num}/{out_of})")
            }
            ForgeInstallProgress::P6Done => "Done!".to_owned(),
        })
    }

    fn total() -> f32 {
        8.0
    }
}

pub async fn install_client(
    forge_version: Option<String>,
    instance: Instance,
    f_progress: Option<Sender<ForgeInstallProgress>>,
    j_progress: Option<Sender<GenericProgress>>,
) -> Result<(), ForgeInstallError> {
    info!("Started installing forge");
    if let Some(progress) = &f_progress {
        let _ = progress.send(ForgeInstallProgress::P1Start);
    }

    let installer = ForgeInstaller::new(forge_version, f_progress, instance.clone()).await?;

    let (installer_file, installer_name, installer_path) =
        installer.download_forge_installer().await?;
    if installer.version_json.is_legacy_version() && installer.version_json.get_id() != "1.5.2" {
        ql_core::jarmod::insert(instance.clone(), installer_file, "Forge").await?;
        installer.send_progress(ForgeInstallProgress::P6Done);
        return Ok(());
    }

    let (libraries_dir, mut classpath) = installer
        .run_installer_and_get_classpath(&installer_name, j_progress.as_ref())
        .await?;

    if installer.major_version >= 14
        && fs::try_exists(&installer_path)
            .await
            .path(&installer_path)?
    {
        fs::remove_file(&installer_path)
            .await
            .path(&installer_path)?;
    }

    let (forge_json, forge_json_str) = installer.get_forge_json(&installer_file)?;

    info!("Downloading libraries...");
    let libs: Vec<JsonDetailsLibrary> = forge_json
        .libraries
        .into_iter()
        .filter(|library| !matches!(library.clientreq, Some(false)))
        .collect();
    let num_libraries = libs.len();
    let library_i = AtomicUsize::new(0);
    let results = Mutex::new(vec![None; num_libraries]);

    let jobs: Vec<_> = libs
        .into_iter()
        .enumerate()
        .map(|(idx, library)| {
            installer.download_library(
                idx,
                library,
                &library_i,
                num_libraries,
                &libraries_dir,
                &results,
            )
        })
        .collect();
    do_jobs(jobs.into_iter()).await?;

    let mut clean_classpath = String::new();
    for (cp_item, clean_item) in results.into_inner().unwrap().into_iter().flatten() {
        classpath.push_str(&cp_item);
        clean_classpath.push_str(&clean_item);
        clean_classpath.push('\n');
    }

    let classpath_path = installer.forge_dir.join("classpath.txt");
    fs::write(&classpath_path, classpath)
        .await
        .path(classpath_path)?;

    let clean_classpath_path = installer.forge_dir.join("clean_classpath.txt");
    fs::write(&clean_classpath_path, clean_classpath)
        .await
        .path(clean_classpath_path)?;

    let json_path = installer.forge_dir.join("details.json");
    fs::write(&json_path, forge_json_str)
        .await
        .path(json_path)?;

    change_instance_type(
        &installer.instance_dir,
        Loader::Forge,
        Some(ModTypeInfo::new_regular(installer.version.clone())),
    )
    .await?;

    installer.send_progress(ForgeInstallProgress::P6Done);
    info!("Finished installing forge");
    Ok(())
}
