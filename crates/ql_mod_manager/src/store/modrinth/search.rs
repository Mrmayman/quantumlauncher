use std::{collections::BTreeMap, sync::Arc};

use ql_core::{
    IntoJsonError, Loader,
    request::{QL_USER_AGENT, check_for_success},
};
use serde::Deserialize;

use crate::store::{ModError, Query, QueryType};

pub async fn do_request(query: &Query, offset: usize) -> Result<Search, ModError> {
    const SEARCH_URL: &str = "https://api.modrinth.com/v2/search";

    let mut params = BTreeMap::from([("limit", "100".to_owned()), ("offset", offset.to_string())]);
    if !query.name.is_empty() {
        params.insert("query", query.name.clone());
    }
    params.insert(
        "index",
        query
            .sort_by
            .get_modrinth_id()
            .ok_or(ModError::SortByNotSupported(query.sort_by))?
            .to_owned(),
    );

    let mut filters = vec![
        vec![format!("project_type:{}", query.kind.to_modrinth_str())],
        vec![format!("versions:{}", query.version)],
    ];

    if let QueryType::Mods | QueryType::ModPacks = query.kind
        && !query.loader.is_vanilla()
    {
        let mut loader_facets = vec![format!("categories:'{}'", query.loader.to_modrinth_str())];
        if query.kind == QueryType::Mods {
            match query.loader {
                Loader::Quilt => loader_facets.push("categories:'fabric'".to_owned()),
                Loader::NeoForge if query.version == "1.20.1" => {
                    loader_facets.push("categories:'forge'".to_owned());
                }
                _ => {}
            }
        }
        filters.push(loader_facets);
    }
    if query.open_source {
        filters.push(vec!["open_source:true".to_owned()]);
    }
    if !query.categories.is_empty() {
        let iter = query
            .categories
            .iter()
            .map(|c| format!("categories:'{}'", c.slug));
        if query.categories_use_all {
            // Each element has their own vec![]
            filters.extend(iter.map(|n| vec![n]));
        } else {
            // All in single vec![] inside filters
            filters.push(iter.collect());
        }
    }

    let filters = serde_json::to_string(&filters).json_to()?;
    params.insert("facets", filters);

    let response = ql_core::CLIENT
        .get(SEARCH_URL)
        .query(&params)
        .header("User-Agent", QL_USER_AGENT)
        .send()
        .await?;

    let status = response.status();

    if !status.is_success() {
        let is_json = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.contains("application/json"));
        if !is_json {
            check_for_success(&response)?;
        }

        let text = response.text().await?;
        #[derive(Deserialize)]
        struct Error {
            error: String,
            description: String,
        }

        if let Ok(error) = serde_json::from_str::<Error>(&text) {
            return Err(ModError::ApiError {
                error_id: error.error,
                description: error.description,
            });
        }
        return Err(ModError::ApiError {
            error_id: "HTTP Error".to_owned(),
            description: text,
        });
    }

    let text = response.text().await?;
    let json: Search = serde_json::from_str(&text).json(text)?;
    Ok(json)
}

#[derive(Deserialize, Debug, Clone)]
pub struct Search {
    pub hits: Vec<Entry>,
    pub offset: usize,
    pub total_hits: usize,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Entry {
    pub title: Arc<str>,
    pub project_id: Arc<str>,
    pub icon_url: Option<String>,
    pub description: String,
    pub downloads: usize,
    pub slug: String,
    pub project_type: String,
    // pub author: String,
    // pub categories: Vec<String>,
    // pub display_categories: Vec<String>,
    // pub versions: Vec<String>,
    // pub follows: usize,
    // pub date_created: String,
    // pub date_modified: String,
    // pub latest_version: String,
    // pub license: String,
    // pub client_side: String,
    // pub server_side: String,
    // pub featured_gallery: Option<String>,
    // pub color: Option<usize>,
    // pub thread_id: Option<String>,
    // pub monetization_status: Option<String>,
    #[serde(default)]
    pub gallery: Vec<String>, // URLs
}
