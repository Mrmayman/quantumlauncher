use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc::Sender},
};

use ql_core::{
    GenericProgress, Instance, IntoIoError, Loader, do_jobs, download, is_safe_filename,
    json::{InstanceConfigJson, VersionDetails},
    pt,
};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::store::{
    CurseforgeNotAllowed, DirStructure, ModConfig, ModFile, ModId, ModIndex, QueryType,
    StoreBackendType,
    curseforge::{
        self, CFSearchResult, CurseforgeFile, CurseforgeFileQuery, ModQuery, get_categories,
        get_query_type,
    },
};

use super::PackError;

#[derive(Deserialize)]
pub struct PackIndex {
    minecraft: PackMinecraft,
    name: String,
    files: Vec<PackFile>,
    pub overrides: String,
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
pub struct PackMinecraft {
    version: String,
    modLoaders: Vec<PackLoader>,
    // No one asked for your recommendation bro:
    // pub recommendedRam: usize
}

#[derive(Deserialize)]
pub struct PackLoader {
    id: String,
    // pub primary: bool,
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
pub struct PackFile {
    projectID: i32,
    fileID: usize,
    required: bool,
}

impl PackFile {
    #[allow(clippy::too_many_arguments)]
    async fn download(
        &self,
        not_allowed: &Mutex<HashSet<CurseforgeNotAllowed>>,
        dirs: &DirStructure,
        sender: Option<&Sender<GenericProgress>>,
        (i, len): (&Mutex<usize>, usize),
        mod_cache: &HashMap<i32, curseforge::Mod>,
        file_cache: &HashMap<i32, CurseforgeFile>,
        index: &Mutex<ModIndex>,
    ) -> Result<(), PackError> {
        if !self.required {
            return Ok(());
        }

        let mod_info = if let Some(n) = mod_cache.get(&self.projectID) {
            n.clone()
        } else {
            ModQuery::load(self.projectID).await?.data
        };

        let file_id = self.fileID as i32;
        let file = if let Some(f) = file_cache.get(&file_id) {
            f.clone()
        } else {
            CurseforgeFileQuery::load(&self.projectID, file_id)
                .await?
                .data
        };
        if !is_safe_filename(&file.fileName) {
            return Err(PackError::UnsafePath(file.fileName.clone()));
        }

        let query_type = get_query_type(mod_info.class_id).await?;
        let path = dirs
            .get(query_type)
            .ok_or(PackError::ModpackInModpack)?
            .join(&file.fileName);

        let already_present = if path.is_file() {
            let metadata = tokio::fs::metadata(&path).await.path(&path)?;
            metadata.len() == file.fileLength
        } else {
            false
        };

        let url = if already_present {
            pt!("Already installed {}, skipping download", mod_info.name);
            file.downloadUrl.clone().unwrap_or_default()
        } else {
            let Some(url) = file.downloadUrl.clone() else {
                self.add_to_not_allowed(not_allowed, &mod_info, &file, query_type)
                    .await;
                send_progress(sender, i, len, &mod_info).await;
                return Ok(());
            };
            download(&url).user_agent_ql().path(&path).await?;
            url
        };

        if already_present {
            pt!("Already installed {}, skipping download", mod_info.name);
        } else {
            download(&url).user_agent_ql().path(&path).await?;
        }

        add_to_index(
            index,
            Arc::from(self.projectID.to_string()),
            &mod_info,
            file,
            url,
            query_type,
            dirs,
        )
        .await;

        send_progress(sender, i, len, &mod_info).await;
        Ok(())
    }

