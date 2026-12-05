use std::collections::HashSet;

use iced::Task;
use ql_core::{IntoStringError, json::forge::ForgeVersionsJson};

use crate::state::{
    Launcher, MenuTestSuite, Message, State, TestLoaders, TestState, TestStatus, TestSuiteMessage,
};

impl Launcher {
    pub fn update_test_suite(&mut self, msg: TestSuiteMessage) -> Task<Message> {
        match msg {
            TestSuiteMessage::Open => {
                self.state = State::GenericMessage("Loading Manifest...".to_owned());
                return Task::perform(ql_instances::list_versions(), |n| {
                    TestSuiteMessage::LoadedManifest(
                        n.map(|(mut n, _)| {
                            n.retain(|n| !n.name.ends_with("-lwjgl3"));
                            n
                        })
                        .strerr(),
                    )
                    .into()
                });
            }
            TestSuiteMessage::LoadedManifest(versions) => {
                let versions = match versions {
                    Ok(n) => n,
                    Err(err) => {
                        self.set_error(err);
                        return Task::none();
                    }
                };

                let load_forge = Task::perform(forge_supported_versions(), |n| {
                    TestSuiteMessage::LoadedForge(n).into()
                });
                let load_neoforge = Task::perform(
                    neoforge_supported_versions(versions.iter().map(|n| n.name.clone()).collect()),
                    |n| TestSuiteMessage::LoadedNeoforge(n).into(),
                );

                let list = self.instances.list_get(ql_core::InstanceKind::Client);

                self.state = State::TestSuite(MenuTestSuite {
                    versions: versions
                        .into_iter()
                        .map(|n| {
                            let test_state = TestState {
                                status: if list.is_some_and(|l| l.contains(&n.name)) {
                                    TestStatus::Installed
                                } else {
                                    TestStatus::NotInstalled
                                },
                                tested_loaders: TestLoaders::empty(),
                                kind: n.kind,
                            };
                            (n.name, test_state)
                        })
                        .collect(),
                    versions_forge: None,
                    versions_neoforge: None,
                    loaders: TestLoaders::all(),
                });

                return Task::batch([load_forge, load_neoforge]);
            }
            TestSuiteMessage::LoadedForge(items) => match items {
                Ok(items) => {
                    if let State::TestSuite(n) = &mut self.state {
                        n.versions_forge = Some(items);
                    }
                }
                Err(err) => self.set_error(err),
            },
            TestSuiteMessage::LoadedNeoforge(items) => match items {
                Ok(items) => {
                    if let State::TestSuite(n) = &mut self.state {
                        n.versions_neoforge = Some(items);
                    }
                }
                Err(err) => self.set_error(err),
            },
            TestSuiteMessage::ToggleLoader(loader, enabled) => {
                if let State::TestSuite(n) = &mut self.state {
                    n.loaders.set(loader, enabled);
                }
            }
        }
        Task::none()
    }
}

async fn forge_supported_versions() -> Result<HashSet<String>, String> {
    let json = ForgeVersionsJson::download()
        .await
        .map_err(|err| format!("failed to download Forge versions: {err}"))?;

    Ok(json
        .promos
        .keys()
        .filter_map(|key| {
            key.strip_suffix("-latest")
                .or_else(|| key.strip_suffix("-recommended"))
                .map(str::to_owned)
        })
        .collect())
}

async fn neoforge_supported_versions(versions: Vec<String>) -> Result<HashSet<String>, String> {
    let collect = ql_mod_manager::loaders::neoforge::supported_minecraft_versions(&versions)
        .await
        .map_err(|err| format!("failed to download NeoForge versions: {err}"))?
        .into_iter()
        .collect();
    Ok(collect)
}
