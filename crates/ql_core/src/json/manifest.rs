use std::sync::LazyLock;

use crate::{
    JsonDownloadError, download,
    json::{V_1_12_2, V_A_1_0_15},
};
use chrono::DateTime;
use serde::Deserialize;

static MANIFEST: LazyLock<tokio::sync::RwLock<Option<Manifest>>> =
    LazyLock::new(|| tokio::sync::RwLock::new(None));

const BETTERJSONS_BORKED: &[(&str, &str)] = &[
    ("26.2-pre1", "26.2-pre-1"),
    ("26.1-pre1", "26.1-pre-1"),
    ("26.1-snap11", "26.1-snapshot-11"),
    ("26.1-snap10", "26.1-snapshot-10"),
    ("26.1-snap9", "26.1-snapshot-9"),
    ("26.1-snap8", "26.1-snapshot-8"),
];

const SNAPSHOT_PREFIXES: &[&str] = &[
    "26.1-snap",
    "18w",
    "19w",
    "20w",
    "21w",
    "22w",
    "23w",
    "24w",
    "25w",
];

const APRIL_FOOLS: &[&str] = &[
    "3D Shareware v1.34",
    "20w14infinite",
    "22w13oneblockatatime",
    "25w14craftmine",
];
const APRIL_FOOLS_PREFIXES: &[&str] = &["23w13a_or_b", "24w14potato", "1.RV"];

/// An official Minecraft version manifest
/// (list of all versions and their download links)
#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    latest: Latest,
    pub versions: Vec<ManifestVersion>,
}

impl Manifest {
    /// Downloads a complete manifest by combining:
    /// - A *curated, but outdated* manifest
    ///   ([BetterJSONs](https://mcphackers.org/BetterJSONs/version_manifest_v2.json)).
    /// - An *up-to-date but unpolished* manifest: <https://launchermeta.mojang.com/mc/game/version_manifest_v2.json>
    ///
    /// This ensures a consistent, high-quality manifest by preserving curated data
    /// for older versions (up to `1.21.11`) and appending newer versions
    /// from the official or forked manifests.
    ///
    /// # Errors
    /// Returns an error if either file cannot be downloaded or parsed into JSON.
    pub async fn download() -> Result<Manifest, JsonDownloadError> {
        if let Some(m) = MANIFEST.read().await.clone() {
            return Ok(m);
        }
        let manifest = Self::load().await?;
        *MANIFEST.write().await = Some(manifest.clone());
        Ok(manifest)
    }

    #[allow(unused)]
    async fn load() -> Result<Manifest, JsonDownloadError> {
        // An out-of-date but curated manifest
        const OLDER_VERSIONS_JSON: &str =
            "https://mcphackers.org/BetterJSONs/version_manifest_v2.json";
        // An up-to-date manifest that lacks some fixes/polish
        const NEWER_VERSIONS_JSON: &str =
            "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json";

        let old = download(OLDER_VERSIONS_JSON).uncached();
        let new = download(NEWER_VERSIONS_JSON).uncached();

        let (mut older_manifest, mut newer_manifest) =
            tokio::try_join!(old.json::<Self>(), new.json::<Self>())?;

        let last_lwjgl2 =
            DateTime::parse_from_rfc3339(V_1_12_2).expect("statically known to be valid");
        older_manifest.versions.retain(|n| {
            let is_already_lwjgl3 = n.releaseTime > last_lwjgl2;
            !(n.id.ends_with("-lwjgl3") && is_already_lwjgl3)
        });

        // BetterJSONs doesn't label their versions properly
        for version in &mut older_manifest.versions {
            // This exact order of transformation is important
            if APRIL_FOOLS.contains(&version.id.as_str())
                || APRIL_FOOLS_PREFIXES
                    .iter()
                    .any(|n| version.id.starts_with(n))
            {
                version.r#type = "april-fools".to_owned();
            } else if version.id.contains("-pre")
                || version.id.contains("-rc")
                || SNAPSHOT_PREFIXES.iter().any(|n| version.id.starts_with(n))
            {
                version.r#type = "snapshot".to_owned();
            }
        }

        for &(borked, working) in BETTERJSONS_BORKED {
            let Some(working_version) = newer_manifest.find_name(working).cloned() else {
                continue;
            };
            let Some(slot) = older_manifest.versions.iter_mut().find(|n| n.id == borked) else {
                continue;
            };
            *slot = working_version;
        }

        if let Some(latest_time) = older_manifest.versions.first().map(|n| n.releaseTime) {
            older_manifest.versions.splice(
                0..0,
                take_versions_newer_than(&newer_manifest.versions, latest_time),
            );
        }

        older_manifest.fix_latest_release(&newer_manifest.latest.release);

        Ok(older_manifest)
    }

