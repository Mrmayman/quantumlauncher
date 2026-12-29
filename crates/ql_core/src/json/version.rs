use std::{borrow::Cow, collections::BTreeMap, fmt::Debug, path::Path};

use cfg_if::cfg_if;
use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::{
    Instance, IntoIoError, IntoJsonError, IoError, JsonFileError, OS_NAME, err, is_safe_filename,
    is_safe_relative_path,
    json::{V_1_5_2, V_1_12_2, V_LAST_TEXTUREPACK},
    pt,
};

#[allow(clippy::wildcard_imports)] // items may vary based on platform
use crate::constants::*;

#[allow(non_snake_case)]
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct VersionDetails {
    /// An index/list of assets (music/sounds) to be downloaded.
    pub assetIndex: AssetIndexInfo,
    /// Which version of the assets to be downloaded.
    assets: String,
    /// Where to download the client/server jar.
    pub downloads: Downloads,
    /// Name of the version.
    pub id: String,
    /// Version of java required.
    pub javaVersion: Option<JavaVersionJson>,
    /// Library dependencies of the version that need to be downloaded.
    pub libraries: Vec<Library>,
    /// Details regarding console logging with log4j.
    pub logging: Option<Logging>,
    /// Which is the main class in the jar that has the main function.
    pub mainClass: String,

    /// The list of command line arguments.
    ///
    /// This one is used in Minecraft 1.12.2 and below,
    /// whereas `arguments` is used in 1.13 and above
    pub minecraftArguments: Option<String>,
    /// The list of command line arguments.
    ///
    /// This is used in Minecraft 1.13 and above,
    /// whereas `minecraftArguments` is used in 1.12.2 and below.
    pub arguments: Option<Arguments>,

    /// Minimum version of the official launcher that is supported.
    ///
    /// Unused field.
    minimumLauncherVersion: Option<usize>,

    pub releaseTime: DateTime<chrono::FixedOffset>,
    time: DateTime<chrono::FixedOffset>,

    /// Type of version, such as alpha, beta or release.
    pub r#type: String,

    #[serde(skip)]
    pub q_patch_overrides: Vec<String>,
}

impl VersionDetails {
    /// Loads a Minecraft instance JSON from disk,
    /// based on a specific `InstanceSelection`
    ///
    /// # Errors
    /// - `details.json` file couldn't be loaded
    /// - `details.json` couldn't be parsed into valid JSON
    pub async fn load(instance: &Instance) -> Result<Self, JsonFileError> {
        Self::load_from_path(&instance.get_instance_path()).await
    }

    /// Loads a Minecraft instance JSON from disk,
    /// based on a path to the root of the instance directory.
    ///
    /// # Errors
    /// - `dir`/`details.json` doesn't exist or isn't a file
    /// - `details.json` file couldn't be loaded
    /// - `details.json` couldn't be parsed into valid JSON
    pub async fn load_from_path(path: &Path) -> Result<Self, JsonFileError> {
        let path = path.join("details.json");
        let file = tokio::fs::read_to_string(&path).await.path(path)?;
        let mut version_json: VersionDetails = serde_json::from_str(&file).json(file)?;
        version_json.fix();
        version_json.validate_paths()?;

        Ok(version_json)
    }

    fn validate_paths(&self) -> Result<(), JsonFileError> {
        if !is_safe_filename(&self.id)
            || !is_safe_filename(&self.assetIndex.id)
            || self
                .logging
                .as_ref()
                .is_some_and(|n| !is_safe_filename(&n.client.file.id))
            || !self.libraries.iter().all(Library::is_path_safe)
        {
            return Err(JsonFileError::Io(IoError::DirEscapeAttack));
        }
        Ok(())
    }

    /// Saves the Minecraft instance JSON to disk
    /// to a specific [`InstanceSelection`] (Minecraft installation).
    pub async fn save(&self, instance: &Instance) -> Result<(), JsonFileError> {
        self.save_to_dir(&instance.get_instance_path()).await
    }

    /// Saves the Minecraft instance JSON to disk
    /// to a `details.json` inside a `dir`.
    pub async fn save_to_dir(&self, dir: &Path) -> Result<(), JsonFileError> {
        debug_assert_eq!(self.q_patch_overrides, [] as [String; 0]);

        let text = serde_json::to_string(self).json_to()?;
        let path = dir.join("details.json");
        tokio::fs::write(&path, text).await.path(path)?;
        Ok(())
    }

