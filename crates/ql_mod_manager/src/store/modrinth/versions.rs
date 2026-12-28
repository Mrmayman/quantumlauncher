use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use chrono::DateTime;
use ql_core::{
    CLIENT, IntoJsonError,
    request::{QL_USER_AGENT, check_for_success},
};
use serde::Deserialize;

use crate::{rate_limiter::RATE_LIMITER, store::local_json::ModFile};

use super::ModError;

#[derive(Deserialize, Debug, Clone)]
pub struct ModVersion {
    pub project_id: Arc<str>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub name: Arc<str>,
    pub version_number: String,
    pub version_type: String,
    pub date_published: DateTime<chrono::FixedOffset>,
    pub files: Vec<ModFile>,
    pub dependencies: Vec<Dependency>,
}

impl ModVersion {
    pub async fn download(
        project_id: &str,
        game_version: Option<&str>,
    ) -> Result<Vec<Self>, ModError> {
        RATE_LIMITER.lock().await;
        let url = format!("https://api.modrinth.com/v2/project/{project_id}/version");
        let mut req = CLIENT
            .get(&url)
            .header("User-Agent", QL_USER_AGENT)
            .query(&[("include_changelog", "false")]);

        if let Some(gv) = game_version {
            let gv_json = serde_json::to_string(&[gv]).json_to()?;
            req = req.query(&[("game_versions", gv_json)]);
        }

        let response = req.send().await?;
        check_for_success(&response)?;
        let text = response.text().await?;
        Ok(serde_json::from_str(&text).json(text)?)
    }

    pub async fn get_version(version_id: &str) -> Result<Self, ModError> {
        RATE_LIMITER.lock().await;
        let url = format!("https://api.modrinth.com/v2/version/{version_id}");
        let response = CLIENT
            .get(&url)
            .header("User-Agent", QL_USER_AGENT)
            .send()
            .await?;
        check_for_success(&response)?;
        let text = response.text().await?;
        Ok(serde_json::from_str(&text).json(text)?)
    }

    pub async fn get_by_hashes(hashes: &[&str]) -> Result<HashMap<String, Self>, ModError> {
        let unique: Vec<&str> = {
            let mut seen = HashSet::with_capacity(hashes.len());
            hashes.iter().copied().filter(|h| seen.insert(*h)).collect()
        };
        if unique.is_empty() {
            return Ok(HashMap::new());
        }

        let mut out = HashMap::with_capacity(unique.len());
        for chunk in unique.chunks(250) {
            RATE_LIMITER.lock().await;
            let response = CLIENT
                .post("https://api.modrinth.com/v2/version_files")
                .header("User-Agent", QL_USER_AGENT)
                .json(&serde_json::json!({
                    "hashes": chunk,
                    "algorithm": "sha1",
                }))
                .send()
                .await?;
            check_for_success(&response)?;
            let text = response.text().await?;
            let map: HashMap<String, Self> = serde_json::from_str(&text).json(text)?;
            out.extend(map);
        }

        Ok(out)
    }
}

#[derive(Deserialize, Debug, Clone)]
#[allow(clippy::struct_field_names)]
pub struct Dependency {
    pub version_id: Option<String>,
    pub project_id: Option<Arc<str>>,
    pub dependency_type: String,
}
