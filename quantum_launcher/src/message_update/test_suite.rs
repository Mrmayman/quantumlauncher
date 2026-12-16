use std::collections::{HashMap, HashSet};

use iced::Task;
use ql_core::{IntoStringError, LAUNCHER_DIR, ListEntryKind, json::forge::ForgeVersionsJson};

use crate::state::{
    Launcher, LauncherSettingsTab, MenuTestSuite, Message, State, TestLoaders, TestState,
    TestSuiteMessage,
};

/// Versions that cover the most important code paths.
const ESSENTIAL: &[&str] = &[
    "in-20100223",
    "b1.7.3",
    "b1.7.3-lwjgl3",
    "1.5.2",
    "1.6.4",
    "1.7.10",
    "1.8.9",
    "1.12.2",
    "1.17.1",
    "1.18.2",
    "1.19.3",
    "1.20.5",
    "26.1-snap1",
    "26.1-snapshot-11",
];

impl Launcher {
    pub fn update_test_suite(&mut self, msg: TestSuiteMessage) -> Task<Message> {
        match msg {
            TestSuiteMessage::Open => {
                if !LAUNCHER_DIR.ends_with("tests") && !crate::cli::is_test_mode() {
                    self.state = State::TestSuiteWarning;
                    return Task::none();
                }
                return self.start_test_suite();
            }
            TestSuiteMessage::WarningProceedAnyway => return self.start_test_suite(),
            TestSuiteMessage::WarningUseTestsDir => {
                let dir = LAUNCHER_DIR.join("tests");
                if let Err(err) = std::fs::create_dir_all(&dir) {
                    self.set_error(format!("Could not create tests directory: {err}"));
                    return Task::none();
                }
                let exe = match std::env::current_exe() {
                    Ok(n) => n,
                    Err(err) => {
                        self.set_error(format!("Could not get launcher path: {err}"));
                        return Task::none();
                    }
                };
                let mut cmd = std::process::Command::new(exe);
                cmd.arg("--dir").arg(&dir).arg("--test-mode");
                ql_core::no_window!(cmd);
                if let Err(err) = cmd.spawn() {
                    self.set_error(format!(
                        "Could not start launcher in tests directory: {err}"
                    ));
                    return Task::none();
                }
                return self.close_launcher();
            }
            TestSuiteMessage::WarningCancel => {
                self.go_to_launcher_settings(LauncherSettingsTab::About);
                return Task::none();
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

                let mut menu = MenuTestSuite {
                    versions: versions
                        .into_iter()
                        .map(|n| {
                            let test_state = TestState {
                                selected: true,
                                kind: n.kind,
                                results: HashMap::new(),
                            };
                            (n.name, test_state)
                        })
                        .collect(),
                    versions_forge: None,
                    versions_neoforge: None,
                    loaders: TestLoaders::all(),
                    shown_categories: ListEntryKind::ALL.iter().copied().collect(),
                    show_only_selected: false,
                    filters_open: false,
                    visible_versions: Vec::new(),
                    fail_count: 0,
                    selected_count: 0,
                    all_selected: false,
                };
                menu.refresh();
                self.state = State::TestSuite(menu);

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
            TestSuiteMessage::ToggleVersion(name) => {
                if let State::TestSuite(n) = &mut self.state {
                    if let Some(version) = n.versions.get_mut(&name) {
                        version.selected = !version.selected;
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::ToggleCategory(kind) => {
                if let State::TestSuite(n) = &mut self.state {
                    if !n.shown_categories.remove(&kind) {
                        n.shown_categories.insert(kind);
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::ToggleShowOnlySelected(enabled) => {
                if let State::TestSuite(n) = &mut self.state {
                    n.show_only_selected = enabled;
                    n.refresh();
                }
            }
            TestSuiteMessage::ToggleFilters => {
                if let State::TestSuite(n) = &mut self.state {
                    n.filters_open = !n.filters_open;
                }
            }
            TestSuiteMessage::ToggleSelectAll => {
                if let State::TestSuite(n) = &mut self.state {
                    let all_selected = n.all_selected;
                    let categories = &n.shown_categories;
                    for version in n.versions.values_mut() {
                        if categories.contains(&version.kind) {
                            version.selected = !all_selected;
                        }
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::SelectEssential => {
                if let State::TestSuite(n) = &mut self.state {
                    let categories = &n.shown_categories;
                    for (name, version) in &mut n.versions {
                        if categories.contains(&version.kind) {
                            version.selected = ESSENTIAL.contains(&name.as_str());
                        }
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::SetResult {
                version,
                loader,
                result,
            } => {
                if let State::TestSuite(n) = &mut self.state {
                    if let Some(version) = n.versions.get_mut(&version) {
                        version.results.insert(loader, result);
                    }
                    n.refresh();
                }
            }
        }
        Task::none()
    }

    fn start_test_suite(&mut self) -> Task<Message> {
        self.state = State::GenericMessage("Loading Manifest...".to_owned());
        Task::perform(ql_instances::list_versions(), |n| {
            TestSuiteMessage::LoadedManifest(n.map(|(n, _)| n).strerr()).into()
        })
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
