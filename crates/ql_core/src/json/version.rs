use std::{borrow::Cow, collections::BTreeMap, fmt::Debug, path::Path};

use cfg_if::cfg_if;
use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::{
    Instance, IntoIoError, IntoJsonError, JsonFileError, OS_NAME, err,
    json::{V_1_5_2, V_LAST_TEXTUREPACK},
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

        Ok(version_json)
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

    fn fix(&mut self) {
        if self.minimumLauncherVersion.is_none() {
            self.minimumLauncherVersion = Some(3);
        }
        // More fixes in the future
    }

    #[must_use]
    pub fn is_legacy_texturepacks(&self) -> bool {
        self.is_before_or_eq(V_LAST_TEXTUREPACK)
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
}

fn normalize_game_id(id: &str) -> Cow<'_, str> {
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

#[test]
fn test_normalize_game_id() {
    assert_eq!(normalize_game_id("1.21.1"), "1.21.1");
    assert_eq!(normalize_game_id("1.21.1-pre1"), "1.21.1-pre1");
    assert_eq!(normalize_game_id("26.1-pre1"), "26.1-pre-1");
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
                let flib = super::fabric::Library {
                    name: name.clone(),
                    url: Some(if url.ends_with('/') {
                        url.clone()
                    } else {
                        format!("{url}/")
                    }),
                    rules: self.rules.clone(),
                };
                Some(LibraryDownloadArtifact {
                    path: Some(flib.get_path()),
                    sha1: String::new(),
                    size: serde_json::Number::from_u128(0).unwrap(),
                    url: flib.get_url()?,
                })
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn is_allowed(&self) -> bool {
        let mut allowed: bool = true;

        if let Some(ref rules) = self.rules {
            allowed = false;

            for rule in rules {
                let Some(ref os) = rule.os else { continue };
                if let Some(ref osname) = os.name {
                    cfg_if!(
                        if #[cfg(any(
                            target_arch = "aarch64",
                            target_arch = "arm",
                            target_arch = "x86",
                            feature = "simulate_linux_arm64",
                            feature = "simulate_macos_arm64",
                            feature = "simulate_linux_arm32",
                        ))] {
                            if osname == format!("{OS_NAME}-{ARCH}") {
                                allowed = rule.action.is_allowed();
                            }
                            if let Some(libname) = &self.name {
                                if osname == OS_NAME && libname.contains(ARCH) {
                                    allowed = rule.action.is_allowed();
                                }
                            }
                        } else {
                            if osname == OS_NAME {
                                allowed = rule.action.is_allowed();
                            }
                        }
                    );

                    #[cfg(any(
                        all(target_os = "macos", target_arch = "aarch64"),
                        feature = "simulate_macos_arm64"
                    ))]
                    if osname == OS_NAME
                        && self.name.as_ref().is_some_and(|n| {
                            n.contains("natives-macos-arm64")
                                || n == "ca.weblite:java-objc-bridge:1.1"
                        })
                    {
                        allowed = rule.action.is_allowed();
                    }
                }
                if let Some(ref arch) = os.arch {
                    println!("ARCH SPOTTED: {self:#?}");
                }
            }
        }

        if let Some(classifiers) = self.downloads.as_ref().and_then(|n| n.classifiers.as_ref())
            && supports_os(classifiers)
        {
            allowed = true;
        }

        allowed
    }
}

fn supports_os(classifiers: &BTreeMap<String, LibraryClassifier>) -> bool {
    classifiers.iter().any(|(k, _)| {
        OS_NAMES
            .iter()
            .any(|n| k.starts_with(&format!("natives-{n}")))
    })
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
    pub exclude: Vec<String>,
    name: Option<String>,
}

impl Debug for LibraryExtract {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(name) = &self.name {
            write!(f, "({name}), exclude: {:?}", self.exclude)
        } else {
            write!(f, "exclude: {:?}", self.exclude)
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
            (None, None) => write!(f, "LibraryDownloads: None {{}}"),
            (None, Some(classifiers)) => {
                if f.alternate() {
                    write!(f, "classifiers: {classifiers:#?}")
                } else {
                    write!(f, "classifiers: {classifiers:?}")
                }
            }
            (Some(artifact), None) => {
                if f.alternate() {
                    write!(f, "artifact: {artifact:#?}")
                } else {
                    write!(f, "artifact: {artifact:?}")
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

impl Debug for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(os) = &self.os {
            write!(f, "{} for {os:?}", self.action)
        } else {
            write!(f, "{}", self.action)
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
    size: serde_json::Number,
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
        s = s.field("size", &self.size.as_i64());
        s.finish()
    }
}

impl LibraryDownloadArtifact {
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
