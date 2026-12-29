use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc::Sender},
};

use owo_colors::OwoColorize;
use ql_core::{
    GenericProgress, Instance, InstanceConfigJson, IoError, download, err, file_utils, info,
    is_safe_filename, json::VersionDetails, pt,
};

use crate::store::{
    CurseforgeNotAllowed, DirStructure, ModConfig, ModError, ModFile, ModId, ModIndex, QueryType,
    StoreBackendType,
    curseforge::{ModQuery, get_query_type},
    install_modpack,
};

use super::Mod;

pub struct ModDownloader<'a> {
    version: String,
    loader: Option<&'static str>,
    pub index: ModIndex,

    dirs: DirStructure,

    pub query_cache: HashMap<String, Mod>,
    pub not_allowed: HashSet<CurseforgeNotAllowed>,
    in_flight: HashSet<String>,
    not_allowed_ids: HashSet<String>,
    pub sender: Option<&'a Sender<GenericProgress>>,
}

impl<'a> ModDownloader<'a> {
    pub async fn new(
        instance: Instance,
        sender: Option<&'a Sender<GenericProgress>>,
    ) -> Result<Self, ModError> {
        let version_json = VersionDetails::load(&instance).await?;
        let config = InstanceConfigJson::read(&instance).await?;

        Ok(Self {
            version: version_json.get_id().into_owned(),
            loader: config.mod_type.not_vanilla().map(|n| n.to_curseforge_num()),
            index: ModIndex::load(&instance).await?,
            dirs: DirStructure::new(instance, &version_json).await?,
            in_flight: HashSet::new(),
            not_allowed_ids: HashSet::new(),
            query_cache: HashMap::new(),
            not_allowed: HashSet::new(),
            sender,
        })
    }

    pub async fn basic(instance: Instance) -> Result<Self, ModError> {
        let version_json = VersionDetails::load(&instance).await?;
        let config = InstanceConfigJson::read(&instance).await?;

        Ok(Self {
            version: version_json.get_id().into_owned(),
            loader: config.mod_type.not_vanilla().map(|n| n.to_curseforge_num()),
            index: ModIndex::default(),
            dirs: DirStructure::new(instance.clone(), &version_json).await?,
            in_flight: HashSet::new(),
            not_allowed_ids: HashSet::new(),
            query_cache: HashMap::new(),
            sender: None,
            not_allowed: HashSet::new(),
        })
    }

    pub async fn get_download_link(
        &mut self,
        id: &str,
        query_type: QueryType,
    ) -> Result<String, ModError> {
        let response = self.get_query(id).await?;

        let file_query = response
            .get_file(
                response.name.clone(),
                id,
                self.version.clone(),
                self.loader,
                query_type,
            )
            .await?;

        file_query.0.data.downloadUrl.ok_or(ModError::NoFilesFound)
    }

    pub async fn download(&mut self, id: &str, dependent: Option<&str>) -> Result<(), ModError> {
        self.download_with_id(id, dependent.map(mid))
            .await
            .map(|_| ())
    }

    async fn download_with_id(
        &mut self,
        id: &str,
        dependent: Option<ModId>,
    ) -> Result<Option<ModId>, ModError> {
        // 1. Already installed: update dependents / manually_installed and return actual ModId.
        if let Some(config) = self.index.mods.get_mut(&mid(id)) {
            if let Some(dependent) = dependent {
                config.dependents.insert(dependent);
            } else {
                config.manually_installed = true;
            }
            return Ok(Some(config.project_id.clone()));
        }

        // 2. Already known to disallow third-party downloads in this run.
        if self.not_allowed_ids.contains(id) {
            return Ok(None);
        }

        // 3. Cycle guard for in-flight recursive dependency resolution.
        if !self.in_flight.insert(id.to_owned()) {
            return Ok(None);
        }

        let res = self.download_inner(id, dependent).await;
        self.in_flight.remove(id);
        res
    }

