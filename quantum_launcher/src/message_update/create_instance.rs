use iced::{Task, widget::pane_grid};
use ql_core::{
    DownloadProgress, Instance, InstanceKind, IntoStringError, ListEntry, ListEntryKind, Loader,
    err,
};
use ql_mod_manager::loaders::{self, fabric::BackendType};

use crate::{
    message_handler::{ForgeKind, SIDEBAR_LIMIT_LEFT, SIDEBAR_LIMIT_RIGHT},
    state::{
        AutoSaveKind, CreateInstanceFabricVersions, CreateInstanceFabricVersionsKey,
        CreateInstanceLoader, CreateInstanceMessage, CreateInstanceTab, InfoMessage,
        InstallFabricMessage, InstallOptifineMessage, InstallPaperMessage, Launcher,
        MenuCreateInstance, MenuCreateInstanceChoosing, MenuInstallFabric, Message, ProgressBar,
        State, get_entries,
    },
};

macro_rules! iflet {
    ($self:ident, $( $field:ident ),* ; $block:block) => {
        if let State::Create(MenuCreateInstance::Choosing(menu)) = &mut $self.state
            && let MenuCreateInstanceChoosing { $( $field, )* .. } = &mut **menu
        {
            $block
        }
    };
}

impl Launcher {
    pub fn update_create_instance(&mut self, message: CreateInstanceMessage) -> Task<Message> {
        match message {
            CreateInstanceMessage::End(Err(err))
            | CreateInstanceMessage::ImportResult(Err(err)) => {
                self.set_error(err);
            }
            CreateInstanceMessage::ScreenOpen(kind) => {
                return self.go_to_create_screen(kind);
            }
            CreateInstanceMessage::VersionsLoaded(res) => {
                self.create_instance_finish_loading_versions_list(res);
                return self.maybe_load_fabric_versions();
            }
            CreateInstanceMessage::VersionSelected(ver) => {
                iflet!(self, selected_version, loader; {
                    *selected_version = ver;
                    loader.fabric_version = None;
                });
                return self.maybe_load_fabric_versions();
            }

            CreateInstanceMessage::SearchInput(t) => iflet!(self, search_box; {
                *search_box = t;
            }),
            CreateInstanceMessage::SearchSubmit => {
                iflet!(self, search_box, selected_version, loader, kind, selected_categories, list; {
                    let iter = || list.iter().flatten().flatten()
                        .filter(|n| n.supports_server || !matches!(kind, InstanceKind::Server))
                        .filter(|n| selected_categories.contains(&n.kind))
                        .filter(|n|
                            search_box.trim().is_empty()
                            || n.name.trim().to_lowercase().contains(&search_box.trim().to_lowercase())
                        );

                    // Search priority order
                    // - Exact name match
                    // - Name contains search term
                    // - Special lwjgl3 "ports" of normal versions (de-prioritized)
                    if let Some(sel) = list.iter().flatten().flatten().find(|n| n.name == search_box.trim())
                        .or(iter().find(|n| !n.name.ends_with("-lwjgl3"))
                        .or(iter().next())) {
                        *selected_version = sel.clone();
                        loader.fabric_version = None;
                    }
                });
                return self.maybe_load_fabric_versions();
            }
            CreateInstanceMessage::SidebarResize(ratio) => {
                let window_width = self.window_state.size.0;
                let ratio = ratio * window_width;
                iflet!(self, sidebar_split, sidebar_grid_state; {
                    if let Some(split) = *sidebar_split {
                        sidebar_grid_state.resize(
                            split,
                            ratio.clamp(SIDEBAR_LIMIT_LEFT, window_width - SIDEBAR_LIMIT_RIGHT) / window_width
                        );
                    }
                });
            }

            CreateInstanceMessage::CategoryToggle(kind) => iflet!(self, selected_categories; {
                if selected_categories.contains(&kind) {
                    // Don't allow removing the last category
                    if selected_categories.len() > 1 {
                        selected_categories.remove(&kind);
                    }
                } else {
                    selected_categories.insert(kind);
                }

                self.config
                    .c_persistent().create_instance_filters = Some(selected_categories.clone());
                self.autosave.remove(&AutoSaveKind::LauncherConfig);
            }),

            CreateInstanceMessage::NameInput(name) => iflet!(self, instance_name; {
                *instance_name = name;
            }),
            CreateInstanceMessage::ChangeKind(t) => {
                iflet!(self, kind, loader; {
                    if *kind != t {
                        *kind = t;
                        loader.fabric_version = None;
                    }
                    if matches!(
                        (*kind, loader.loader),
                        (InstanceKind::Client, Loader::Paper)
                            | (InstanceKind::Server, Loader::OptiFine)
                    ) {
                        loader.loader = Loader::Vanilla;
                    }
                });
                return self.maybe_load_fabric_versions();
            }
            CreateInstanceMessage::ChangeLoader(t) => {
                iflet!(self, loader; {
                    if loader.loader != t {
                        loader.loader = t;
                        loader.fabric_version = None;
                    }
                });
                return self.maybe_load_fabric_versions();
            }
            CreateInstanceMessage::TabChanged(new_tab) => {
                iflet!(self, tab; {
                    *tab = new_tab;
                });
                return self.maybe_load_fabric_versions();
            }
            CreateInstanceMessage::FabricVersionSelected(version) => iflet!(self, loader; {
                loader.fabric_version = Some(version);
            }),
            CreateInstanceMessage::FabricBackendChanged(backend) => {
                iflet!(self, loader, fabric_versions; {
                    loader.fabric_backend = backend;
                    loader.fabric_version = None;
                    if let CreateInstanceFabricVersions::Loaded { list, .. } = fabric_versions
                        && let Some(n) = list
                            .clone()
                            .get_specific(backend)
                            .and_then(|n| n.first().cloned())
                    {
                        loader.fabric_version = Some(n.loader.version);
                    }
                });
            }
            CreateInstanceMessage::FabricVersionsLoaded { key, result } => {
                iflet!(self, fabric_versions, loader; {
                    let CreateInstanceFabricVersions::Loading { key: current_key } =
                        fabric_versions
                    else {
                        return Task::none();
                    };
                    if *current_key != key {
                        return Task::none();
                    }
                    match result {
                        Ok(list) => {
                            let (regular_list, backend) = list.clone().just_get_one();
                            loader.fabric_backend = backend;
                            if let Some(first) = regular_list.first() {
                                loader.fabric_version = Some(first.loader.version.clone());
                            }
                            *fabric_versions =
                                CreateInstanceFabricVersions::Loaded { key, list };
                        }
                        Err(err) => {
                            *fabric_versions =
                                CreateInstanceFabricVersions::Error { key, err };
                        }
                    }
                });
            }

            CreateInstanceMessage::Start => return self.create_instance(),
            CreateInstanceMessage::End(Ok(instance)) => {
                let is_server = instance.is_server();
                let kind = instance.kind;
                let loader =
                    if let State::Create(MenuCreateInstance::DownloadingInstance(_, _, loader)) =
                        &self.state
                    {
                        loader.clone()
                    } else {
                        CreateInstanceLoader::default()
                    };
                self.selected_instance = Some(instance);
                let refresh = Task::perform(get_entries(kind), Message::CoreListLoaded);
                if loader.loader.is_vanilla() {
                    return Task::batch([
                        self.go_to_main_menu(Some(InfoMessage::success(format!(
                            "Created {}",
                            if is_server { "Server" } else { "Instance" }
                        )))),
                        refresh,
                    ]);
                }
                let mods_task = self.go_to_edit_mods_menu(None);
                // go_to_edit_mods_menu resets this flag, so set it afterwards
                self.loader_install_from_create = true;
                let CreateInstanceLoader {
                    loader: loader_kind,
                    fabric_version,
                    fabric_backend,
                } = loader;
                let loader_task = match loader_kind {
                    Loader::Fabric | Loader::Quilt => {
                        let is_quilt = matches!(loader_kind, Loader::Quilt);
                        let backend = if fabric_version.is_none() {
                            if is_quilt {
                                BackendType::Quilt
                            } else {
                                BackendType::Fabric
                            }
                        } else {
                            fabric_backend
                        };
                        let (sender, receiver) = std::sync::mpsc::channel();
                        let progress = ProgressBar::with_recv(receiver);
                        let instance = self.selected_instance.clone().unwrap();
                        self.state = State::InstallFabric(MenuInstallFabric::Installing {
                            backend,
                            progress,
                        });
                        Task::perform(
                            async move {
                                loaders::fabric::install(
                                    fabric_version,
                                    instance,
                                    Some(&sender),
                                    backend,
                                )
                                .await
                            },
                            |n| InstallFabricMessage::End(n.strerr()).into(),
                        )
                    }
                    Loader::Forge => Task::done(Message::InstallForge(ForgeKind::Normal)),
                    Loader::NeoForge => Task::done(Message::InstallForge(ForgeKind::NeoForge)),
                    Loader::OptiFine => Task::done(InstallOptifineMessage::ScreenOpen.into()),
                    Loader::Paper => Task::done(InstallPaperMessage::ScreenOpen.into()),
                    Loader::Vanilla | Loader::Liteloader | Loader::Modloader | Loader::Rift => {
                        unreachable!()
                    }
                };
                return Task::batch([mods_task, loader_task, refresh]);
            }
            CreateInstanceMessage::ChangeAssetToggle(t) => iflet!(self, download_assets; {
                *download_assets = t;
            }),
            CreateInstanceMessage::Import => {
                if let Some(file) = rfd::FileDialog::new()
                    .set_title("Select an instance...")
                    .pick_file()
                {
                    let (send, recv) = std::sync::mpsc::channel();
                    let progress = ProgressBar::with_recv(recv);

                    self.state = State::Create(MenuCreateInstance::ImportingInstance(progress));

                    return Task::perform(
                        ql_packager::import_instance(file.clone(), true, Some(send)),
                        |n| CreateInstanceMessage::ImportResult(n.strerr()).into(),
                    );
                }
            }
            CreateInstanceMessage::ImportResult(Ok(instance)) => {
                let is_valid_modpack = instance.is_some();
                self.selected_instance = instance;
                if is_valid_modpack {
                    return self.go_to_main_menu(None);
                }
                self.set_error(
                    r#"the file you imported isn't a valid QuantumLauncher/MultiMC instance.

If you meant to import a Modrinth/Curseforge/Preset pack,
create a instance with the matching version,
then go to "Mods->Add File""#,
                );
            }
        }
        Task::none()
    }

