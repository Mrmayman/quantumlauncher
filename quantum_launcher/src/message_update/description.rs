use iced::{Task, futures::executor::block_on};
use ql_core::{InstanceConfigJson, IntoStringError, json::VersionDetails};
use ql_mod_manager::store::{self, ModId, SearchMod};

use crate::state::{
    DescriptionCache, InstallModsMessage, Launcher, ManageModsMessage, MenuModDescription, Message,
    ModDescriptionMessage, ModDescriptionTab, ProgressBar, State,
};

impl Launcher {
    pub fn update_mod_description(&mut self, msg: ModDescriptionMessage) -> Task<Message> {
        match msg {
            ModDescriptionMessage::ChangeTab(tab) => {
                return self.change_tab(tab);
            }
            ModDescriptionMessage::LoadedDetails(res) => match res {
                Ok(details) => {
                    if let State::ModDescription(menu) = &mut self.state {
                        menu.details = Some(details);
                    } else if let State::ModsDownload(menu) = &mut self.state {
                        if let Some(result) = menu
                            .results
                            .as_mut()
                            .and_then(|n| n.mods.iter_mut().find(|n| n.id == details.id))
                        {
                            *result = details.clone();
                        }
                        if let Some(menu) = &mut menu.description_menu {
                            menu.details = Some(details);
                        }
                    }
                }
                Err(err) => self.set_error(err),
            },
            ModDescriptionMessage::TickDescription(msg) => {
                if let Some(menu) = self.descr_menu() {
                    if let Some(Ok(description)) = &mut menu.description {
                        description.update(msg);
                    }
                }
            }
            ModDescriptionMessage::LoadedDescription(id, desc_text) => {
                self.descr_loaded_description(id, desc_text)
            }
            ModDescriptionMessage::LoadedVersions(id, list) => self.descr_loaded_versions(id, list),
            ModDescriptionMessage::DownloadVersion(version) => {
                return self.descr_download_version(version);
            }
            ModDescriptionMessage::DownloadVersionConfirmed(id, version) => {
                return self.descr_download_version_confirmed(id, version);
            }
            ModDescriptionMessage::SetVersionGameFilter(n) => {
                if let Some(menu) = self.descr_menu() {
                    menu.filter_game = n;
                }
            }
            ModDescriptionMessage::SetVersionLoaderFilter(n) => {
                if let Some(menu) = self.descr_menu() {
                    menu.filter_loader = n;
                }
            }
        }
        Task::none()
    }

    fn descr_loaded_description(&mut self, id: ModId, desc_text: Result<String, String>) {
        let desc = desc_text.clone().map(|n| {
            let ms = frostmark::MarkState::with_html_and_markdown(&n);
            for img in ms.find_image_links() {
                self.images.queue(&img, false);
            }
            ms
        });
        if let State::ModDescription(menu) = &mut self.state {
            menu.description = Some(desc);
        } else if let State::ModsDownload(menu) = &mut self.state {
            menu.description_cache.descriptions.insert(id, desc_text);
            if let Some(menu) = &mut menu.description_menu {
                menu.description = Some(desc);
            }
        }
    }

    fn descr_loaded_versions(
        &mut self,
        id: ModId,
        list: Result<Vec<ql_mod_manager::store::ModVersionInfo>, String>,
    ) {
        if let State::ModDescription(menu) = &mut self.state {
            if id == menu.id {
                menu.versions = Some(list);
            }
        } else if let State::ModsDownload(menu) = &mut self.state {
            menu.description_cache
                .versions
                .insert(id.clone(), list.clone());

            if let Some(menu) = &mut menu.description_menu {
                if id == menu.id {
                    menu.versions = Some(list);
                }
            }
        }
    }

