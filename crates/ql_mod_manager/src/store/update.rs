use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use chrono::Local;
use ql_core::InstanceConfigJson;
use ql_core::{GenericProgress, Instance, do_jobs, err, info, json::VersionDetails};

use crate::store::{get_latest_version_date, toggle_mods};

use super::{ModError, ModId, ModIndex, delete_mods, download_mods_bulk};

#[derive(Debug, Clone)]
pub struct ChangelogFile {
    pub path: PathBuf,
    pub filename: String,
}

#[derive(Debug, Clone)]
pub struct UpdateRecord {
    pub id: ModId,
    pub name: Arc<str>,
    pub version: String,
    pub old_version: String,
    pub manually_installed: bool,
    pub enabled: bool,
}

pub async fn apply_updates(
    instance: Instance,
    updates: Vec<UpdateRecord>,
    progress: Option<Sender<GenericProgress>>,
    make_changelog: bool,
) -> Result<Option<ChangelogFile>, ModError> {
    let update_ids: Vec<ModId> = updates.iter().map(|u| u.id.clone()).collect();

    // Only delete the manually-installed mods.
    // The dependencies will be handled automatically.
    let (ids_manual, ids_auto): (Vec<_>, Vec<_>) =
        updates.iter().cloned().partition(|n| n.manually_installed);
    let ids_manual: Vec<_> = ids_manual.into_iter().map(|n| n.id).collect();
    let ids_auto: Vec<_> = ids_auto.into_iter().map(|n| n.id).collect();

    let changelog_entries = if make_changelog {
        build_changelog_entries(&updates)
    } else {
        Vec::new()
    };

    delete_mods(ids_manual, instance.clone(), true).await?;
    delete_mods(ids_auto, instance.clone(), false).await?;

    download_mods_bulk(update_ids, instance.clone(), progress).await?;

    let mut changelog_file = None;
    if make_changelog && !changelog_entries.is_empty() {
        changelog_file = write_changelog(changelog_entries, instance.clone()).await;
    }

    let disabled_mods = updates
        .iter()
        .filter(|n| !n.enabled)
        .map(|n| n.id.clone())
        .collect();
    // Ensure disabled mods stay disabled
    toggle_mods(disabled_mods, instance).await?;

    Ok(changelog_file)
}

async fn write_changelog(entries: Vec<String>, instance: Instance) -> Option<ChangelogFile> {
    let titles = entries.join("\n");
    let now = Local::now();
    let filename = format!("changelog-{}.txt", now.format("%Y-%m-%d-%H-%M"));
    let path = instance
        .get_instance_path()
        .join("changelogs")
        .join(&filename);

    let parent = path.parent()?;
    if let Err(err) = tokio::fs::create_dir_all(parent).await {
        err!("Failed to create changelog directory: {err}");
        return None;
    }
    if let Err(err) = tokio::fs::write(&path, &titles).await {
        err!("Failed to write changelog: {err}");
        return None;
    }

    Some(ChangelogFile { path, filename })
}

fn build_changelog_entries(updates: &[UpdateRecord]) -> Vec<String> {
    updates
        .iter()
        .map(|u| {
            let name = trim(&u.name);
            let old_version = trim(&u.old_version);
            let new_version = trim(&u.version);

            format!("- {name}: {old_version} -> {new_version}")
        })
        .collect()
}

fn trim(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "unknown"
    } else {
        trimmed
    }
}

pub async fn check_for_updates(instance: Instance) -> Result<Vec<UpdateRecord>, ModError> {
    let index = ModIndex::load(&instance).await?;
    let version_json = VersionDetails::load(&instance).await?;
    let config = InstanceConfigJson::read(&instance).await?;

    let loader = config.mod_type;

    info!(
        "Checking for mod updates (instance: {}, loader: {loader})",
        instance.get_name()
    );

    let version = &version_json.get_id();

    let updated_mods: Result<Vec<Option<UpdateRecord>>, ModError> =
        do_jobs(index.mods.into_iter().map(|(id, info)| async move {
            if info.pinned_version.is_some() {
                return Ok(None);
            }
            let (new_version_time, version) = get_latest_version_date(loader, &id, version).await?;

            let existing_version_time = info.version_release_time;

            Ok(
                (new_version_time > existing_version_time).then_some(UpdateRecord {
                    id,
                    name: info.name.clone(),
                    version,
                    old_version: info.installed_version.clone(),
                    manually_installed: info.manually_installed,
                    enabled: info.enabled,
                }),
            )
        }))
        .await;
    let updated_mods: Vec<UpdateRecord> = updated_mods?.into_iter().flatten().collect();

    if updated_mods.is_empty() {
        info!("No mod updates found");
    } else {
        info!("Found mod updates");
    }

    Ok(updated_mods)
}