    async fn download_inner(
        &mut self,
        id: &str,
        dependent: Option<ModId>,
    ) -> Result<Option<ModId>, ModError> {
        if let Some(dependent) = &dependent {
            info!("Installing mod (id: {id}, dependency of {dependent:?})");
        } else {
            info!("Installing mod (id: {id})");
        }
        let response = self.get_query(id).await?;
        pt!("Name: {}", response.name);

        let query_type = get_query_type(response.class_id).await?;

        if let Some(config) =
            self.index.mods.values_mut().find(|n| {
                n.name.eq_ignore_ascii_case(&response.name) && n.project_type == query_type
            })
        {
            pt!("Already installed from modrinth? Skipping...");
            if let Some(dependent) = dependent {
                config.dependents.insert(dependent);
            } else {
                config.manually_installed = true;
            }
            return Ok(Some(config.project_id.clone()));
        }

        let (file_query, file_id) = response
            .get_file(
                response.name.clone(),
                id,
                self.version.clone(),
                self.loader,
                query_type,
            )
            .await?;

        let filename = file_query.data.fileName.clone();
        if !is_safe_filename(&filename) {
            return Err(IoError::DirEscapeAttack.into());
        }
        pt!("File: {}", filename.bright_black());

        let Some(url) = file_query.data.downloadUrl.clone() else {
            self.not_allowed_ids.insert(id.to_owned());
            self.not_allowed.insert(CurseforgeNotAllowed {
                name: response.name.clone(),
                slug: response.slug.clone(),
                filename,
                project_type: query_type,
                file_id: file_id as usize,
            });
            return Ok(None);
        };

        let Some(dir) = self.dirs.get(query_type) else {
            // It's a modpack
            let bytes = file_utils::download_file_to_bytes(&url, true).await?;
            self.index.save(&self.dirs.instance).await?;
            if let Some(not_allowed_new) = install_modpack(
                bytes,
                Some(filename),
                self.dirs.instance.clone(),
                self.sender,
            )
            .await
            .map_err(Box::new)?
            {
                self.not_allowed.extend(not_allowed_new);
            } else {
                err!("Invalid modpack downloaded from curseforge! Corrupted?");
            }
            self.index = ModIndex::load(&self.dirs.instance).await?;
            Box::pin(self.ensure_essential_mods()).await?;
            return Ok(None);
        };

        let file_dir = dir.join(&filename);
        download(&url).user_agent_ql().path(&file_dir).await?;

        let id_str = response.id.to_string();
        let id_mod = ModId::Curseforge(Arc::from(id_str));

        let mut dependency_list = HashSet::new();
        for dependency in &file_query.data.dependencies {
            let dep_id = dependency.modId.to_string();
            if dependency.is_incompatible() {
                if self.index.mods.contains_key(&mid(&dep_id)) {
                    err!(
                        "{} is marked incompatible with installed mod ID {dep_id}!",
                        response.name
                    );
                }
                continue;
            }
            if !dependency.is_required() {
                continue;
            }
            if let Some(installed_dep_id) =
                Box::pin(self.download_with_id(&dep_id, Some(id_mod.clone()))).await?
            {
                dependency_list.insert(installed_dep_id);
            }
        }

        self.add_to_index(
            dependent,
            &response,
            query_type,
            file_query,
            url,
            &id_mod,
            dependency_list,
        );

        if query_type == QueryType::Mods && id != "306612" {
            Box::pin(self.ensure_essential_mods()).await?;
        }

        pt!("Finished installing {query_type}: {}", response.name);

        Ok(Some(id_mod))
    }

    pub async fn ensure_essential_mods(&mut self) -> Result<(), ModError> {
        const FABRIC: &str = "4";
        const FABRIC_API_ID: &str = "306612";

        if self.loader != Some(FABRIC) {
            return Ok(());
        }

        let in_index = self.index.mods.contains_key(&mid(FABRIC_API_ID))
            || self
                .index
                .mods
                .values()
                .any(|n| n.name.eq_ignore_ascii_case("Fabric API"));
        if in_index {
            return Ok(());
        }

        // Also check mods/ directly in case a modpack shipped Fabric API via overrides/mods/
        if let Some(mods_dir) = self.dirs.get(QueryType::Mods)
            && let Ok(mut entries) = tokio::fs::read_dir(mods_dir).await
        {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("fabric-api") && name.ends_with(".jar") {
                    return Ok(());
                }
            }
        }

        self.download(FABRIC_API_ID, None).await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_to_index(
        &mut self,
        dependent: Option<ModId>,
        response: &Mod,
        project_type: QueryType,
        file_query: super::CurseforgeFileQuery,
        url: String,
        id_mod: &ModId,
        dependencies: HashSet<ModId>,
    ) {
        self.index.mods.insert(
            id_mod.clone(),
            ModConfig {
                name: response.name.clone(),
                manually_installed: dependent.is_none(),
                installed_version: file_query.data.displayName.clone(),
                version_release_time: file_query.data.fileDate,
                enabled: true,
                description: response.summary.clone(),
                icon_url: response.logo.clone().map(|n| n.url),
                project_source: StoreBackendType::Curseforge,
                project_id: id_mod.clone(),
                files: vec![ModFile {
                    url,
                    filename: file_query.data.fileName,
                    primary: true,
                }],
                supported_versions: file_query
                    .data
                    .gameVersions
                    .iter()
                    .filter(|n| n.contains('.'))
                    .cloned()
                    .collect(),
                dependencies,
                dependents: if let Some(dependent) = dependent {
                    let mut set = HashSet::new();
                    set.insert(dependent);
                    set
                } else {
                    HashSet::new()
                },
                project_type,
                project_type_extra: if let QueryType::ResourcePacks = project_type {
                    Some(
                        if self.dirs.is_legacy {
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

    async fn get_query(&mut self, id: &str) -> Result<Mod, ModError> {
        Ok(if let Some(r) = self.query_cache.get(id) {
            r.clone()
        } else {
            let query = ModQuery::load(id).await?;
            self.query_cache.insert(id.to_owned(), query.data.clone());
            query.data
        })
    }
}

fn mid(id: &str) -> ModId {
    ModId::Curseforge(Arc::from(id))
}