    fn maybe_load_fabric_versions(&mut self) -> Task<Message> {
        iflet!(self, tab, loader, selected_version, fabric_versions, kind; {
            if *tab != CreateInstanceTab::Advanced
                || !matches!(loader.loader, Loader::Fabric | Loader::Quilt)
                || selected_version.name.is_empty()
            {
                return Task::none();
            }
            let is_quilt = matches!(loader.loader, Loader::Quilt);
            let kind = *kind;
            let key = CreateInstanceFabricVersionsKey {
                version: selected_version.name.clone(),
                is_quilt,
                kind,
            };
            let needs_load = match fabric_versions {
                CreateInstanceFabricVersions::NotLoaded => true,
                CreateInstanceFabricVersions::Loading { key: k }
                | CreateInstanceFabricVersions::Loaded { key: k, .. }
                | CreateInstanceFabricVersions::Error { key: k, .. } => *k != key,
            };
            if !needs_load {
                return Task::none();
            }
            loader.fabric_version = None;
            *fabric_versions = CreateInstanceFabricVersions::Loading { key: key.clone() };
            let version = key.version.clone();
            return Task::perform(
                async move {
                    loaders::fabric::get_list_of_versions_for_mc(&version, is_quilt, kind).await
                },
                move |n| {
                    CreateInstanceMessage::FabricVersionsLoaded {
                        key: key.clone(),
                        result: n.strerr(),
                    }
                    .into()
                },
            );
        });
        Task::none()
    }

