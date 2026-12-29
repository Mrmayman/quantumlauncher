use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, mpsc::Sender},
};

use ql_core::{
    GenericProgress, Instance, InstanceKind, IntoIoError, Loader, do_jobs, download,
    is_safe_relative_path,
    json::{InstanceConfigJson, VersionDetails},
    pt,
};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::store::{
    DirStructure, ModConfig, ModId, ModIndex, QueryType, StoreBackendType,
    modrinth::{info::ProjectInfo, versions::ModVersion},
};

use super::PackError;

#[derive(Deserialize)]
pub struct PackIndex {
    name: String,
    files: Vec<PackFile>,

    /// Info about which Minecraft version
    /// and Loader version is required. May contain:
    ///
    /// - `minecraft` (always present)
    /// - `forge`
    /// - `neoforge`
    /// - `fabric-loader`
    /// - `quilt-loader`
    dependencies: HashMap<String, String>,
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
pub struct PackFile {
    path: String,
    env: Option<PackEnv>,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    fileSize: Option<u64>,
    downloads: Vec<String>,
}

#[derive(Deserialize)]
pub struct PackEnv {
    client: String,
    server: String,
}

pub async fn install(
    instance: &Instance,
    mc_dir: &Path,
    config: &InstanceConfigJson,
    json: &VersionDetails,
    index: &PackIndex,
    sender: Option<&Sender<GenericProgress>>,
) -> Result<(), PackError> {
    if let Some(version) = index.dependencies.get("minecraft")
        && json.get_id() != *version
    {
        return Err(PackError::GameVersion {
            expect: version.clone(),
            got: json.get_id().into_owned(),
        });
    }

    pt!("Modrinth Modpack: {}", index.name);
    let loader_ok = match config.mod_type {
        Loader::Vanilla => !index.dependencies.keys().any(|k| k != "minecraft"),
        Loader::Forge => index.dependencies.contains_key("forge"),
        Loader::Fabric => index.dependencies.contains_key("fabric-loader"),
        Loader::Quilt => index.dependencies.contains_key("quilt-loader"),
        Loader::NeoForge => index.dependencies.contains_key("neoforge"),
        _ => false,
    };
    if !loader_ok {
        return Err(expect_got_modrinth(index, config));
    }

    if let Some(file) = index
        .files
        .iter()
        .find(|file| !is_safe_relative_path(&file.path))
    {
        return Err(PackError::UnsafePath(file.path.clone()));
    }

    let required_files: Vec<&PackFile> = index
        .files
        .iter()
        .filter(|file| {
            let required = file.env.as_ref().is_none_or(|env| {
                let side = match instance.kind {
                    InstanceKind::Client => &env.client,
                    InstanceKind::Server => &env.server,
                };
                side == "required"
            });
            if !required {
                pt!("Skipping {} (optional)", file.path);
            }
            required && !file.downloads.is_empty()
        })
        .collect();

    let i = Mutex::new(0);
    let i = &i;
    let len = required_files.len();

    let jobs: Result<Vec<()>, PackError> = do_jobs(required_files.iter().copied().map(|file| async move {
            let bytes_path = mc_dir.join(&file.path);

            let already_present = if let Some(expected_len) = file.fileSize
                && bytes_path.is_file()
            {
                tokio::fs::metadata(&bytes_path)
                    .await
                    .path(&bytes_path)?
                    .len()
                    == expected_len
            } else {
                false
            };

            if !already_present {
                let mut last_err = None;
                for url in &file.downloads {
                    // Known broken mods, included in Re-Console modpack
                    // https://modrinth.com/modpack/legacy-minecraft
                    // These fix the crash, but I still get a black screen
                    let url = if url == "https://cdn.modrinth.com/data/u58R1TMW/versions/WFiIDhbD/connector-2.0.0-beta.2%2B1.21.1-full.jar" {
                        "https://cdn.modrinth.com/data/u58R1TMW/versions/k3UrqfQk/connector-2.0.0-beta.6%2B1.21.1-full.jar"
                    } else if url == "https://cdn.modrinth.com/data/gHvKJofA/versions/GvTZJhPo/Legacy4J-1.21-1.7.2-neoforge.jar"
                        || url == "https://cdn.modrinth.com/data/gHvKJofA/versions/fYlGcfZd/Legacy4J-1.21-1.7.3-neoforge.jar" {
                        "https://cdn.modrinth.com/data/gHvKJofA/versions/RD8XgI0Y/Legacy4J-1.21-1.7.4-neoforge.jar"
                    } else {
                        url.as_str()
                    };

                    match download(url).user_agent_ql().path(&bytes_path).await {
                        Ok(()) => {
                            last_err = None;
                            break;
                        }
                        Err(e) => last_err = Some(e),
                    }
                }
                if let Some(err) = last_err {
                    return Err(err.into());
                }
            }

            send_progress(sender, i, len, file).await;
            Ok(())
        }))
        .await;
    jobs?;

    // Best-effort bulk indexing into ModIndex (2 API requests total)
    let sha1s: Vec<&str> = required_files
        .iter()
        .filter_map(|f| f.hashes.get("sha1").map(String::as_str))
        .collect();
    if let Ok(versions_by_hash) = ModVersion::get_by_hashes(&sha1s).await
        && !versions_by_hash.is_empty()
    {
        let project_ids: Vec<Arc<str>> = versions_by_hash
            .values()
            .map(|v| v.project_id.clone())
            .collect();
        if let Ok(projects) = ProjectInfo::download_bulk(&project_ids).await {
            let projects_by_id: HashMap<Arc<str>, ProjectInfo> =
                projects.into_iter().map(|p| (p.id.clone(), p)).collect();
            let is_legacy = DirStructure::new(instance.clone(), json).await?.is_legacy;
            let mut mod_index = ModIndex::load(instance).await?;

            for version in versions_by_hash.into_values() {
                let Some(info) = projects_by_id.get(&version.project_id) else {
                    continue;
                };
                let Some(project_type) = QueryType::from_modrinth_str(&info.project_type) else {
                    continue;
                };
                let mod_id = ModId::Modrinth(info.id.clone());
                if mod_index.mods.contains_key(&mod_id) {
                    continue;
                }
                mod_index.mods.insert(
                    mod_id.clone(),
                    ModConfig {
                        name: info.title.clone(),
                        manually_installed: true,
                        installed_version: version.version_number,
                        version_release_time: version.date_published,
                        enabled: true,
                        description: info.description.clone(),
                        icon_url: info.icon_url.clone(),
                        project_source: StoreBackendType::Modrinth,
                        project_id: mod_id,
                        files: version.files,
                        supported_versions: version.game_versions,
                        dependencies: HashSet::new(),
                        dependents: HashSet::new(),
                        project_type,
                        project_type_extra: if project_type == QueryType::ResourcePacks {
                            Some(
                                if is_legacy {
                                    "texturepacks"
                                } else {
                                    "resourcepacks"
                                }
                                .to_owned(),
                            )
                        } else {
                            None
                        },
                        extra: HashMap::new(),
                    },
                );
            }

            mod_index.save(instance).await?;
        }
    }

    Ok(())
}

async fn send_progress(
    sender: Option<&Sender<GenericProgress>>,
    i: &Mutex<usize>,
    len: usize,
    file: &PackFile,
) {
    let mut i = i.lock().await;
    if let Some(sender) = sender {
        _ = sender.send(GenericProgress {
            done: *i,
            total: len,
            message: Some(format!(
                "Modpack: Installed mod (modrinth) ({done}/{len}):\n{}",
                file.path,
                done = *i + 1
            )),
            has_finished: false,
        });
    }
    pt!(
        "Installed mod (modrinth) ({done}/{len}): {}",
        file.path,
        done = *i + 1,
    );
    *i += 1;
}

fn expect_got_modrinth(index_json: &PackIndex, config: &InstanceConfigJson) -> PackError {
    match index_json
        .dependencies
        .keys()
        .filter_map(|k| (k != "minecraft").then_some(k.clone()))
        .map(|loader| {
            loader
                .strip_suffix("-loader")
                .map(str::to_owned)
                .unwrap_or(loader)
        })
        .next()
    {
        Some(expect) => PackError::Loader {
            expect,
            got: config.mod_type,
        },
        None => PackError::NoLoadersSpecified,
    }
}