    async fn add_to_not_allowed(
        &self,
        not_allowed: &Mutex<HashSet<CurseforgeNotAllowed>>,
        mod_info: &curseforge::Mod,
        file: &CurseforgeFile,
        query_type: QueryType,
    ) {
        not_allowed.lock().await.insert(CurseforgeNotAllowed {
            name: mod_info.name.clone(),
            slug: mod_info.slug.clone(),
            file_id: self.fileID,
            project_type: query_type,
            filename: file.fileName.clone(),
        });
    }
}

async fn add_to_index(
    index: &Mutex<ModIndex>,
    project_id: Arc<str>,
    mod_info: &curseforge::Mod,
    file: CurseforgeFile,
    url: String,
    project_type: QueryType,
    dirs: &DirStructure,
) {
    let mut index = index.lock().await;
    let project_id = ModId::Curseforge(project_id);
    if !index.mods.contains_key(&project_id) {
        index.mods.insert(
            project_id.clone(),
            ModConfig {
                name: mod_info.name.clone(),
                manually_installed: true,
                installed_version: file.displayName,
                version_release_time: file.fileDate,
                enabled: true,
                description: mod_info.summary.clone(),
                icon_url: mod_info.logo.clone().map(|n| n.url),
                project_source: StoreBackendType::Curseforge,
                project_id,
                files: vec![ModFile {
                    url,
                    filename: file.fileName,
                    primary: true,
                }],
                supported_versions: file
                    .gameVersions
                    .into_iter()
                    .filter(|n| n.contains('.'))
                    .collect(),
                dependencies: HashSet::new(),
                dependents: HashSet::new(),
                project_type,
                project_type_extra: if let QueryType::ResourcePacks = project_type {
                    Some(
                        if dirs.is_legacy {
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
}

async fn send_progress(
    sender: Option<&Sender<GenericProgress>>,
    i: &Mutex<usize>,
    len: usize,
    mod_info: &curseforge::Mod,
) {
    let mut i = i.lock().await;
    if let Some(sender) = sender {
        _ = sender.send(GenericProgress {
            done: *i,
            total: len,
            message: Some(format!(
                "Modpack: Installed mod (curseforge) ({done}/{len}):\n{name}",
                done = *i + 1,
                name = mod_info.name,
            )),
            has_finished: false,
        });
    }
    pt!(
        "Installed mod (curseforge) ({done}/{len}): {name}",
        done = *i + 1,
        name = mod_info.name,
    );
    *i += 1;
}

pub async fn install(
    instance: &Instance,
    config: &InstanceConfigJson,
    json: &VersionDetails,
    index: &PackIndex,
    sender: Option<&Sender<GenericProgress>>,
) -> Result<HashSet<CurseforgeNotAllowed>, PackError> {
    if json.get_id() != index.minecraft.version {
        return Err(PackError::GameVersion {
            expect: index.minecraft.version.clone(),
            got: json.get_id().into_owned(),
        });
    }

    pt!("CurseForge Modpack: {}", index.name);

    let loader = match config.mod_type {
        Loader::Forge => "forge",
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::NeoForge => "neoforge",
        _ => {
            return Err(expect_got_curseforge(index, config));
        }
    };

    let has_loader = index.minecraft.modLoaders.iter().any(|n| {
        let id = n.id.to_ascii_lowercase();
        id == loader || id.starts_with(&format!("{loader}-"))
    });
    if !has_loader {
        return Err(expect_got_curseforge(index, config));
    }

    // Pre-warm categories once before spawning parallel download jobs
    _ = get_categories().await?;

    let not_allowed = Mutex::new(HashSet::new());
    let required_files: Vec<&PackFile> = index.files.iter().filter(|f| f.required).collect();
    let len = required_files.len();

    let i = Mutex::new(0);
    let mod_index = Mutex::new(ModIndex::load(instance).await?);
    let dirs = DirStructure::new(instance.clone(), json).await?;

    let project_ids: Vec<Arc<str>> = required_files
        .iter()
        .map(|n| Arc::from(n.projectID.to_string()))
        .collect();
    let file_ids: Vec<i32> = required_files.iter().map(|n| n.fileID as i32).collect();

    let (mods_res, file_cache) = tokio::try_join!(
        CFSearchResult::get_from_ids(&project_ids),
        CurseforgeFile::get_from_ids(&file_ids),
    )?;

    let mod_cache: HashMap<i32, curseforge::Mod> =
        mods_res.data.into_iter().map(|n| (n.id, n)).collect();

    do_jobs::<(), PackError>(required_files.into_iter().map(|file| {
        file.download(
            &not_allowed,
            &dirs,
            sender,
            (&i, len),
            &mod_cache,
            &file_cache,
            &mod_index,
        )
    }))
    .await?;

    mod_index.lock().await.save(instance).await?;

    let not_allowed = not_allowed.lock().await;
    Ok(not_allowed.clone())
}
fn expect_got_curseforge(index: &PackIndex, config: &InstanceConfigJson) -> PackError {
    PackError::Loader {
        expect: index
            .minecraft
            .modLoaders
            .iter()
            .map(|l| l.id.split('-').next().unwrap_or(&l.id))
            .collect::<Vec<&str>>()
            .join(", "),
        got: config.mod_type,
    }
}