    fn change_tab(&mut self, tab: ModDescriptionTab) -> Task<Message> {
        let show_incompat = self.config.show_incompatible_mod_versions;

        let (already_loaded, id, version_info) = {
            let Some(menu) = self.descr_menu() else {
                return Task::none();
            };
            menu.selected_tab = tab;
            (
                menu.versions.is_some(),
                menu.id.clone(),
                menu.version_info.clone(),
            )
        };

        match tab {
            ModDescriptionTab::Overview => {}
            ModDescriptionTab::Versions => {
                if already_loaded {
                    return Task::none();
                }

                let id2 = id.clone();
                let version_info = if show_incompat {
                    None
                } else if let Some(info) = version_info {
                    Some(info)
                } else if let State::ModsDownload(menu) = &mut self.state {
                    let i = Some((
                        menu.version_json.get_id().into_owned(),
                        menu.config.mod_type,
                    ));
                    menu.description_menu
                        .as_mut()
                        .expect("menu must be open by now")
                        .version_info = i.clone();
                    i
                } else {
                    let i = if let (Ok(version_json), Ok(config)) = (
                        block_on(VersionDetails::load(self.instance())),
                        block_on(InstanceConfigJson::read(self.instance())),
                    ) {
                        Some((version_json.get_id().into_owned(), config.mod_type))
                    } else {
                        None
                    };
                    if let State::ModDescription(menu) = &mut self.state {
                        menu.version_info = i.clone();
                    }
                    i
                };

                // Load extended list, not just front page
                return Task::perform(
                    async move { ql_mod_manager::store::get_versions(&id, version_info).await },
                    move |n| ModDescriptionMessage::LoadedVersions(id2.clone(), n.strerr()).into(),
                );
            }
            ModDescriptionTab::Gallery => {}
        }
        Task::none()
    }

    fn descr_download_version(&mut self, version: String) -> Task<Message> {
        let Some(menu) = self.descr_menu() else {
            return Task::none();
        };
        let id = menu.id.clone();

        let Some(versions) = menu.versions.as_ref().and_then(|n| n.as_ref().ok()) else {
            return Task::none();
        };
        let incompatible = versions
            .iter()
            .find(|v| v.id.as_ref() == version)
            .is_some_and(|v| !v.compatible);

        if incompatible {
            self.state = State::ConfirmAction {
                msg1: "download an incompatible mod version".to_owned(),
                msg2: "This version may not work with this Minecraft version or loader. Continue anyway?".to_owned(),
                yes: ModDescriptionMessage::DownloadVersionConfirmed(id, version).into(),
                no: ManageModsMessage::Open.into(),
            };
            return Task::none();
        }
        self.update_mod_description(ModDescriptionMessage::DownloadVersionConfirmed(id, version))
    }

    fn descr_download_version_confirmed(&mut self, id: ModId, version: String) -> Task<Message> {
        let instance = self.instance().clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.state = State::ImportModpack(ProgressBar::with_recv(receiver));
        Task::perform(
            async move {
                ql_mod_manager::store::download_mod_version(&id, &version, &instance, Some(sender))
                    .await
                    .map(|n| (id, n))
            },
            |res| InstallModsMessage::DownloadCompleteToStore(res.strerr()).into(),
        )
    }

    fn descr_menu(&mut self) -> Option<&mut MenuModDescription> {
        match &mut self.state {
            State::ModsDownload(menu) => menu.description_menu.as_mut(),
            State::ModDescription(menu) => Some(menu),
            _ => None,
        }
    }
}

impl MenuModDescription {
    pub fn load(
        id: ModId,
        details: Option<SearchMod>,
        cache: Option<&DescriptionCache>,
        back_msg: Message,
    ) -> (Self, Task<Message>) {
        let mut t = Vec::new();

        let mut handles = [None, None];

        let description = cache.and_then(|c| c.descriptions.get(&id)).cloned();
        let description = if let Some(description) = description {
            Some(description.map(|n| frostmark::MarkState::with_html_and_markdown(&n)))
        } else {
            // Let it clone, let it clone,  memory is free anyway
            let id = id.clone();
            let id2 = id.clone();

            let (load_description, h) = Task::perform(
                async move { store::get_description(id).await },
                move |res| {
                    ModDescriptionMessage::LoadedDescription(id2.clone(), res.map(|n| n.1).strerr())
                        .into()
                },
            )
            .abortable();
            t.push(load_description);
            handles[0] = Some(h);
            None
        };

        if details.as_ref().is_none_or(|n| !n.is_complete_info) {
            let id = id.clone();
            let (load_details, h) =
                Task::perform(async move { store::get_info(&id).await }, |res| {
                    ModDescriptionMessage::LoadedDetails(res.strerr()).into()
                })
                .abortable();
            t.push(load_details);
            handles[1] = Some(h);
        }

        let t = Task::batch(t);

        let this = Self {
            description,
            details,
            versions: cache.and_then(|c| c.versions.get(&id)).cloned(),
            version_info: None,
            id,
            _handles: handles,
            filter_game: None,
            filter_loader: None,
            selected_tab: ModDescriptionTab::Overview,
            back_msg,
        };
        (this, t)
    }
}
