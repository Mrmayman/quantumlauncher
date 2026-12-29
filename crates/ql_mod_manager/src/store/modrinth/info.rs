use ql_core::{IntoJsonError, request::download};
use serde::Deserialize;
use std::sync::Arc;

use crate::{rate_limiter::RATE_LIMITER, store::types::UrlKind};

use super::ModError;

#[derive(Deserialize, Debug, Clone)]
pub struct ProjectInfo {
    pub title: Arc<str>,
    pub description: String,
    pub icon_url: Option<String>,
    pub id: Arc<str>,
    pub body: String,
    pub project_type: String,
    pub slug: String,
    // pub categories: Vec<String>,
    // pub client_side: String,
    // pub server_side: String,
    // pub status: String,
    // pub requested_status: Option<String>,
    // pub additional_categories: Vec<String>,
    issues_url: Option<String>,
    source_url: Option<String>,
    wiki_url: Option<String>,
    discord_url: Option<String>,
    donation_urls: Vec<DonationLink>,
    pub downloads: usize,
    // pub color: Option<usize>,
    // pub thread_id: Option<String>,
    // pub monetization_status: Option<String>,
    // pub team: String,
    // pub published: String,
    // pub updated: String,
    // pub approved: Option<String>,
    // pub followers: usize,
    // pub license: License,
    // pub versions: Vec<String>,
    // pub game_versions: Vec<String>,
    pub gallery: Vec<MGallery>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct MGallery {
    url: String,
    // pub featured: bool,
    title: Option<String>,
    description: Option<String>,
    // pub created: String,
    pub ordering: i64,
}

impl From<MGallery> for crate::store::types::GalleryItem {
    fn from(value: MGallery) -> Self {
        Self {
            url: value.url,
            title: value.title,
            description: value.description,
        }
    }
}

impl ProjectInfo {
    pub async fn download(id: &str) -> Result<Self, ModError> {
        RATE_LIMITER.lock().await;
        let url = format!("https://api.modrinth.com/v2/project/{id}");
        Ok(download(&url).user_agent_ql().json::<Self>().await?)
    }

    pub async fn download_bulk(ids: &[Arc<str>]) -> Result<Vec<Self>, ModError> {
        let unique: Vec<&str> = {
            let mut seen = std::collections::HashSet::with_capacity(ids.len());
            ids.iter()
                .map(AsRef::as_ref)
                .filter(|id| seen.insert(*id))
                .collect()
        };
        if unique.is_empty() {
            return Ok(Vec::new());
        }

        let mut out = Vec::with_capacity(unique.len());
        for chunk in unique.chunks(100) {
            RATE_LIMITER.lock().await;
            let ids_json = serde_json::to_string(chunk).json_to()?;
            let response = ql_core::CLIENT
                .get("https://api.modrinth.com/v2/projects")
                .header("User-Agent", ql_core::request::QL_USER_AGENT)
                .query(&[("ids", ids_json)])
                .send()
                .await?;
            ql_core::request::check_for_success(&response)?;
            let text = response.text().await?;
            let batch: Vec<Self> = serde_json::from_str(&text).json(text)?;
            out.extend(batch);
        }

        Ok(out)
    }

    pub fn build_urls(&self) -> Vec<(UrlKind, String)> {
        let mut urls = Vec::new();
        if let Some(issues) = &self.issues_url
            && !issues.is_empty()
        {
            urls.push((UrlKind::Issues, issues.clone()));
        }
        if let Some(source) = &self.source_url
            && !source.is_empty()
        {
            urls.push((UrlKind::Source, source.clone()));
        }
        if let Some(wiki) = &self.wiki_url
            && !wiki.is_empty()
        {
            urls.push((UrlKind::Wiki, wiki.clone()));
        }
        if let Some(discord) = &self.discord_url
            && !discord.is_empty()
        {
            urls.push((UrlKind::Discord, discord.clone()));
        }
        for donation in &self.donation_urls {
            if !donation.url.is_empty() {
                urls.push((
                    UrlKind::Donation(donation.platform.clone()),
                    donation.url.clone(),
                ));
            }
        }
        urls
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct DonationLink {
    // pub id: String,
    platform: String,
    url: String,
}

/*#[derive(Deserialize, Debug, Clone)]
pub struct License {
    id: String,
    name: String,
    url: Option<String>,
}*/
