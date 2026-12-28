//! Core utilities for
//! [Quantum Launcher](https://mrmayman.github.io/quantumlauncher)
//! used by the various crates.
//!
//! **Not recommended to use in your own projects!**
//!
//! # Contains
//! - Java auto-installer
//! - File and download utilities
//! - Error types
//! - JSON structs for version, instance config, Fabric, Forge, Optifine, etc.
//! - Logging macros
//! - And much more

#![allow(clippy::missing_errors_doc)]

use crate::{
    json::manifest::ManifestVersion,
    read_log::{Diagnostic, LogLine, ReadError, read_logs},
};
use futures::StreamExt;
use json::VersionDetails;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fmt::{Debug, Display},
    future::Future,
    path::{Path, PathBuf},
    process::ExitStatus,
    sync::{Arc, LazyLock, mpsc::Sender},
};
use tokio::process::Child;

pub mod clean;
pub mod constants;
mod error;
/// Common utilities for working with files.
pub mod file_utils;
pub mod jarmod;
/// JSON structs for version, instance config, Fabric, Forge, Optifine, Quilt, Neoforge, etc.
pub mod json;
/// Launcher-wide storage for vanilla and Fabric libraries.
pub mod libraries;
/// Logging macros.
pub mod print;
mod progress;
pub mod read_log;
pub mod request;
mod structs;

pub use crate::json::InstanceConfigJson;
pub use constants::*;
pub use error::{
    DownloadFileError, IntoIoError, IntoJsonError, IntoStringError, IoError, JsonDownloadError,
    JsonError, JsonFileError,
};
pub use file_utils::{LAUNCHER_CACHE_DIR, LAUNCHER_DIR, RequestError};
pub use print::{LOGGER, LogType, LoggingState, logger_finish};
pub use progress::{DownloadProgress, GenericProgress, Progress};
pub use request::download;
pub use structs::{JavaVersion, Loader};

pub const LAUNCHER_VERSION_NAME: &str = "0.6.0";

pub const LAUNCHER_VERSION: semver::Version = semver::Version {
    major: 0,
    minor: 6,
    patch: 0,
    pre: semver::Prerelease::EMPTY,
    build: semver::BuildMetadata::EMPTY,
};

pub static REGEX_SNAPSHOT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d{2}w\d*[a-zA-Z]+").unwrap());

pub const CLASSPATH_SEPARATOR: char = if cfg!(unix) { ':' } else { ';' };

pub mod flags {
    use std::sync::OnceLock;

    /// Redact sensitive info like username, UUID, session ID, etc.
    ///
    /// Default: `true`. Use `--no-redact-info` in CLI to set `false`.
    pub fn redact_sensitive_info() -> bool {
        REDACT_SENSITIVE_INFO.get().copied().unwrap_or(true)
    }
    pub fn redact_sensitive_info_set<F: FnOnce() -> bool>(f: F) -> bool {
        *REDACT_SENSITIVE_INFO.get_or_init(f)
    }
    static REDACT_SENSITIVE_INFO: OnceLock<bool> = OnceLock::new();

    /// Print verbose, less important messages to log.
    ///
    /// Default: `false`. Use `--verbose` in CLI to set `true`.
    pub fn log_verbose() -> bool {
        LOG_VERBOSE.get().copied().unwrap_or(false)
    }
    pub fn log_verbose_set<F: FnOnce() -> bool>(f: F) -> bool {
        *LOG_VERBOSE.get_or_init(f)
    }
    static LOG_VERBOSE: OnceLock<bool> = OnceLock::new();
}

pub const WEBSITE: &str = "https://mrmayman.github.io/quantumlauncher";

/// To prevent spawning of terminal (windows only).
///
/// Takes in a `Command` (owned or mutable reference, both are fine).
/// This supports `process::Command` of both `tokio` and `std`.
#[macro_export]
macro_rules! no_window {
    ($cmd:expr) => {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            // 0x08000000 => CREATE_NO_WINDOW
            $cmd.creation_flags(0x08000000);
        }
    };
}

pub static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);

