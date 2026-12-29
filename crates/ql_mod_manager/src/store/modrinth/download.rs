use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc::Sender},
};

use ql_core::{
    GenericProgress, Instance, InstanceConfigJson, IoError, download, err, file_utils, info,
    is_safe_filename, json::VersionDetails, pt,
};

use crate::store::{
    DirStructure, ModError, ModId, QueryType, StoreBackendType, install_modpack,
    local_json::{ModConfig, ModIndex},
    modrinth::versions::ModVersion,
};

use super::{info::ProjectInfo, select_best_version};

pub struct ModDownloader {
    instance: Instance,
    version: String,
    loader: Option<&'static str>,

    pub index: ModIndex,
    in_flight: HashSet<String>,
    pub info: HashMap<Arc<str>, ProjectInfo>,
    sender: Option<Sender<GenericProgress>>,
    dirs: DirStructure,
}

impl ModDownloader {
    pub async fn new(
        instance: &Instance,
        sender: Option<Sender<GenericProgress>>,
    ) -> Result<ModDownloader, ModError> {
        let version_json = VersionDetails::load(instance).await?;
        let config = InstanceConfigJson::read(instance).await?;
        let index = ModIndex::load(instance).await?;

        let loader = config
            .mod_type
            .not_vanilla()
            .map(ql_core::Loader::to_modrinth_str);
        Ok(ModDownloader {
            version: version_json.get_id().into_owned(),
            index,
            loader,
            in_flight: HashSet::new(),
            info: HashMap::new(),
            instance: instance.clone(),
            sender,

            dirs: DirStructure::new(instance.clone(), &version_json).await?,
        })
    }

    pub async fn basic(instance: &Instance) -> Result<ModDownloader, ModError> {
        let version_json = VersionDetails::load(instance).await?;
        let config = InstanceConfigJson::read(instance).await?;

        let loader = config
            .mod_type
            .not_vanilla()
            .map(ql_core::Loader::to_modrinth_str);

        Ok(ModDownloader {
            version: version_json.get_id().into_owned(),
            index: ModIndex::default(),
            loader,
            in_flight: HashSet::new(),
            info: HashMap::new(),
            instance: instance.clone(),
            sender: None,
            dirs: DirStructure::new(instance.clone(), &version_json).await?,
        })
    }

    pub async fn get_download_link(
        &self,
        id: &str,
        query_type: QueryType,
    ) -> Result<String, ModError> {
        let download_version = self.get_download_version(id, None, query_type).await?;

        if let Some(file) = download_version
            .files
            .iter()
            .find(|file| file.primary)
            .or_else(|| download_version.files.first())
        {
            Ok(file.url.clone())
        } else {
            Err(ModError::NoFilesFound)
        }
    }

    pub async fn download(
        &mut self,
        id: Arc<str>,
        dependent: Option<&str>,
        manually_installed: bool,
    ) -> Result<(), ModError> {
        self.download_with_id(id, dependent.map(mid), manually_installed)
            .await
            .map(|_| ())
    }

    async fn download_with_id(
        &mut self,
        id: Arc<str>,
        dependent: Option<ModId>,
        manually_installed: bool,
    ) -> Result<Option<ModId>, ModError> {
        if let Some(mod_info) = self.index.mods.get_mut(&mid(&id)) {
            if let Some(dependent) = dependent {
                mod_info.dependents.insert(dependent);
            } else {
                mod_info.manually_installed = true;
            }
            pt!("Already installed mod {id}, skipping.");
            return Ok(Some(mod_info.project_id.clone()));
        }

        if !self.in_flight.insert((*id).to_owned()) {
            return Ok(None);
        }

        let res = self
            .download_inner(id.clone(), dependent, manually_installed)
            .await;
        self.in_flight.remove(&*id);
        res
    }

