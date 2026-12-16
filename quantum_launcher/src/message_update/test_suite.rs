use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::Instant,
};

use iced::Task;
use ql_core::{
    DownloadProgress, GenericProgress, Instance, InstanceKind, IntoStringError, LAUNCHER_DIR,
    ListEntry, ListEntryKind, json::forge::ForgeVersionsJson, sanitize_instance_name,
};

use crate::state::{
    Launcher, LauncherSettingsTab, MenuTestSuite, Message, ProgressBar, RunningJob, State, TestJob,
    TestJobProgress, TestJobs, TestLoaders, TestState, TestStatus, TestSuiteMessage, TestSuiteTab,
};

const MAX_CONCURRENT_INSTALLS: usize = 4;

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

                let installed = self
                    .instances
                    .list_get(InstanceKind::Client)
                    .map(|n| n.iter().cloned().collect())
                    .unwrap_or_default();
                let mut menu = MenuTestSuite {
                    versions: versions
                        .into_iter()
                        .map(|n| {
                            let test_state = TestState {
                                selected: true,
                                kind: n.kind,
                                results: HashMap::new(),
                                status: TestStatus::default(),
                                error: None,
                            };
                            (n.name, test_state)
                        })
                        .collect(),
                    versions_forge: None,
                    versions_neoforge: None,
                    loaders: TestLoaders::all(),
                    shown_categories: ListEntryKind::ALL.iter().copied().collect(),
                    tab: TestSuiteTab::default(),
                    filters_open: false,
                    jobs: TestJobs::default(),
                    installed,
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
            TestSuiteMessage::ChangeTab(tab) => {
                if let State::TestSuite(n) = &mut self.state {
                    n.tab = tab;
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
            TestSuiteMessage::DownloadSelected => {
                let State::TestSuite(menu) = &mut self.state else {
                    return Task::none();
                };
                let versions: Vec<String> = menu
                    .versions
                    .iter()
                    .filter(|(name, state)| {
                        state.selected
                            && state.status == TestStatus::Idle
                            && !menu.is_downloaded(name)
                    })
                    .map(|(name, _)| name.clone())
                    .collect();
                for version in versions {
                    menu.enqueue_job(TestJob::CreateInstance { version });
                }
                return self.pump_test_jobs();
            }
            TestSuiteMessage::DownloadVersion(version) => {
                let State::TestSuite(menu) = &mut self.state else {
                    return Task::none();
                };
                let Some(state) = menu.versions.get(&version) else {
                    return Task::none();
                };
                if state.status != TestStatus::Idle || menu.is_downloaded(&version) {
                    return Task::none();
                }
                menu.enqueue_job(TestJob::CreateInstance { version });
                return self.pump_test_jobs();
            }
            TestSuiteMessage::JobDone { job, result } => {
                let State::TestSuite(menu) = &mut self.state else {
                    return Task::none();
                };
                menu.jobs.remove_running(&job);
                if let Some(next) = menu.on_job_done(job, result) {
                    menu.enqueue_job(next);
                }
                menu.refresh();
                return self.pump_test_jobs();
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

    fn pump_test_jobs(&mut self) -> Task<Message> {
        let State::TestSuite(menu) = &mut self.state else {
            return Task::none();
        };

        let mut tasks = Vec::new();

        while menu.jobs.running.len() < MAX_CONCURRENT_INSTALLS {
            let Some(job) = menu.jobs.pop_install() else {
                break;
            };
            match &job {
                TestJob::CreateInstance { version } => {
                    menu.set_status(version, TestStatus::Downloading);
                }
                TestJob::InstallLoader { version, loader } => {
                    menu.set_status(version, TestStatus::Installing(*loader));
                }
                TestJob::Launch { .. } => {}
            }
            let (running, task) = start_job(job);
            menu.jobs.running.push(running);
            tasks.push(task);
        }

        if menu.jobs.running_launch.is_none()
            && let Some(job) = menu.jobs.launch_queue.pop_front()
        {
            if let TestJob::Launch { version, loader } = &job {
                menu.set_status(version, TestStatus::Launching(*loader));
            }
            let (running, task) = start_job(job);
            menu.jobs.running_launch = Some(running);
            tasks.push(task);
        }

        Task::batch(tasks)
    }

    fn start_test_suite(&mut self) -> Task<Message> {
        self.state = State::GenericMessage("Loading Manifest...".to_owned());
        Task::perform(ql_instances::list_versions(), |n| {
            TestSuiteMessage::LoadedManifest(n.map(|(n, _)| n).strerr()).into()
        })
    }
}

type JobFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

fn start_job(job: TestJob) -> (RunningJob, Task<Message>) {
    let started = Instant::now();
    let msg_job = job.clone();
    let (progress, future): (Option<TestJobProgress>, JobFuture) = match &job {
        TestJob::CreateInstance { version } => {
            let (sender, receiver) = std::sync::mpsc::channel();
            let progress = TestJobProgress::Download(ProgressBar::with_recv(receiver));
            let future = Box::pin(create_test_instance(version.clone(), Some(sender)));
            (Some(progress), future)
        }
        TestJob::InstallLoader { version, loader } => {
            let (sender, receiver) = std::sync::mpsc::channel();
            let progress = TestJobProgress::Generic(ProgressBar::with_recv(receiver));
            let future = Box::pin(install_test_loader(
                version.clone(),
                *loader,
                Some(Arc::new(sender)),
            ));
            (Some(progress), future)
        }
        TestJob::Launch { version, loader } => {
            let future = Box::pin(launch_test_instance(version.clone(), *loader));
            (None, future)
        }
    };
    let task = Task::perform(future, move |result| {
        TestSuiteMessage::JobDone {
            job: msg_job.clone(),
            result,
        }
        .into()
    });
    (
        RunningJob {
            job,
            progress,
            started,
        },
        task,
    )
}

async fn create_test_instance(
    version: String,
    progress: Option<std::sync::mpsc::Sender<DownloadProgress>>,
) -> Result<(), String> {
    let instance_name = sanitize_instance_name(version.clone());
    let path = Instance::client(&instance_name).get_instance_path();
    _ = tokio::fs::remove_dir_all(&path).await;

    ql_instances::create_instance(instance_name, ListEntry::new(version), progress, false)
        .await
        .map(|_| ())
        .map_err(|err| err.to_string())
}

async fn launch_test_instance(version: String, loader: TestLoaders) -> Result<(), String> {
    // TODO: launch the instance and wait for a window / exit.
    let _ = (version, loader);
    Err("launching test instances is not implemented yet".to_owned())
}

async fn install_test_loader(
    version: String,
    loader: TestLoaders,
    progress: Option<Arc<std::sync::mpsc::Sender<GenericProgress>>>,
) -> Result<(), String> {
    // TODO: install the loader into the instance.
    let _ = (version, loader, progress);
    Err("installing test loaders is not implemented yet".to_owned())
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