/// Executes multiple async tasks concurrently (e.g., downloading files).
///
/// # Calling
///
/// - Takes in `Iterator` over `Future` (the thing returned by `async fn -> Result<T, E>`).
/// - Returns `Result<Vec<T>, E>`.
///
/// The entire operation fails if any task fails.
///
/// # Example
/// ```no_run
/// # use ql_core::do_jobs;
/// # async fn download_file(url: &str) -> Result<String, String> {
/// #     Ok("Hello".to_owned())
/// # }
/// # async fn trying() -> Result<(), String> {
/// #   let files: [&str; 1] = ["test"];
/// do_jobs(files.iter().map(|url| {
///     // Async function that returns Result<T, E>
///     // No need to await
///     download_file(url)
/// })).await?;
/// #   Ok(())
/// # }
/// ```
///
/// # Errors
/// Returns whatever error the input function returns.
pub async fn do_jobs<T, E>(
    results: impl Iterator<Item = impl Future<Output = Result<T, E>>>,
) -> Result<Vec<T>, E> {
    #[cfg(target_os = "macos")]
    const JOBS: usize = 32;
    #[cfg(not(target_os = "macos"))]
    const JOBS: usize = 64;
    do_jobs_with_limit(results, JOBS).await
}

/// Executes multiple async tasks concurrently (e.g., downloading files),
/// with an **explicit limit** on concurrent jobs.
///
/// # Calling
///
/// - Takes in `Iterator` over `Future` (the thing returned by `async fn -> Result<T, E>`).
/// - Returns `Result<Vec<T>, E>`.
///
/// The entire operation fails if any task fails.
///
/// This function allows you to set an explicit
/// limit on how many jobs can run at the same time,
/// so you can stay under any `ulimit -n` file descriptor
/// limits.
///
/// # Example
/// ```no_run
/// # use ql_core::do_jobs_with_limit;
/// # async fn download_file(url: &str) -> Result<String, String> {
/// #     Ok("Hello".to_owned())
/// # }
/// # async fn trying() -> Result<(), String> {
/// #   let files: [&str; 1] = ["test"];
/// do_jobs_with_limit(files.iter().map(|url| {
///     // Async function that returns Result<T, E>
///     // No need to await
///     download_file(url)
/// }), 64).await?; // up to 64 jobs at the same time
/// #   Ok(())
/// # }
/// ```
///
/// # Errors
/// Returns whatever error the input function returns.
pub async fn do_jobs_with_limit<T, E>(
    results: impl Iterator<Item = impl Future<Output = Result<T, E>>>,
    limit: usize,
) -> Result<Vec<T>, E> {
    let mut tasks = futures::stream::FuturesUnordered::new();
    let mut outputs = Vec::new();

    for result in results {
        tasks.push(result);
        if tasks.len() >= limit
            && let Some(task) = tasks.next().await
        {
            outputs.push(task?);
        }
    }

    while let Some(task) = tasks.next().await {
        outputs.push(task?);
    }
    Ok(outputs)
}

/// Retries a non-deterministic function up to 5 times if it fails.
///
/// Useful for inherently unreliable operations (e.g., network requests) that may
/// fail intermittently, reducing the overall failure rate by retrying.
/// Maybe we might get lucky and get it working the second time, or the third...
///
/// # Calling
/// Accepts a closure that returns a `Future`
/// (the thing that async functions return) of `Result<T, E>`.
///
/// # Example
/// ```no_run
/// # use ql_core::retry;
/// async fn download_file(url: &str) -> Result<String, String> {
///     // Insert network operation here
///     Ok("Hi".to_owned())
/// }
/// # async fn download_something_important() -> Result<String, String> {
/// let result = retry(|| download_file("example.com/my_file")).await;
/// # result
/// # }
/// ```
///
/// Notice how we don't await on `download_file`? Here's another one.
///
/// ```no_run
/// # use ql_core::retry;
/// # async fn download_file(_: &str) -> Result<(), ()> { Ok(()) }
/// // Use this pattern for inline async blocks
/// # async fn foo() {
/// # type SomeError = ();
/// let result: Result<(), SomeError> = retry(|| async move {
///     download_file("example.com/my_file").await?;
///     download_file("example.com/another_file").await?;
///     Ok::<(), SomeError>(())
/// }).await;
/// # ; }
/// ```
///
/// # Errors
/// Returns whatever error the original function returned.
pub async fn retry<T, E, Res, Func>(f: Func) -> Result<T, E>
where
    Res: Future<Output = Result<T, E>>,
    Func: Fn() -> Res,
{
    let mut result = f().await;
    for _ in 0..RETRY_LIMIT {
        if result.is_ok() {
            break;
        }
        result = f().await;
    }
    result
}