    async fn download_inner(
        &mut self,
        id: Arc<str>,
        dependent: Option<ModId>,
        manually_installed: bool,
    ) -> Result<Option<ModId>, ModError> {
        let project_info = if let Some(n) = self.info.get(&id) {
            info!("Getting project info (name: {})", n.title);
            n.clone()
        } else {
            info!("Getting project info (id: {id})");
            let info = ProjectInfo::download(&id).await?;
            self.info.insert(id.clone(), info.clone());
            info
        };

        let query_type = QueryType::from_modrinth_str(&project_info.project_type).ok_or(
            ModError::UnknownProjectType(project_info.project_type.clone()),
        )?;

        if let Some(existing_id) = self.mark_as_installed(
            &project_info.id,
            dependent.as_ref(),
            &project_info.title,
            query_type,
        ) {
            pt!("Already installed mod {id}, skipping.");
            return Ok(Some(existing_id));
        }

        print_downloading_message(&project_info, dependent.as_ref());
        let download_version = self
            .get_download_version(&project_info.id, Some(&project_info.title), query_type)
            .await?;

        let mut dependency_list = HashSet::new();
        if QueryType::ModPacks != query_type {
            pt!("Getting dependencies");
            self.download_dependencies(&project_info.id, &download_version, &mut dependency_list)
                .await?;
        }

        if query_type == QueryType::ModPacks {
            if let Some(file) = download_version
                .files
                .iter()
                .find(|file| file.primary)
                .or_else(|| download_version.files.first())
            {
                self.download_file(query_type, file).await?;
                Box::pin(self.ensure_essential_mods()).await?;
            }
            return Ok(None);
        }

        let mod_id = ModId::Modrinth(project_info.id.clone());
        if !self.index.mods.contains_key(&mod_id) {
            let target_file = download_version
                .files
                .iter()
                .find(|file| file.primary)
                .or_else(|| {
                    download_version.files.iter().find(|f| {
                        query_type != QueryType::Mods
                            || (f.filename.ends_with(".jar")
                                && !f.filename.ends_with("-sources.jar")
                                && !f.filename.ends_with("-javadoc.jar"))
                    })
                })
                .or_else(|| download_version.files.first());

            if let Some(file) = target_file {
                self.download_file(query_type, file).await?;
            } else {
                return Err(ModError::NoFilesFound);
            }

            self.add_mod_to_index(
                &project_info,
                &download_version,
                dependency_list,
                dependent,
                manually_installed,
                query_type,
            );

            if query_type == QueryType::Mods && &*project_info.id != "P7dR8mSH" {
                Box::pin(self.ensure_essential_mods()).await?;
            }
        }

        Ok(Some(mod_id))
    }

    async fn download_dependencies(
        &mut self,
        id: &str,
        download_version: &ModVersion,
        dependency_list: &mut HashSet<ModId>,
    ) -> Result<(), ModError> {
        let parent_mod_id = mid(id);
        let mut seen = HashSet::new();

        for dependency in &download_version.dependencies {
            let dep_id = if let Some(ref pid) = dependency.project_id {
                pid.clone()
            } else if let Some(ref vid) = dependency.version_id {
                ModVersion::get_version(vid).await?.project_id
            } else {
                continue;
            };

            if dependency.dependency_type == "incompatible" {
                if self.index.mods.contains_key(&mid(&dep_id)) {
                    err!("Mod {id} is marked incompatible with installed mod {dep_id}!");
                }
                continue;
            }
            if dependency.dependency_type != "required" {
                pt!(
                    "Skipping dependency (not required: {}) {dep_id}",
                    dependency.dependency_type,
                );
                continue;
            }

            if seen.insert(dep_id.clone())
                && let Some(installed_dep_id) =
                    Box::pin(self.download_with_id(dep_id, Some(parent_mod_id.clone()), false))
                        .await?
            {
                dependency_list.insert(installed_dep_id);
            }
        }
        Ok(())
    }