    pub async fn apply_tweaks(&mut self, instance: &Instance) -> Result<(), JsonFileError> {
        let patches_path = instance.get_instance_path().join("patches");
        if !patches_path.is_dir() {
            return Ok(());
        }

        let mut dir = tokio::fs::read_dir(&patches_path)
            .await
            .path(patches_path)?;

        while let Ok(Some(dir)) = dir.next_entry().await {
            let path = dir.path();
            if !path.is_file() {
                continue;
            }
            let name = path.file_name().unwrap_or(path.as_os_str());
            pt!("JSON: applying patch: {name:?}");

            let data = tokio::fs::read_to_string(&path).await.path(&path)?;
            let json: VersionDetailsPatch = match serde_json::from_str(&data) {
                Ok(n) => n,
                Err(err) => {
                    err!("Couldn't parse VersionDetails patch: {name:?}, skipping...\n{err}");
                    continue;
                }
            };

            self.patch(json);
        }

        self.validate_paths()?;
        Ok(())
    }

    fn patch(&mut self, json: VersionDetailsPatch) {
        if let Some(args) = json.minecraftArguments {
            self.minecraftArguments = Some(args);
        }
        if let Some(mut libraries) = json.libraries {
            libraries.reverse();
            self.libraries.reverse();
            self.libraries.extend(libraries);
            self.libraries.reverse();
        }
        self.q_patch_overrides.push(json.uid);
        // TODO: More fields in the future
    }

    pub fn fix(&mut self) {
        if self.minimumLauncherVersion.is_none() {
            self.minimumLauncherVersion = Some(3);
        }
        #[cfg(any(
            feature = "simulate_linux_arm64",
            feature = "simulate_linux_arm32",
            all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        self.fix_linux_arm_natives();
        #[cfg(any(target_os = "macos", feature = "simulate_macos_arm64"))]
        self.fix_macos_libs();
        // More fixes in the future
    }

    #[cfg(any(
        feature = "simulate_linux_arm64",
        feature = "simulate_linux_arm32",
        all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    fn fix_linux_arm_natives(&mut self) {
        use crate::json::V_LAST_LINUX_ARM;

        let substr = if cfg!(feature = "simulate_linux_arm64") {
            "linux-arm64"
        } else if cfg!(feature = "simulate_linux_arm32") {
            "linux-arm32"
        } else if cfg!(target_pointer_width = "64") {
            "linux-arm64"
        } else {
            "linux-arm32"
        };

        if self.is_before_or_eq(V_LAST_LINUX_ARM)
            && !crate::json::manifest::BETTERJSONS_BORKED
                .iter()
                .any(|n| n.0 == self.id || n.1 == self.id)
        {
            return;
        }

        // Repair instances saved by builds that rewrote the name/URL below
        // but left the artifact path pointing at the x86_64 jar. Without
        // this, an already-downloaded x86_64 jar at that path in the shared
        // libraries folder shadows the ARM jar (its size check is skipped),
        // so the wrong-arch natives keep getting extracted.
        for lib in &mut self.libraries {
            let Some(name) = &lib.name else { continue };
            if !name.starts_with("org.lwjgl") || !name.ends_with(&format!("natives-{substr}")) {
                continue;
            }
            if let Some(artifact) = lib
                .downloads
                .as_mut()
                .and_then(|downloads| downloads.artifact.as_mut())
            {
                rewrite_natives_artifact_path(artifact, substr);
            }
        }

        if self
            .libraries
            .iter()
            .filter_map(|n| n.name.as_ref())
            .any(|n| n.starts_with("org.lwjgl") && n.contains(substr))
        {
            return;
        }

        // A regression in BetterJSONs, and an inadequacy in mojang JSONs.
        for lib in &mut self.libraries {
            let Some(name) = &mut lib.name else { continue };
            if !name.starts_with("org.lwjgl") || !name.ends_with("natives-linux") {
                continue;
            }
            let Some(downloads) = &mut lib.downloads else {
                continue;
            };
            let Some(artifact) = &mut downloads.artifact else {
                continue;
            };

            let split: Vec<_> = name.split(':').collect();
            let libname = split[1];
            let libver = split[2];
            let libver = libver.split('-').next().unwrap_or(libver);

            let new_url = format!(
                "https://build.lwjgl.org/release/{libver}/bin/{libname}/{libname}-natives-{substr}.jar"
            );
            artifact.url = new_url;
            artifact.size = 0; // Zero skips the check
            // The on-disk path must follow the URL/name, otherwise the ARM
            // jar is stored at (or shadowed by an existing x86_64 jar at)
            // the `natives-linux` path in the shared libraries folder.
            rewrite_natives_artifact_path(artifact, substr);
            if let Some(name_stripped) = name.strip_suffix("linux") {
                *name = format!("{name_stripped}{substr}")
            }

            if let Some(rules) = &mut lib.rules {
                for rule in rules {
                    if let Some(os) = &mut rule.os
                        && os.name.as_ref().is_some_and(|n| n == "linux")
                    {
                        os.arch = Some(Arch::current().json_name().to_owned())
                    }
                }
            }
        }
    }