pub const RETRY_LIMIT: usize = 5;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Instance {
    pub name: Arc<str>,
    pub kind: InstanceKind,
}

impl Instance {
    #[must_use]
    pub fn new(name: &str, kind: InstanceKind) -> Self {
        Self {
            name: Arc::from(name),
            kind,
        }
    }

    #[must_use]
    pub fn client(name: &str) -> Self {
        Self::new(name, InstanceKind::Client)
    }

    #[must_use]
    pub fn server(name: &str) -> Self {
        Self::new(name, InstanceKind::Server)
    }

    /// Gets the path where launcher-specific things are stored.
    ///
    /// - Instances: `QuantumLauncher/instances/<NAME>/`
    /// - Servers: `QuantumLauncher/servers/<Name>/` (identical to `dot_minecraft_path`)
    #[must_use]
    pub fn get_instance_path(&self) -> PathBuf {
        let name = safe_instance_dir_name(&self.name);
        self.kind.get_root_directory().join(name)
    }

    /// Gets the path where files used by the game itself are stored.
    ///
    /// For clients this is the `.minecraft` folder. It can vary,
    /// the only requirement is that it must be equal to, or a subdirectory of,
    /// the instance path ([`Instance::get_instance_path`]).
    ///
    /// - Instances: `QuantumLauncher/instances/<NAME>/.minecraft/`
    /// - Servers: `QuantumLauncher/servers/<NAME>/` (identical to `instance_path`)
    #[must_use]
    pub fn get_dot_minecraft_path(&self) -> PathBuf {
        let instance_path = self.get_instance_path();
        match self.kind {
            InstanceKind::Client => instance_path.join(".minecraft"),
            InstanceKind::Server => instance_path,
        }
    }

    #[must_use]
    pub fn get_name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn is_server(&self) -> bool {
        self.kind.is_server()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKind {
    Server,
    #[serde(other)]
    Client,
}

impl InstanceKind {
    #[must_use]
    pub const fn is_server(self) -> bool {
        matches!(self, Self::Server)
    }

    pub fn get_root_directory(&self) -> PathBuf {
        let name = match self {
            InstanceKind::Client => "instances",
            InstanceKind::Server => "servers",
        };
        LAUNCHER_DIR.join(name)
    }
}

/// A struct representing information about a Minecraft version
#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub name: String,
    pub supports_server: bool,
    /// For UI display purposes only
    pub kind: ListEntryKind,
}

impl ListEntry {
    #[must_use]
    pub fn new(name: String) -> Self {
        Self {
            kind: ListEntryKind::guess(&name),
            supports_server: ManifestVersion::guess_if_supports_server(&name),
            name,
        }
    }

    #[must_use]
    pub fn with_kind(name: String, ty: &str) -> Self {
        Self {
            kind: ListEntryKind::calculate(&name, ty),
            supports_server: ManifestVersion::guess_if_supports_server(&name),
            name,
        }
    }
}

impl Display for ListEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum ListEntryKind {
    Release,
    Snapshot,
    Preclassic,
    Classic,
    Indev,
    Infdev,
    Alpha,
    Beta,
    AprilFools,
    Special,
}

impl Display for ListEntryKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ListEntryKind::Release => write!(f, "Release"),
            ListEntryKind::Snapshot => write!(f, "Snapshot"),
            ListEntryKind::Preclassic => write!(f, "Pre-classic"),
            ListEntryKind::Classic => write!(f, "Classic"),
            ListEntryKind::Indev => write!(f, "Indev"),
            ListEntryKind::Infdev => write!(f, "Infdev"),
            ListEntryKind::Alpha => write!(f, "Alpha"),
            ListEntryKind::Beta => write!(f, "Beta"),
            ListEntryKind::AprilFools => write!(f, "April Fools"),
            ListEntryKind::Special => write!(f, "Special"),
        }
    }
}

impl ListEntryKind {
    pub const ALL: &'static [ListEntryKind] = &[
        ListEntryKind::Release,
        ListEntryKind::Snapshot,
        ListEntryKind::Beta,
        ListEntryKind::Alpha,
        ListEntryKind::Infdev,
        ListEntryKind::Indev,
        ListEntryKind::Classic,
        ListEntryKind::Preclassic,
        ListEntryKind::AprilFools,
        ListEntryKind::Special,
    ];

    /// Returns the default selected categories
    #[must_use]
    pub fn default_selected() -> std::collections::HashSet<ListEntryKind> {
        let mut set = std::collections::HashSet::new();
        set.extend(Self::ALL);
        set.remove(&Self::Snapshot);
        set.remove(&Self::Special);
        set
    }
}