    fn mark_as_installed(
        &mut self,
        id: &str,
        dependent: Option<&ModId>,
        name: &str,
        project_type: QueryType,
    ) -> Option<ModId> {
        if let Some(mod_info) = self.index.mods.get_mut(&mid(id)) {
            if let Some(dependent) = dependent {
                mod_info.dependents.insert(dependent.clone());
            } else {
                mod_info.manually_installed = true;
            }
            return Some(mod_info.project_id.clone());
        }

        // Handling the same mod across multiple store backends
        if let Some(mod_info) = self
            .index
            .mods
            .values_mut()
            .find(|n| n.name.eq_ignore_ascii_case(name) && n.project_type == project_type)
        {
            if let Some(dependent) = dependent {
                mod_info.dependents.insert(dependent.clone());
            } else {
                mod_info.manually_installed = true;
            }
            return Some(mod_info.project_id.clone());
        }

        None
    }

    async fn get_download_version(
        &self,
        id: &str,
        title: Option<&str>,
        project_type: QueryType,
    ) -> Result<ModVersion, ModError> {
        pt!("Getting download info");
        let download_info = ModVersion::download(id, Some(&self.version)).await?;

        select_best_version(
            download_info,
            &self.version,
            self.loader,
            Some(project_type),
        )
        .ok_or(ModError::NoCompatibleVersionFound(
            title.map_or_else(|| Arc::from(id), Arc::from),
        ))
    }

    async fn ensure_essential_mods(&mut self) -> Result<(), ModError> {
        const FABRIC_API_ID: &str = "P7dR8mSH";

        if self.loader != Some("fabric") {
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

        self.download(Arc::from(FABRIC_API_ID), None, false).await?;
        Ok(())
    }

    async fn download_file(
        &mut self,
        project_type: QueryType,
        file: &crate::store::ModFile,
    ) -> Result<(), ModError> {
        if !is_safe_filename(&file.filename) {
            return Err(IoError::DirEscapeAttack.into());
        }
        let Some(dir) = self.dirs.get(project_type) else {
            // It's a modpack!
            let QueryType::ModPacks = project_type else {
                return Ok(());
            };

            self.index.save(&self.instance).await?;
            let bytes = file_utils::download_file_to_bytes(&file.url, true).await?;
            let incompatible = install_modpack(
                bytes,
                Some(file.filename.clone()),
                self.instance.clone(),
                self.sender.as_ref(),
            )
            .await
            .map_err(Box::new)?;
            debug_assert!(
                incompatible.is_some(),
                "invalid modpack downloaded from modrinth store!"
            );
            self.index = ModIndex::load(&self.instance).await?;
            return Ok(());
        };

        let file_path = dir.join(&file.filename);
        download(&file.url).user_agent_ql().path(&file_path).await?;
        Ok(())
    }

    fn add_mod_to_index(
        &mut self,
        project_info: &ProjectInfo,
        download_version: &ModVersion,
        dependency_list: HashSet<ModId>,
        dependent: Option<ModId>,
        manually_installed: bool,
        project_type: QueryType,
    ) {
        if project_type == QueryType::ModPacks {
            return;
        }
        let config = ModConfig {
            name: project_info.title.clone(),
            description: project_info.description.clone(),
            icon_url: project_info.icon_url.clone(),
            project_id: ModId::Modrinth(project_info.id.clone()),
            files: download_version.files.clone(),
            supported_versions: download_version.game_versions.clone(),
            dependencies: dependency_list,
            dependents: if let Some(dependent) = dependent {
                let mut set = HashSet::new();
                set.insert(dependent);
                set
            } else {
                HashSet::new()
            },
            manually_installed,
            enabled: true,
            installed_version: download_version.version_number.clone(),
            version_release_time: download_version.date_published,
            project_source: StoreBackendType::Modrinth,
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
        };

        self.index.mods.insert(mid(&project_info.id), config);
    }
}

fn print_downloading_message(project_info: &ProjectInfo, dependent: Option<&ModId>) {
    if let Some(dependent) = dependent {
        pt!(
            "Downloading {}: Dependency of {dependent:?}",
            project_info.title
        );
    } else {
        pt!("Downloading {}", project_info.title);
    }
}

fn mid(id: &str) -> ModId {
    ModId::Modrinth(Arc::from(id))
}