    fn create_instance_finish_loading_versions_list(
        &mut self,
        res: Result<(Vec<ListEntry>, String), String>,
    ) {
        let res = match res {
            Ok(n) => Ok(n),
            Err(err) if err.starts_with("Network Request Error") => {
                err!(no_log, "Failed to load versions: {}", err);
                Err("No internet!".to_owned())
            }
            Err(err) => {
                self.set_error(format!("Failed to load versions:\n{err}"));
                return;
            }
        };

        iflet!(self, selected_version, list; {
            let mut offset = 0.0;

            if let Ok((v, latest)) = &res {
                let len = v.len();
                *selected_version = v
                    .iter()
                    .enumerate()
                    .filter(|n| n.1.kind != ListEntryKind::Snapshot)
                    .find(|n| n.1.name == *latest)
                    .map_or_else(|| ListEntry::new(latest.clone()), |n| {
                        offset = n.0 as f32 / len as f32;
                        n.1.clone()
                    });
            }
            *list = res.map(|n| Some(n.0));
        });
    }

    fn go_to_create_screen(&mut self, kind: InstanceKind) -> Task<Message> {
        let (task, handle) = Task::perform(ql_instances::list_versions(), |n| {
            CreateInstanceMessage::VersionsLoaded(n.strerr()).into()
        })
        .abortable();

        let (mut sidebar_grid_state, pane) = pane_grid::State::new(true);
        let sidebar_split = if let Some((_, split)) =
            sidebar_grid_state.split(pane_grid::Axis::Vertical, pane, false)
        {
            sidebar_grid_state.resize(split, 0.33);
            Some(split)
        } else {
            None
        };

        self.state = State::Create(MenuCreateInstance::Choosing(Box::new(
            MenuCreateInstanceChoosing {
                _loading_list_handle: handle.abort_on_drop(),
                list: Ok(None),
                selected_version: ListEntry {
                    name: String::new(),
                    supports_server: true,
                    kind: ListEntryKind::Release,
                },
                instance_name: String::new(),
                download_assets: true,
                loader: CreateInstanceLoader::default(),
                fabric_versions: CreateInstanceFabricVersions::NotLoaded,
                tab: CreateInstanceTab::Details,
                search_box: String::new(),
                selected_categories: self.config.c_persistent().get_create_instance_filters(),
                kind,
                sidebar_grid_state,
                sidebar_split,
            },
        )));

        task
    }