    /// Makes sure `latest.release` points to a version that's in the list.
    ///
    /// BetterJSONs may use names like `26.3-lwjgl3` there,
    /// which are filtered out of the list in [`Manifest::load`].
    fn fix_latest_release(&mut self, official: &str) {
        let current = &self.latest.release;
        let fixed = [
            official,
            current,
            current.strip_suffix("-lwjgl3").unwrap_or(current),
        ]
        .into_iter()
        .find(|n| self.find_name(n).is_some())
        .map(str::to_owned);

        if let Some(fixed) = fixed {
            self.latest.release = fixed;
        }
    }

    /// Looks up a version by its name.
    /// This searches for an *exact match*.
    #[must_use]
    pub fn find_name(&self, name: &str) -> Option<&ManifestVersion> {
        self.versions.iter().find(|n| n.id == name)
    }

    /// Gets the latest stable release
    ///
    /// This only returns a `None` if the .latest field's
    /// data is *wrong* (impossible normally, if you just
    /// [`Manifest::download`] it). So it's mostly safe
    /// to unwrap.
    #[must_use]
    pub fn get_latest_release(&self) -> Option<&ManifestVersion> {
        self.find_name(&self.latest.release)
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Latest {
    release: String,
    // snapshot: String, // NOTE: on some manifests this points to nonexistent versions, so guard against it
}

#[allow(non_snake_case)]
#[derive(Deserialize, Clone, Debug)]
pub struct ManifestVersion {
    pub id: String,
    pub r#type: String,
    pub url: String,
    // time: String,
    pub releaseTime: DateTime<chrono::FixedOffset>,
}

impl ManifestVersion {
    #[must_use]
    pub fn guess_if_supports_server(id: &str) -> bool {
        if id.starts_with("inf-") || id.starts_with("in-") || id.starts_with("pc-") {
            return false;
        }
        if let Some(name) = id.strip_prefix("c0.") {
            if name.contains("_st") || name.contains("-s") {
                return false;
            }
            if name.starts_with("0.11")
                || name.starts_with("0.12")
                || name.starts_with("0.13")
                || name.starts_with("0.14")
                || name.starts_with("0.15")
            {
                return false;
            }
        }
        true
    }

    #[must_use]
    #[allow(clippy::missing_panics_doc)] // will never panic
    pub fn supports_server(&self) -> bool {
        if !Self::guess_if_supports_server(&self.id) {
            return false;
        }

        if self.id.starts_with("a1.") {
            // Minecraft a1.0.15: Added multiplayer to alpha
            let a1_0_15 =
                DateTime::parse_from_rfc3339(V_A_1_0_15).expect("statically known to be valid");
            if self.releaseTime < a1_0_15 {
                return false;
            }
        }
        true
    }
}

fn take_versions_newer_than(
    vec: &[ManifestVersion],
    time: DateTime<chrono::FixedOffset>,
) -> Vec<ManifestVersion> {
    if let Some(pos) = vec.iter().position(|n| n.releaseTime <= time) {
        vec[..pos].to_vec()
    } else {
        vec.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latest_release(latest: &str, versions: &[&str], official: &str) -> Option<String> {
        let mut manifest = Manifest {
            latest: Latest {
                release: latest.to_owned(),
            },
            versions: versions
                .iter()
                .map(|id| ManifestVersion {
                    id: (*id).to_owned(),
                    r#type: "release".to_owned(),
                    url: String::new(),
                    releaseTime: DateTime::parse_from_rfc3339(V_1_12_2).unwrap(),
                })
                .collect(),
        };
        manifest.fix_latest_release(official);
        manifest.get_latest_release().map(|n| n.id.clone())
    }

    #[test]
    fn latest_release_is_in_list() {
        // A snapshot being first in the list shouldn't matter
        let versions = &["26.5-snapshot-1", "26.4.1", "26.4-snap5", "26.3"];
        assert_eq!(
            latest_release("26.3-lwjgl3", versions, "26.4.1").as_deref(),
            Some("26.4.1")
        );
        // Official one isn't in the list
        assert_eq!(
            latest_release("26.3-lwjgl3", versions, "26.6").as_deref(),
            Some("26.3")
        );
    }
}