impl ListEntryKind {
    fn guess(id: &str) -> Self {
        if id.starts_with("b1.") {
            ListEntryKind::Beta
        } else if id.starts_with("a1.") {
            ListEntryKind::Alpha
        } else if id.starts_with("inf-") {
            ListEntryKind::Infdev
        } else if id.starts_with("in-") {
            ListEntryKind::Indev
        } else if id.starts_with("pc-") {
            ListEntryKind::Preclassic
        } else if id.starts_with("c0.") {
            ListEntryKind::Classic
        } else if id.contains('w') {
            ListEntryKind::Snapshot
        } else {
            ListEntryKind::Release
        }
    }

    #[must_use]
    pub fn calculate(id: &str, ty: &str) -> Self {
        if ty == "special" {
            ListEntryKind::Special
        } else if ty == "april-fools" {
            ListEntryKind::AprilFools
        } else if id.starts_with("b1.") {
            ListEntryKind::Beta
        } else if id.starts_with("a1.") {
            ListEntryKind::Alpha
        } else if id.starts_with("inf-") {
            ListEntryKind::Infdev
        } else if id.starts_with("in-") {
            ListEntryKind::Indev
        } else if id.starts_with("pc-") {
            ListEntryKind::Preclassic
        } else if id.starts_with("c0.") {
            ListEntryKind::Classic
        } else if ty == "snapshot" {
            ListEntryKind::Snapshot
        } else {
            ListEntryKind::Release
        }
    }
}

/// Opens the file explorer or browser
/// (depending on path/link) to the corresponding link.
///
/// If you input a url (starting with `https://` for example),
/// this will open the link with your default browser.
///
/// If you input a path (for example, `C:\Users\Mrmayman\Documents\`)
/// this will open it in the file explorer using the system's default file manager.
///
/// # Platform details
/// - Linux, BSDs: `xdg-open <PATH>`
/// - macOS: `open <PATH>`
/// - Windows: `cmd /c start /b <PATH>`
///
/// Unsupported platforms will log an error and not open anything.
#[allow(clippy::zombie_processes)]
pub fn open_file_explorer<S: AsRef<OsStr>>(path: S) {
    use std::process::Command;

    let path = path.as_ref();
    info!("Opening link: {}", path.to_string_lossy());

    #[allow(unused)]
    let result: std::io::Result<()> = Err(std::io::Error::other("Unsupported Platform!"));

    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
    let result = Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let result = {
        // To not flash a terminal window
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        // Respects the user's default file manager
        Command::new("cmd")
            .args(["/c", "start", "/b", ""])
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };

    if let Err(err) = result {
        err!("Could not open link: {err}");
    }
}

/// Special-case Optifine versions
/// (not shown directly on their website)
/// that have special download links (see [`OptifineUniqueVersion::get_url`])
#[derive(Debug, Clone, Copy)]
pub enum OptifineUniqueVersion {
    V1_5_2,
    V1_2_5,
    B1_7_3,
    B1_6_6,
    Forge,
}

impl OptifineUniqueVersion {
    #[must_use]
    pub async fn get(instance: &Instance) -> Option<Self> {
        VersionDetails::load(instance)
            .await
            .ok()
            .and_then(|n| Self::from_version(&n.get_id()))
    }

    #[must_use]
    pub fn from_version(version: &str) -> Option<Self> {
        match version {
            "1.5.2" => Some(OptifineUniqueVersion::V1_5_2),
            "1.2.5" => Some(OptifineUniqueVersion::V1_2_5),
            "b1.7.3" => Some(OptifineUniqueVersion::B1_7_3),
            "b1.6.6" => Some(OptifineUniqueVersion::B1_6_6),
            _ => None,
        }
    }