    #[cfg(any(target_os = "macos", feature = "simulate_macos_arm64"))]
    fn fix_macos_libs(&mut self) {
        for lib in &mut self.libraries {
            let Some(name) = &mut lib.name else { continue };

            // 1. Fix JNA 5.x < 5.13.0 (e.g. 5.8.0, 5.10.0, 5.12.1) crashing on macOS
            //    with `dispatch.c:74` ("snprintf() output has been truncated").
            //    Leaves JNA 3.x/4.x, JNA 5.13.0+, and classifier jars untouched.
            let mut parts = name.split(':');
            if let (Some("net.java.dev.jna"), Some(artifact_id), Some(version), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && (artifact_id == "jna" || artifact_id == "jna-platform")
                && is_affected_jna_5_version(version)
            {
                let (url, path, sha1, size) = if artifact_id == "jna" {
                    (
                        "https://libraries.minecraft.net/net/java/dev/jna/jna/5.15.0/jna-5.15.0.jar",
                        "net/java/dev/jna/jna/5.15.0/jna-5.15.0.jar",
                        "01ee1d80ff44f08280188f7c0e740d57207841ac",
                        2_001_532,
                    )
                } else {
                    (
                        "https://libraries.minecraft.net/net/java/dev/jna/jna-platform/5.15.0/jna-platform-5.15.0.jar",
                        "net/java/dev/jna/jna-platform/5.15.0/jna-platform-5.15.0.jar",
                        "86b502cad57d45da172b5e3231c537b042e296ef",
                        1_376_668,
                    )
                };

                *name = format!("net.java.dev.jna:{artifact_id}:5.15.0");
                lib.url = None;
                lib.natives = None;
                lib.downloads = Some(LibraryDownloads {
                    artifact: Some(LibraryDownloadArtifact {
                        path: Some(path.to_owned()),
                        sha1: sha1.to_owned(),
                        size,
                        url: url.to_owned(),
                    }),
                    classifiers: None,
                });
                continue;
            }

            // 2. Fix ca.weblite:java-objc-bridge:1.0.0 on Apple Silicon (1.0.0 only has
            //    an x86_64 libjcocoa.dylib; 1.1 bundles a universal arm64+x86_64 one).
            #[cfg(any(target_arch = "aarch64", feature = "simulate_macos_arm64"))]
            if name == "ca.weblite:java-objc-bridge:1.0.0" {
                "ca.weblite:java-objc-bridge:1.1".clone_into(name);
                lib.url = None;
                lib.natives = None;
                lib.extract = None;
                lib.downloads = Some(LibraryDownloads {
                        artifact: Some(LibraryDownloadArtifact {
                            path: Some(
                                "ca/weblite/java-objc-bridge/1.1/java-objc-bridge-1.1.jar".to_owned(),
                            ),
                            sha1: "1227f9e0666314f9de41477e3ec277e542ed7f7b".to_owned(),
                            size: 1_330_045,
                            url: "https://libraries.minecraft.net/ca/weblite/java-objc-bridge/1.1/java-objc-bridge-1.1.jar"
                                .to_owned(),
                        }),
                        classifiers: None,
                    });
            }
        }
    }

    #[must_use]
    pub fn is_legacy_texturepacks(&self) -> bool {
        self.is_before_or_eq(V_LAST_TEXTUREPACK)
    }

    #[must_use]
    pub fn is_lwjgl2(&self) -> bool {
        self.is_before_or_eq(V_1_12_2) && !self.id.ends_with("-lwjgl3")
    }

    #[must_use]
    pub fn is_before_or_eq(&self, release_time: &str) -> bool {
        match DateTime::parse_from_rfc3339(release_time) {
            Ok(rt) => self.releaseTime <= rt,
            Err(err) => {
                err!("Could not parse date/time: {err}");
                false
            }
        }
    }

    #[must_use]
    pub fn is_after_or_eq(&self, release_time: &str) -> bool {
        match DateTime::parse_from_rfc3339(release_time) {
            Ok(rt) => self.releaseTime >= rt,
            Err(err) => {
                err!("Could not parse date/time: {err}");
                false
            }
        }
    }

    #[must_use]
    pub fn is_legacy_version(&self) -> bool {
        self.is_before_or_eq(V_1_5_2)
    }

    #[must_use]
    pub fn get_id(&self) -> Cow<'_, str> {
        let id = self.id.strip_suffix("-lwjgl3").unwrap_or(&self.id);

        normalize_game_id(id)
    }

