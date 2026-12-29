use chrono::DateTime;
use ql_core::{
    CLASSPATH_SEPARATOR, GenericProgress, Instance, InstanceKind, IntoIoError, IntoJsonError,
    IoError, Loader, REGEX_SNAPSHOT, download,
    file_utils::{self, exists},
    info,
    json::{V_1_20_2, VersionDetails, instance_config::ModTypeInfo},
    no_window, pt,
};
use ql_java_handler::{JavaVersion, get_java_binary};
use serde::Deserialize;
use std::{fmt::Write, io::Cursor, path::Path, sync::mpsc::Sender};
use tokio::{fs, process::Command};

use crate::loaders::change_instance_type;

use super::forge::{ForgeInstallError, ForgeInstallProgress};

const NEOFORGE_VERSIONS_URL: &str =
    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";

const INSTALLER_NAME: &str = "installer.jar";

#[derive(Deserialize)]
struct NeoForgeVersions {
    versions: Vec<String>,
}

pub async fn install(
    neoforge_version: Option<String>,
    instance: Instance,
    f_progress: Option<Sender<ForgeInstallProgress>>,
    j_progress: Option<Sender<GenericProgress>>,
) -> Result<(), ForgeInstallError> {
    let f_progress = f_progress.as_ref();

    info!("Installing NeoForge");
    let (neoforge_version, json) =
        get_version_and_json(neoforge_version, &instance, f_progress).await?;
    pt!(
        "NeoForge {neoforge_version} for Minecraft {}",
        json.get_id()
    );
    let installer_bytes = get_installer(f_progress, &neoforge_version).await?;

    let instance_dir = instance.get_instance_path();
    let neoforge_dir = instance_dir.join("forge");
    fs::create_dir_all(&neoforge_dir)
        .await
        .path(&neoforge_dir)?;
    if !instance.is_server() {
        create_required_jsons(&neoforge_dir).await?;
    }

    let installer_path = neoforge_dir.join(INSTALLER_NAME);
    fs::write(&installer_path, &installer_bytes)
        .await
        .path(&installer_path)?;

    if !instance.is_server() {
        let mc_id = json.get_id();
        let vanilla_src = ql_core::get_jar_path(&json, &instance_dir, None, None);
        let vanilla_dest = neoforge_dir
            .join("versions")
            .join(&*mc_id)
            .join(format!("{mc_id}.jar"));

        if fs::metadata(&vanilla_src).await.is_ok_and(|m| m.len() > 0)
            && !exists(&vanilla_dest).await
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

    run_installer(
        &neoforge_dir,
        j_progress.as_ref(),
        f_progress,
        instance.kind,
    )
    .await?;

    if instance.is_server() {
        fs::remove_dir_all(&neoforge_dir).await.path(neoforge_dir)?;
        delete(&instance_dir, "installer.jar.log").await?;
        delete(&instance_dir, "run.bat").await?;
        delete(&instance_dir, "run.sh").await?;
        delete(&instance_dir, "user_jvm_args.txt").await?;
    } else {
        download_libraries(f_progress, &json, &installer_bytes, &neoforge_dir).await?;
        delete(&neoforge_dir, INSTALLER_NAME).await?;
        delete(&neoforge_dir, "NeoForgeInstaller.class").await?;
        delete(&neoforge_dir, "launcher_profiles.json").await?;
        delete(&neoforge_dir, "launcher_profiles_microsoft_store.json").await?;
        let versions_dir = neoforge_dir.join("versions");
        if exists(&versions_dir).await {
            fs::remove_dir_all(&versions_dir)
                .await
                .path(&versions_dir)?;
        }
    }

    pt!("Finished");
    change_instance_type(
        &instance_dir,
        Loader::NeoForge,
        Some(ModTypeInfo::new_regular(neoforge_version)),
    )
    .await?;
    send_progress(f_progress, ForgeInstallProgress::P6Done);

    Ok(())
}

async fn download_libraries(
    f_progress: Option<&Sender<ForgeInstallProgress>>,
    json: &VersionDetails,
    installer_bytes: &[u8],
    neoforge_dir: &Path,
) -> Result<(), ForgeInstallError> {
    let jar_version_json = get_version_json(installer_bytes, neoforge_dir, json).await?;

    let libraries_path = neoforge_dir.join("libraries");
    fs::create_dir_all(&libraries_path)
        .await
        .path(&libraries_path)?;

    let mut classpath = String::new();
    let mut clean_classpath = String::new();

    let len = jar_version_json.libraries.len();
    for (i, library) in jar_version_json
        .libraries
        .iter()
        .filter(|n| n.clientreq.unwrap_or(true))
        .enumerate()
    {
        info!("Downloading library {i}/{len}: {}", library.name);
        send_progress(
            f_progress,
            ForgeInstallProgress::P5DownloadingLibrary {
                num: i,
                out_of: len,
            },
        );
        let parts: Vec<&str> = library.name.split(':').collect();

        let class = parts[0];
        let lib = parts[1];
        let ver = parts[2];

        _ = writeln!(clean_classpath, "{class}:{lib}\n");

        let (url, path) = if let Some(downloads) = &library.downloads {
            (
                downloads.artifact.url.clone(),
                downloads.artifact.path.clone(),
            )
        } else {
            let base = library
                .url
                .clone()
                .unwrap_or("https://libraries.minecraft.net/".to_owned());
            let path = format!("{}/{lib}/{ver}/{lib}-{ver}.jar", class.replace('.', "/"));

            let url = base + &path;
            (url, path)
        };

        _ = write!(classpath, "../forge/libraries/{path}");
        classpath.push(CLASSPATH_SEPARATOR);

        let file_path = libraries_path.join(&path);
        if exists(&file_path).await {
            continue;
        }

        let dir_path = file_path.parent().unwrap();
        fs::create_dir_all(dir_path).await.path(dir_path)?;

        // WTF: I am NOT dealing with the unpack200 augmented library NONSENSE
        // because I haven't seen the launcher using it ONCE.
        // Please open an issue if you actually need it.
        download(&url).path(&file_path).await?;
    }

    let classpath_path = neoforge_dir.join("classpath.txt");
    fs::write(&classpath_path, &classpath)
        .await
        .path(&classpath_path)?;

    let classpath_path = neoforge_dir.join("clean_classpath.txt");
    fs::write(&classpath_path, &clean_classpath)
        .await
        .path(&classpath_path)?;
    Ok(())
}

async fn get_installer(
    f_progress: Option<&Sender<ForgeInstallProgress>>,
    neoforge_version: &str,
) -> Result<Vec<u8>, ForgeInstallError> {
    pt!("Downloading installer");
    let installer_url = format!(
        "https://maven.neoforged.net/releases/net/neoforged/neoforge/{neoforge_version}/neoforge-{neoforge_version}-installer.jar"
    );
    Ok(download(&installer_url)
        .bytes_with_progress(|percent| {
            send_progress(
                f_progress,
                ForgeInstallProgress::P3DownloadingInstaller(percent),
            );
        })
        .await?)
}

async fn get_version_and_json(
    neoforge_version: Option<String>,
    instance: &Instance,
    f_progress: Option<&Sender<ForgeInstallProgress>>,
) -> Result<(String, VersionDetails), ForgeInstallError> {
    Ok(if let Some(n) = neoforge_version {
        (n, VersionDetails::load(instance).await?)
    } else {
        pt!("Checking NeoForge versions");
        send_progress(f_progress, ForgeInstallProgress::P2DownloadingJson);
        let (versions, version_json) = get_versions(instance.clone()).await?;

        let neoforge_version = versions
            .last()
            .ok_or(ForgeInstallError::NoForgeVersionFound)?
            .clone();

        (neoforge_version, version_json)
    })
}

async fn get_version_json(
    installer_bytes: &[u8],
    neoforge_dir: &Path,
    json: &VersionDetails,
) -> Result<ql_core::json::forge::ForgeDetailsJson, ForgeInstallError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(installer_bytes))?;

    let mut file = zip
        .by_name("version.json")
        .map_err(|_| ForgeInstallError::NoInstallJson(json.get_id().into_owned()))?;
    let forge_json = std::io::read_to_string(&mut file)
        .map_err(|n| ForgeInstallError::ZipIoError(n, "version.json".to_owned()))?;

    let out_jar_version_path = neoforge_dir.join("details.json");
    fs::write(&out_jar_version_path, &forge_json)
        .await
        .path(&out_jar_version_path)?;

    let jar_version_json: ql_core::json::forge::ForgeDetailsJson =
        serde_json::from_str(&forge_json).json(forge_json)?;

    Ok(jar_version_json)
}