    /// Returns the override URL for the special Optifine version.
    ///
    /// Also returns a `bool` saying if it's a direct file download (`true`) or
    /// a webpage link (`false`)
    ///
    /// # Panics
    ///
    /// **Panics if [`OptifineUniqueVersion::Forge`] is passed, which doesn't have a special URL**
    #[must_use]
    pub fn get_url(&self) -> (&'static str, bool) {
        match self {
            OptifineUniqueVersion::V1_5_2 => (
                "https://optifine.net/adloadx?f=OptiFine_1.5.2_HD_U_D5.zip",
                false,
            ),
            OptifineUniqueVersion::V1_2_5 => (
                "https://optifine.net/adloadx?f=OptiFine_1.2.5_HD_U_D2.zip",
                false,
            ),
            OptifineUniqueVersion::B1_7_3 => (
                "https://b2.mcarchive.net/file/mcarchive/47df260a369eb2f79750ec24e4cfd9da93b9aac076f97a1332302974f19e6024/OptiFine_1_7_3_HD_G.zip",
                true,
            ),
            OptifineUniqueVersion::B1_6_6 => (
                "https://optifine.net/adloadx?f=beta_OptiFog_Optimine_1.6.6.zip",
                false,
            ),
            OptifineUniqueVersion::Forge => {
                panic!("There isn't a direct URL for Optifine+Forge")
            }
        }
    }
}

pub fn get_jar_path(
    version_json: &VersionDetails,
    instance_dir: &Path,
    optifine_jar: Option<&Path>,
    custom_jar: Option<&str>,
) -> PathBuf {
    fn get_path_from_id(instance_dir: &Path, id: &str) -> PathBuf {
        instance_dir
            .join(".minecraft/versions")
            .join(id)
            .join(format!("{id}.jar"))
    }

    if let Some(custom_jar_path) = custom_jar
        && !custom_jar_path.trim().is_empty()
        && is_safe_filename(custom_jar_path)
    {
        return LAUNCHER_DIR.join("custom_jars").join(custom_jar_path);
    }

    optifine_jar.map_or_else(
        || {
            let id = version_json.get_id();
            let path1 = get_path_from_id(instance_dir, &id);
            if path1.exists() {
                path1
            } else if let Some(id) = version_json.id.strip_suffix("-lwjgl3") {
                get_path_from_id(instance_dir, id)
            } else {
                get_path_from_id(instance_dir, &version_json.id)
            }
        },
        Path::to_owned,
    )
}

/// Find the launch jar file for a Forge server.
/// The name is `forge-*-shim.jar`, this performs a search for it.
pub async fn find_forge_shim_file(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }

    file_utils::find_item_in_dir(dir, |path, name| {
        path.is_file() && name.starts_with("forge-") && name.ends_with("-shim.jar")
    })
    .await
    .ok()
    .flatten()
}

#[derive(Debug, Clone)]
pub struct LaunchedProcess {
    // `Arc<Mutex<T>>` because iced needs everything
    // to be cloneable, and we also need thread-safe interior mutability.
    pub child: Arc<tokio::sync::Mutex<Child>>,
    pub instance: Instance,
    /// Present because Minecraft classic servers
    /// have some special properties
    ///
    /// - Launched differently
    /// - Downloaded and extracted from zip
    /// - Don't have a stop command (?), need to be killed
    pub is_classic_server: bool,
}

type ReadLogOut = Result<(ExitStatus, Instance, Option<Diagnostic>), ReadError>;

impl LaunchedProcess {
    /// Reads log output from the game process.
    ///
    /// Runs until the process exits, then returns exit status
    /// and returns an optional [`Diagnostic`] (for troubleshooting common issues)
    ///
    /// # Arguments
    /// - `censors`: Any strings to censor (like session id, password, etc.).
    ///   Leave blank if not needed
    /// - `sender`: Sender to send [`LogLine`]s to
    ///   (pretty printed in terminal if not present)
    ///
    /// # Errors
    /// - `details.json` couldn't be read or parsed into JSON
    ///   (for checking if XML logs are used)
    /// - Tokio *somehow* fails to read the `stdout`/`stderr`
    /// - And many more
    #[must_use]
    pub async fn read_logs(
        &self,
        censors: Vec<String>,
        sender: Option<Sender<LogLine>>,
    ) -> Option<ReadLogOut> {
        Some(read_logs(self.child.clone(), sender, self.instance.clone(), censors).await)
    }
}

const DISALLOWED_INSTANCE_NAME_CHARS: &[char] = &[
    '/', '\\', ':', '*', '?', '"', '<', '>', '|', '\'', '\0', '\u{7F}',
];