    fn create_instance(&mut self) -> Task<Message> {
        iflet!(self, instance_name, download_assets, selected_version, loader, kind; {
            let already_exists = {
                let existing_instances = self.instances.list_get(*kind);
                existing_instances.is_some_and(|n| {
                    n.contains(instance_name)
                        || (instance_name.is_empty() && n.contains(&selected_version.name))
                })
            };

            if already_exists {
                return Task::none();
            }

            let (sender, receiver) = std::sync::mpsc::channel::<DownloadProgress>();
            let progress = ProgressBar {
                num: 0.0,
                message: Some("Started download".to_owned()),
                receiver,
                progress: DownloadProgress::DownloadingJsonManifest,
            };

            let version = selected_version.clone();
            let instance_name = if instance_name.trim().is_empty() {
                match kind {
                    InstanceKind::Server => format!("{} server", version.name),
                    InstanceKind::Client => version.name.clone(),
                }
            } else {
                instance_name.clone()
            };
            let download_assets = *download_assets;
            let kind = *kind;
            let loader = loader.clone();

            self.state = State::Create(MenuCreateInstance::DownloadingInstance(
                progress, kind, loader,
            ));

            return match kind {
                InstanceKind::Server => Task::perform(
                    async move {
                        let sender = sender;
                        ql_servers::create_server(instance_name.clone(), version, Some(&sender))
                            .await
                            .strerr()
                            .map(|n| Instance::server(&n))
                    },
                    |n| CreateInstanceMessage::End(n).into(),
                ),
                InstanceKind::Client => Task::perform(
                    ql_instances::create_instance(
                        instance_name.clone(),
                        version,
                        Some(sender),
                        download_assets,
                    ),
                    |n| CreateInstanceMessage::End(
                        n.strerr().map(|n| Instance::client(&n)),
                    ).into(),
                )
            }
        });
        Task::none()
    }
}