fn send_progress(f_progress: Option<&Sender<ForgeInstallProgress>>, message: ForgeInstallProgress) {
    if let Some(progress) = f_progress {
        _ = progress.send(message);
    }
}

/// Returns the subset of `minecraft_versions` that NeoForge has a version for.
pub async fn supported_minecraft_versions(
    minecraft_versions: &[String],
) -> Result<Vec<String>, ForgeInstallError> {
    let versions: NeoForgeVersions =
        file_utils::download_file_to_json(NEOFORGE_VERSIONS_URL, false).await?;

    Ok(minecraft_versions
        .iter()
        .filter(|version| !filter_versions(&versions.versions, version).is_empty())
        .cloned()
        .collect())
}

pub async fn get_versions(
    instance: Instance,
) -> Result<(Vec<String>, VersionDetails), ForgeInstallError> {
    let versions: NeoForgeVersions =
        file_utils::download_file_to_json(NEOFORGE_VERSIONS_URL, false).await?;

    let version_json = VersionDetails::load(&instance).await?;

    let v1_20_2 = DateTime::parse_from_rfc3339(V_1_20_2).expect("statically known to be valid");
    if version_json.releaseTime < v1_20_2 {
        return Err(ForgeInstallError::NeoForgeOutdatedMinecraft);
    }
    let versions = filter_versions(&versions.versions, &version_json.get_id());
    if versions.is_empty() {
        return Err(ForgeInstallError::NoForgeVersionFound);
    }

    Ok((versions, version_json))
}