    #[must_use]
    pub fn eq_id(&self, id: &str) -> bool {
        id == self.id
            || if let Some(s) = self.id.strip_suffix("-lwjgl3") {
                id == s
            } else {
                false
            }
            || id == self.get_id()
    }

    #[must_use]
    pub fn is_lwjgl3(&self) -> bool {
        self.id.ends_with("-lwjgl3") || !self.is_before_or_eq(V_1_12_2)
    }
}

/// Points a rewritten Linux ARM natives artifact at its own on-disk path
/// (e.g. `...-natives-linux-arm64.jar` instead of `...-natives-linux.jar`)
/// and drops the x86_64 jar's checksum/size, which no longer describe it.
#[cfg(any(
    feature = "simulate_linux_arm64",
    feature = "simulate_linux_arm32",
    all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm"))
))]
fn rewrite_natives_artifact_path(artifact: &mut LibraryDownloadArtifact, substr: &str) {
    let Some(path) = &mut artifact.path else {
        return;
    };
    let Some(stripped) = path.strip_suffix("natives-linux.jar") else {
        return;
    };
    *path = format!("{stripped}natives-{substr}.jar");
    artifact.sha1.clear();
    artifact.size = 0; // Zero skips the check
}

pub(super) fn normalize_game_id(id: &str) -> Cow<'_, str> {
    if !id.starts_with('2') {
        return Cow::Borrowed(id);
    }
    let is_malformed_snapshot = id.contains("-snap") && !id.contains("-snapshot-");
    let is_malformed_rc = id.contains("-rc") && !id.contains("-rc-");
    let is_malformed_pre = id.contains("-pre") && !id.contains("-pre-");

    if is_malformed_snapshot {
        Cow::Owned(id.replace("-snap", "-snapshot-"))
    } else if is_malformed_rc {
        Cow::Owned(id.replace("-rc", "-rc-"))
    } else if is_malformed_pre {
        Cow::Owned(id.replace("-pre", "-pre-"))
    } else {
        Cow::Borrowed(id)
    }
}

#[cfg(any(target_os = "macos", feature = "simulate_macos_arm64"))]
fn is_affected_jna_5_version(version: &str) -> bool {
    let mut parts = version.split('.');
    let Some(major) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let Some(minor_part) = parts.next() else {
        return false;
    };
    let minor_digits = minor_part
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
    let Ok(minor) = minor_digits.parse::<u32>() else {
        return false;
    };
    major == 5 && minor < 13
}