fn is_disallowed_instance_name_char(c: char) -> bool {
    DISALLOWED_INSTANCE_NAME_CHARS.contains(&c) || ('\u{1}'..='\u{1F}').contains(&c)
}

/// Returns a safe single directory component for an instance name.
///
/// Uses the final path component when possible, and falls back to
/// sanitizing the name. This ensures instance paths can never escape
/// the launcher's instances/servers directory.
#[must_use]
fn safe_instance_dir_name(name: &str) -> String {
    if let Some(file_name) = Path::new(name).file_name().and_then(OsStr::to_str)
        && is_safe_filename(file_name)
    {
        return file_name.to_owned();
    }

    let sanitized = sanitize_instance_name(name.to_owned());
    if sanitized.is_empty() {
        "_".to_owned()
    } else {
        sanitized
    }
}

/// Returns whether `name` is a single, safe path component.
///
/// Rejects empty names, path separators, drive prefixes, NUL bytes,
/// and names that refer to the current/parent directory (including
/// Windows-style trailing dots/spaces).
#[must_use]
pub fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.trim_matches(|c: char| c == ' ' || c == '.').is_empty()
}

/// Returns whether `path` is a relative path containing only normal components.
///
/// Rejects absolute paths, drive prefixes, parent-directory components (`..`),
/// and backslash/colon/NUL characters for cross-platform safety.
#[must_use]
pub fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.contains(['\\', ':', '\0']) {
        return false;
    }

    let mut has_normal = false;
    for component in Path::new(path).components() {
        match component {
            std::path::Component::Normal(_) => has_normal = true,
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return false,
        }
    }
    has_normal
}

#[must_use]
pub fn sanitize_instance_name(mut name: String) -> String {
    name.retain(|c| !is_disallowed_instance_name_char(c));
    let name = name.trim();
    if !is_safe_filename(name) {
        return String::new();
    }
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_filename_rejects_traversal() {
        for name in [
            "", ".", "..", "...", " . ", "../evil", "..\\evil", "a/b", "a\\b", "C:evil", "a\0b",
        ] {
            assert!(!is_safe_filename(name), "expected {name:?} to be rejected");
        }

        for name in ["foo", "foo..bar", "1.21.1", "foo (1)", ".hidden"] {
            assert!(is_safe_filename(name), "expected {name:?} to be accepted");
        }
    }

    #[test]
    fn safe_relative_path_rejects_traversal() {
        for path in [
            "",
            "/etc/passwd",
            "../evil",
            "a/../../evil",
            "C:evil",
            "a\\b",
            "a\0b",
        ] {
            assert!(
                !is_safe_relative_path(path),
                "expected {path:?} to be rejected"
            );
        }

        for path in ["a", "a/b", "a/b/c.jar", "./a/b"] {
            assert!(
                is_safe_relative_path(path),
                "expected {path:?} to be accepted"
            );
        }
    }

    #[test]
    fn sanitize_instance_name_blocks_dot_names() {
        assert_eq!(sanitize_instance_name(".".to_owned()), "");
        assert_eq!(sanitize_instance_name("..".to_owned()), "");
        assert_eq!(sanitize_instance_name("...".to_owned()), "");
        assert_eq!(sanitize_instance_name(" . ".to_owned()), "");
        assert_eq!(sanitize_instance_name("foo/bar".to_owned()), "foobar");
        assert_eq!(
            sanitize_instance_name("  My Instance  ".to_owned()),
            "My Instance"
        );
    }

    #[test]
    fn instance_dir_name_is_safe() {
        assert_eq!(safe_instance_dir_name("foo"), "foo");
        assert_eq!(safe_instance_dir_name("../../evil"), "evil");
        assert_eq!(safe_instance_dir_name("foo/bar"), "bar");
        assert_eq!(safe_instance_dir_name(".."), "_");
        assert_eq!(safe_instance_dir_name("."), "_");
        assert_eq!(safe_instance_dir_name("..."), "_");
        assert_eq!(safe_instance_dir_name(""), "_");
        assert_eq!(safe_instance_dir_name("foo:bar"), "foobar");
    }
}

#[must_use]
pub fn is_instance_name_sanitized(name: &str) -> bool {
    name.trim() == name
        && !name.chars().any(is_disallowed_instance_name_char)
        && is_safe_filename(name)
}