/// Minecraft has two naming conventions for versions.
///
/// | Convention | Minecraft Name | NeoForge Name |
/// |:--|:--|:--|
/// | Old Release  | 1.X.X   | X.X.\* |
/// | Old Snapshot | YYwXXC | YYwXXC.\* |
/// | New Release  | YY.X    | YY.X.\*
/// | New Snapshot | YY.X-snapshot-X | YY.X.\*snapshot-X |
///
/// (YY is year, C is character, X is number)
fn filter_versions<S: AsRef<str>>(versions: &[S], version: &str) -> Vec<String> {
    let mut end_pattern = None;
    let start_pattern = if REGEX_SNAPSHOT.is_match(version) {
        // Old snapshot
        format!("0.{version}")
    } else if version.contains("-snapshot-") {
        // New snapshot
        let (ver, snap) = version.split_once('-').expect("should contain a dash");
        end_pattern = Some(snap.to_owned()); // "26.1-snapshot-1" -> "26.1", "snapshot-1"

        let mut ver = ver.to_owned();
        if !ver.contains('.') {
            ver.push_str(".0");
        }
        ver.push('.');
        ver
    } else {
        // Release
        // Normalize old and new into same format
        let mut start_pattern = version.strip_prefix("1.").unwrap_or(version).to_owned();

        let num_dots = version.chars().filter(|n| *n == '.').count();
        if num_dots < 2 {
            // "20" (in 1.20) -> "20.0" (in 1.20.0)
            start_pattern.push_str(".0");
        }
        start_pattern.push('.');
        start_pattern
    };

    let versions: Vec<String> = versions
        .iter()
        .map(AsRef::as_ref)
        .filter(|n| {
            n.starts_with(&start_pattern)
                && if let Some(p) = &end_pattern {
                    n.ends_with(p)
                } else {
                    !n.contains("snapshot-")
                }
        })
        .map(str::to_owned)
        .collect();
    versions
}

async fn delete(dir: &Path, path: &str) -> Result<(), IoError> {
    let delete_path = dir.join(path);
    if delete_path == dir || path.trim().is_empty() {
        return Ok(());
    }
    if exists(&delete_path).await {
        fs::remove_file(&delete_path).await.path(delete_path)?;
    }
    Ok(())
}

async fn create_required_jsons(neoforge_dir: &Path) -> Result<(), ForgeInstallError> {
    let p = neoforge_dir.join("launcher_profiles.json");
    fs::write(&p, "{}").await.path(p)?;
    let p = neoforge_dir.join("launcher_profiles_microsoft_store.json");
    fs::write(&p, "{}").await.path(p)?;

    Ok(())
}

const FORGE_INSTALLER_CLIENT: &[u8] =
    include_bytes!("../../../../assets/installers/neoforge/NeoForgeInstallerClient.class");
const FORGE_INSTALLER_SERVER: &[u8] =
    include_bytes!("../../../../assets/installers/neoforge/NeoForgeInstallerServer.class");