impl Default for VersionDetails {
    // This is only placeholder to pass into stuff where it's not important.
    // Do not use as actual information!
    fn default() -> Self {
        let time = chrono::Local::now().fixed_offset();
        Self {
            assetIndex: AssetIndexInfo::default(),
            assets: "29".to_owned(),
            downloads: Downloads::default(),
            id: "1.21.11".to_owned(),
            javaVersion: None,
            libraries: Vec::new(),
            logging: None,
            mainClass: "net.minecraft.client.main.Main".to_owned(),
            minecraftArguments: None,
            arguments: None,
            minimumLauncherVersion: None,
            releaseTime: time,
            time,
            r#type: "release".to_owned(),
            q_patch_overrides: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[allow(non_snake_case)]
pub struct VersionDetailsPatch {
    libraries: Option<Vec<Library>>,
    minecraftArguments: Option<String>,
    uid: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Arguments {
    #[serde(default)]
    game: Vec<Arg>,
    #[serde(default)]
    jvm: Vec<Arg>,
}

impl Arguments {
    pub fn game(&self) -> impl Iterator<Item = String> {
        self.game.iter().filter_map(|n| n.get()).map(str::to_owned)
    }

    pub fn jvm(&self) -> impl Iterator<Item = String> {
        self.jvm.iter().filter_map(|n| n.get()).map(str::to_owned)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Arg {
    Plain(String),
    Object(ArgObj),
}

impl Arg {
    #[must_use]
    pub fn get(&self) -> Option<&str> {
        match self {
            Arg::Plain(s) => Some(s),
            Arg::Object(obj) => obj.get(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ArgObj {
    pub rules: Vec<Rule>,
    pub value: ArgValue,
}

impl ArgObj {
    pub fn get(&self) -> Option<&str> {
        // TODO: implement rules
        // No one really cares about rules, so this is just a placeholder for now.
        None
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum ArgValue {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RuleFeatures {
    #[serde(default = "btrue")]
    pub has_instance_id: bool,
    #[serde(default = "btrue")]
    pub has_instance_name: bool,
}

fn btrue() -> bool {
    true
}

#[allow(non_snake_case)]
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AssetIndexInfo {
    pub id: String,
    sha1: String,
    size: usize,
    totalSize: usize,
    pub url: String,
}

impl Default for AssetIndexInfo {
    fn default() -> Self {
        Self {
            id: "29".to_owned(),
            sha1: String::new(),
            size: 529_372,
            totalSize: 440_970_807,
            url: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Downloads {
    pub client: Download,
    // pub client_mappings: Option<Download>,
    pub server: Option<Download>,
    // pub server_mappings: Option<Download>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Download {
    sha1: String,
    size: usize,
    pub url: String,
}

#[allow(non_snake_case)]
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct JavaVersionJson {
    component: String,
    pub majorVersion: usize,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Library {
    pub downloads: Option<LibraryDownloads>,
    pub extract: Option<LibraryExtract>,
    pub name: Option<String>,
    pub rules: Option<Vec<Rule>>,
    pub natives: Option<BTreeMap<String, String>>,
    // Fabric:
    // pub sha1: Option<String>,
    // pub sha256: Option<String>,
    // pub size: Option<usize>,
    // pub sha512: Option<String>,
    // pub md5: Option<String>,
    pub url: Option<String>,
}

impl Library {
    /// Returns whether all paths derived from this library stay inside
    /// the libraries directory.
    #[must_use]
    pub fn is_path_safe(&self) -> bool {
        if let Some(artifact) = self.downloads.as_ref().and_then(|d| d.artifact.as_ref())
            && !is_safe_relative_path(&artifact.get_path())
        {
            return false;
        }

        if let (Some(name), Some(url)) = (&self.name, &self.url)
            && self.downloads.is_none()
        {
            if name.split(':').count() < 3 {
                return false;
            }
            let flib = self.fabric_lib(name, url);
            if !is_safe_relative_path(&flib.get_path())
                || !is_safe_relative_path(&flib.get_path_dir())
                || !is_safe_relative_path(&flib.get_old_path())
            {
                return false;
            }
        }

        true
    }

    pub async fn fix(&self, dir: &Path) {
        if let Some(name) = &self.name
            && let Some(url) = &self.url
            && self.downloads.is_none()
        {
            // Fabric
            let f = self.fabric_lib(name, url);
            let old = dir.join(f.get_old_path());

            let new = dir.join(f.get_path_dir());
            _ = tokio::fs::create_dir_all(&new).await;

            let new = dir.join(f.get_path());
            _ = tokio::fs::rename(&old, &new).await;
            // If it errored, the migration wasn't necessary anyway
        }
    }

    #[must_use]
    #[allow(clippy::missing_panics_doc)] // will never panic
    pub fn get_artifact(&self) -> Option<LibraryDownloadArtifact> {
        match (&self.name, self.downloads.as_ref(), self.url.as_ref()) {
            (
                _,
                Some(LibraryDownloads {
                    artifact: Some(artifact),
                    ..
                }),
                _,
            ) => Some(artifact.clone()),
            (Some(name), None, Some(url)) => {
                let flib = self.fabric_lib(name, url);
                Some(LibraryDownloadArtifact {
                    path: Some(flib.get_path()),
                    sha1: String::new(),
                    size: 0,
                    url: flib.get_url()?,
                })
            }
            _ => None,
        }
    }

    fn fabric_lib(&self, name: &str, url: &str) -> super::fabric::Library {
        super::fabric::Library {
            name: name.to_owned(),
            url: Some(if url.ends_with('/') {
                url.to_owned()
            } else {
                format!("{url}/")
            }),
            rules: self.rules.clone(),
        }
    }

    /// Whether this library should be downloaded and used on the current platform.
    ///
    /// Minecraft JSONs come in several flavours, and each encodes platform
    /// eligibility differently:
    ///
    /// - **BetterJSONs lwjgl2**: `downloads.classifiers` plus a `natives` map.
    /// - **BetterJSONs lwjgl3**: one library per native variant, with
    ///   `rules[].os.arch` set for non-x86_64 builds.
    /// - **Mojang lwjgl3**: one library per native variant, but `rules` only
    ///   contain `os.name`; the architecture is encoded in the library name.
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        match &self.rules {
            // Rules decide eligibility, but a library with a native classifier
            // for the current platform is always allowed (legacy behaviour).
            Some(rules) => self.rules_allow(rules) || self.get_native_url().is_some(),
            None => true,
        }
    }

    /// Evaluates a list of rules against the current platform.
    fn rules_allow(&self, rules: &[Rule]) -> bool {
        let mut allowed = false;

        for rule in rules {
            if !rule.matches_platform() {
                continue;
            }

            // Mojang's lwjgl3 JSONs omit `os.arch` from native rules, so the
            // architecture has to be inferred from the library name instead.
            let rule_has_arch = rule.os.as_ref().is_some_and(|os| os.arch.is_some());
            if !rule_has_arch
                && self.is_native_library()
                && !Arch::current().matches_name(self.name.as_deref().unwrap_or_default())
            {
                continue;
            }

            allowed = rule.action.is_allowed();
        }

        allowed
    }

    /// Whether this library is a native (platform-specific) library.
    fn is_native_library(&self) -> bool {
        self.name.as_deref().is_some_and(|n| n.contains("native"))
    }

    /// Whether this is an LWJGL 3 library.
    fn is_lwjgl3(&self) -> bool {
        self.name
            .as_deref()
            .is_some_and(|n| n.contains("org.lwjgl:lwjgl"))
    }

    /// Returns the URL of the native classifier that applies to the current
    /// platform, for libraries that use the `natives` + `downloads.classifiers`
    /// format (BetterJSONs lwjgl2).
    #[must_use]
    pub fn get_native_url(&self) -> Option<String> {
        let natives = self.natives.as_ref()?;
        let downloads = self.downloads.as_ref()?;
        let classifiers = downloads.classifiers.as_ref()?;

        let arch = Arch::current();

        #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
        if self
            .name
            .as_ref()
            .is_some_and(|n| n == "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209")
        {
            return Some("https://files.betacraft.uk/launcher/v2/assets/libraries/lwjgl/lwjgl-2.9.6-natives-windows-aarch64.jar".to_owned());
        }

        for key in self.native_keys() {
            let Some(classifier_name) = natives.get(&key) else {
                continue;
            };

            let url = if let Some(classifier) = classifiers.get(classifier_name) {
                classifier.url.clone()
            } else if let Some(artifact) = &downloads.artifact {
                // Fallback for JSONs that reference a classifier that isn't
                // listed under `downloads.classifiers`.
                let base = artifact.url.strip_suffix(".jar").unwrap_or(&artifact.url);
                format!("{base}-{classifier_name}.jar")
            } else {
                continue;
            };

            // theofficialgman's ARM builds use the generic key (e.g. `linux`)
            // with an arch-specific URL, so verify the URL matches the arch.
            if self.is_lwjgl3() && key == OS_NAME {
                match Arch::from_name(&url) {
                    Some(url_arch) if url_arch != arch => continue,
                    None if arch != Arch::X86_64 => continue,
                    _ => {}
                }
            }

            return Some(url);
        }

        None
    }

    /// Whether the `natives` map has an entry for the current platform.
    #[must_use]
    pub fn has_native_for_platform(&self) -> bool {
        let Some(natives) = &self.natives else {
            return false;
        };
        self.native_keys()
            .iter()
            .any(|key| natives.contains_key(key))
    }

    /// The keys to look up in the `natives` map, most specific first.
    ///
    /// theofficialgman's ARM lwjgl3 builds use the generic key (e.g. `linux`)
    /// even on ARM, so they get a fallback. Other libraries must use the
    /// arch-specific key, otherwise they would pick up x86_64 natives on ARM.
    fn native_keys(&self) -> Vec<String> {
        let arch = Arch::current();
        let mut keys = Vec::with_capacity(2);
        if arch == Arch::X86_64 {
            keys.push(OS_NAME.to_owned());
        } else {
            keys.push(format!("{OS_NAME}-{ARCH}"));
            if self.is_lwjgl3() {
                keys.push(OS_NAME.to_owned());
            }
        }
        keys
    }
}

/// The CPU architecture, as used by Minecraft's JSON files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arch {
    X86_64,
    X86,
    Arm64,
    Arm32,
}

impl Arch {
    /// The architecture of the machine we're running on.
    #[must_use]
    pub fn current() -> Self {
        cfg_if! {
            if #[cfg(any(feature = "simulate_linux_arm64", feature = "simulate_macos_arm64"))] {
                Self::Arm64
            } else if #[cfg(feature = "simulate_linux_arm32")] {
                Self::Arm32
            } else if #[cfg(target_arch = "aarch64")] {
                Self::Arm64
            } else if #[cfg(target_arch = "arm")] {
                Self::Arm32
            } else if #[cfg(target_arch = "x86")] {
                Self::X86
            } else {
                Self::X86_64
            }
        }
    }

    /// The value used in the `os.arch` field of library rules.
    #[must_use]
    pub fn json_name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::X86 => "x86",
            Self::Arm64 => "aarch64",
            Self::Arm32 => "arm",
        }
    }

    /// Parses the architecture mentioned in a library name or URL.
    /// Returns `None` if no architecture is mentioned.
    #[must_use]
    pub(super) fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name.contains("aarch64") || name.contains("aarch_64") || name.contains("arm64") {
            Some(Self::Arm64)
        } else if name.contains("arm32") || name.contains("arm") {
            Some(Self::Arm32)
        } else if name.contains("x86_64")
            || name.contains("x86-64")
            || name.contains("amd64")
            || name.contains("x64")
        {
            Some(Self::X86_64)
        } else if name.contains("x86") || name.contains("i386") || name.contains("i686") {
            Some(Self::X86)
        } else {
            None
        }
    }

    /// Whether a library name targets this architecture.
    #[must_use]
    pub fn matches_name(self, name: &str) -> bool {
        if let Some(arch) = Self::from_name(name) {
            return arch == self;
        }

        // No architecture mentioned: `:natives-*` variants are x86_64 builds,
        // while other libraries are architecture-independent.
        self == Self::X86_64 || !name.contains(":natives-")
    }
}

impl Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct(&if let Some(name) = &self.name {
            format!("Library ({name})")
        } else {
            "Library".to_owned()
        });
        let mut s = &mut s;
        if let Some(downloads) = &self.downloads {
            s = s.field("downloads", &downloads);
        }
        if let Some(extract) = &self.extract {
            s = s.field("extract", &extract);
        }
        if let Some(rules) = &self.rules {
            if rules.len() == 1 {
                s = s.field("rule", &rules[0]);
            } else {
                s = s.field("rules", &rules);
            }
        }
        if let Some(natives) = &self.natives {
            s = s.field("natives", &natives);
        }
        if let Some(url) = &self.url {
            s = s.field("url", &url);
        }
        s.finish()
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LibraryExtract {
    // exclude: Vec<String>, // Mojang only used this for META-INF anyway...
    name: Option<String>,
}

impl Debug for LibraryExtract {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(name) = &self.name {
            write!(f, "LibraryExtract({name})")
        } else {
            write!(f, "LibraryExtract")
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LibraryDownloads {
    pub artifact: Option<LibraryDownloadArtifact>,
    // pub name: Option<String>,
    pub classifiers: Option<BTreeMap<String, LibraryClassifier>>,
}

impl Debug for LibraryDownloads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.artifact, &self.classifiers) {
            (None, None) => write!(f, "LibraryDownloads(None)"),
            (None, Some(classifiers)) => {
                if f.alternate() {
                    write!(f, "classifiers: {classifiers:#?}")
                } else {
                    write!(f, "classifiers({classifiers:?})")
                }
            }
            (Some(artifact), None) => {
                if f.alternate() {
                    write!(f, "artifact: {artifact:#?}")
                } else {
                    write!(f, "artifact({artifact:?})")
                }
            }
            (Some(artifact), Some(classifiers)) => f
                .debug_struct("LibraryDownloads")
                .field("artifact", artifact)
                .field("classifiers", classifiers)
                .finish(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LibraryClassifier {
    // pub path: Option<String>,
    sha1: String,
    size: serde_json::Number,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Rule {
    action: RulePolicy,
    os: Option<RuleOS>,
    features: Option<RuleFeatures>,
}

impl Rule {
    /// Whether this rule applies to the current platform.
    fn matches_platform(&self) -> bool {
        let Some(os) = &self.os else {
            return true;
        };

        if let Some(name) = &os.name
            && !OS_NAMES.contains(&name.as_str())
        {
            return false;
        }

        if let Some(arch) = &os.arch
            && arch != Arch::current().json_name()
        {
            return false;
        }

        true
    }
}

impl Debug for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(os) = &self.os {
            write!(f, "Rule({} for {os:?})", self.action)
        } else {
            write!(f, "Rule({})", self.action)
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "lowercase")]
enum RulePolicy {
    Allow,
    Disallow,
}

impl std::fmt::Display for RulePolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RulePolicy::Allow => write!(f, "allow"),
            RulePolicy::Disallow => write!(f, "disallow"),
        }
    }
}

impl RulePolicy {
    fn is_allowed(&self) -> bool {
        matches!(self, RulePolicy::Allow)
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct RuleOS {
    name: Option<String>,
    arch: Option<String>,
    // pub version: Option<String>, // Regex for OS version. TODO: Use this
}

impl Debug for RuleOS {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(os) = &self.name {
            if let Some(arch) = &self.arch {
                write!(f, "os: {os}, arch: {arch}")?;
            } else {
                write!(f, "os: {os}")?;
            }
        } else if let Some(arch) = &self.arch {
            write!(f, "arch: {arch}")?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LibraryDownloadArtifact {
    path: Option<String>,
    sha1: String,
    size: u64,
    pub url: String,
}

impl Debug for LibraryDownloadArtifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("LibraryDownloadArtifact");
        let mut s = &mut s;
        if let Some(path) = &self.path {
            s = s.field("path", path);
        }
        s = s.field("url", &self.url);
        s = s.field("sha1", &self.sha1);
        s = s.field("size", &self.size);
        s.finish()
    }
}

impl LibraryDownloadArtifact {
    #[must_use]
    pub fn expected_size(&self) -> Option<u64> {
        (self.size > 0).then_some(self.size)
    }

    #[must_use]
    pub fn get_path(&self) -> String {
        self.path.clone().unwrap_or_else(|| {
            // https://libraries.minecraft.net/net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar
            // -> libraries.minecraft.net/net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar
            let url = self
                .url
                .strip_prefix("https://")
                .or(self.url.strip_prefix("http://"))
                .unwrap_or(&self.url);

            // libraries.minecraft.net/net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar
            // -> net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar
            if let Some(pos) = url.find('/') {
                url[pos + 1..].to_string()
            } else {
                url.to_string()
            }
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Logging {
    pub client: LoggingClient,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LoggingClient {
    argument: String,
    pub file: LoggingClientFile,
    r#type: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LoggingClientFile {
    pub id: String,
    sha1: String,
    size: usize,
    pub url: String,
}