pub async fn run_installer(
    neoforge_dir: &Path,
    j_progress: Option<&Sender<GenericProgress>>,
    f_progress: Option<&Sender<ForgeInstallProgress>>,
    kind: InstanceKind,
) -> Result<(), ForgeInstallError> {
    pt!("Running Installer");
    send_progress(f_progress, ForgeInstallProgress::P4RunningInstaller);

    let installer = match kind {
        InstanceKind::Server => FORGE_INSTALLER_SERVER,
        InstanceKind::Client => FORGE_INSTALLER_CLIENT,
    };
    let installer_class = neoforge_dir.join("NeoForgeInstaller.class");
    fs::write(&installer_class, installer)
        .await
        .path(installer_class)?;

    let java_path = get_java_binary(JavaVersion::Java21, "java", j_progress).await?;
    let current_dir = match kind {
        InstanceKind::Client => neoforge_dir.to_owned(),
        InstanceKind::Server => neoforge_dir
            .parent()
            .map_or(neoforge_dir.join(".."), Path::to_owned),
    };

    for attempt in 0..=2u64 {
        let mut command = Command::new(&java_path);
        no_window!(command);
        command
                .args([
                    "-cp",
                    &format!(
                        "forge/{INSTALLER_NAME}{CLASSPATH_SEPARATOR}{INSTALLER_NAME}{CLASSPATH_SEPARATOR}forge/{CLASSPATH_SEPARATOR}."
                    ),
                    "NeoForgeInstaller",
                ])
                .current_dir(&current_dir);

        let output = command.output().await.path(&java_path)?;
        if output.status.success() {
            return Ok(());
        }

        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

        if attempt < 2
            && (stderr.contains("SocketTimeoutException")
                || stderr.contains("ConnectException")
                || stderr.contains("SocketException"))
        {
            let delay = attempt + 1;
            info!("NeoForge installer hit transient network error, retrying in {delay}s...");
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            continue;
        }

        return Err(ForgeInstallError::InstallerError(stdout, stderr));
    }

    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A realistic list of Minecraft versions covering old and new schemes.
    const SAMPLE_VERSIONS: &[&str] = &[
        "20.1.",
        "20.2.",
        "20.3.",
        "20.4.",
        "20.5.",
        "20.6.",
        "21.0.",
        "21.1.",
        "21.2.",
        "21.3.",
        "21.4.",
        "21.5.",
        "21.6.",
        "21.7.",
        "21.8.",
        "21.9.",
        "21.10.",
        "21.11.",
        // Old snapshots (YYwXXC)
        "0.23w45a",
        "0.24w01a",
        "0.24w14a",
        "0.25w01a",
        "0.25w14a",
        "0.25w14b",
        // New releases (YY.X)
        "26.1.0.",
        "26.1.2.",
        "26.2.0.",
        "26.3.0.",
        "26.10.0.",
        "26.11.0.",
        // New snapshots (YY.X-snapshot-X)
        "26.1.0.snapshot-1",
        "26.1.0.snapshot-11",
        "26.1.0.snapshot-2",
        "26.1.0.snapshot-3",
        "26.2.0.snapshot-1",
        "26.2.0.snapshot-2",
        "26.10.0.snapshot-1",
        "26.11.0.snapshot-1",
    ];

    #[test]
    fn old_release() {
        let filtered = filter_versions(SAMPLE_VERSIONS, "1.20.1");
        assert_eq!(filtered, vec!["20.1."]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "1.20");
        assert!(filtered.is_empty());

        let filtered = filter_versions(SAMPLE_VERSIONS, "1.21");
        assert_eq!(filtered, vec!["21.0."]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "1.21.1");
        assert_eq!(filtered, vec!["21.1."]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "1.21.11");
        assert_eq!(filtered, vec!["21.11."]);
    }

    #[test]
    fn old_snapshot() {
        let filtered = filter_versions(SAMPLE_VERSIONS, "25w14a");
        assert_eq!(filtered, vec!["0.25w14a"]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "25w14b");
        assert_eq!(filtered, vec!["0.25w14b"]);
    }

    #[test]
    fn new_release_exact() {
        let filtered = filter_versions(SAMPLE_VERSIONS, "26.1");
        assert_eq!(filtered, vec!["26.1.0."]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "26.1.2");
        assert_eq!(filtered, vec!["26.1.2."]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "26.2");
        assert_eq!(filtered, vec!["26.2.0."]);
    }

    #[test]
    fn new_snapshot_exact() {
        let filtered = filter_versions(SAMPLE_VERSIONS, "26.1-snapshot-1");
        assert_eq!(filtered, vec!["26.1.0.snapshot-1"]);
        let filtered = filter_versions(SAMPLE_VERSIONS, "26.1-snapshot-11");
        assert_eq!(filtered, vec!["26.1.0.snapshot-11"]);
    }
}
