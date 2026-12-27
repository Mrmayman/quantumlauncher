use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{Task, widget::scrollable};
use ql_core::{
    InstanceKind, IntoStringError, LAUNCHER_DIR, ListEntryKind, err,
    json::{GlobalSettings, forge::ForgeVersionsJson},
};

use crate::{
    message_handler::test_suite::{
        create_test_instance, install_test_loader, launch_test_instance,
    },
    state::{
        LAUNCH_CONCURRENCY_MAX, LAUNCH_CONCURRENCY_MIN, LAUNCH_TIMEOUT_DEFAULT_SECS,
        LAUNCH_TIMEOUT_MAX_SECS, LAUNCH_TIMEOUT_MIN_SECS, Launcher, LauncherSettingsTab,
        MenuTestSuite, Message, ProgressBar, RunningJob, State, TEST_SUITE_GRID_SCROLL_ID,
        TestFail, TestJob, TestJobProgress, TestJobs, TestLoaders, TestRecord, TestState,
        TestStatus, TestSuiteMessage, TestSuiteTab,
    },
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
    "26.2-pre-1",
    "26.4.1",
];

impl Launcher {
    pub fn update_test_suite(&mut self, msg: TestSuiteMessage) -> Task<Message> {
        match msg {
            TestSuiteMessage::Open => {
                if self.test_suite.is_some() {
                    self.state = State::TestSuite;
                    return Task::none();
                }
                if !crate::cli::is_test_mode() {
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
                    .map(|n| MenuTestSuite::filter_installed(n.iter().cloned()));
                let mut menu = MenuTestSuite {
                    versions: versions
                        .into_iter()
                        .map(|n| {
                            let test_state = TestState {
                                selected: ESSENTIAL.contains(&n.name.as_str()),
                                kind: n.kind,
                                results: HashMap::new(),
                                fails: HashMap::new(),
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
                    modal: None,
                    timeout_secs: LAUNCH_TIMEOUT_DEFAULT_SECS,
                    timeout_input: LAUNCH_TIMEOUT_DEFAULT_SECS.to_string(),
                    launch_concurrency: default_launch_concurrency(),
                    jobs: TestJobs::default(),
                    installed,
                    hovered: None,
                    confirm_delete: None,
                    pending_delete: None,
                    visible_versions: Vec::new(),
                    fail_count: 0,
                    selected_count: 0,
                    all_selected: false,
                    grid_scroll: 0.0,
                };
                menu.load_records();
                menu.refresh();
                self.test_suite = Some(menu);
                self.state = State::TestSuite;

                return Task::batch([load_forge, load_neoforge]);
            }
            TestSuiteMessage::LoadedForge(items) => {
                let items = match items {
                    Ok(items) => items,
                    Err(err) => {
                        self.set_error(err);
                        HashSet::new()
                    }
                };
                if let Some(n) = &mut self.test_suite {
                    n.versions_forge = Some(items);
                }
            }
            TestSuiteMessage::LoadedNeoforge(items) => {
                let items = match items {
                    Ok(items) => items,
                    Err(err) => {
                        self.set_error(err);
                        HashSet::new()
                    }
                };
                if let Some(n) = &mut self.test_suite {
                    n.versions_neoforge = Some(items);
                }
            }
            TestSuiteMessage::ToggleLoader(loader, enabled) => {
                if let Some(n) = &mut self.test_suite {
                    n.loaders.set(loader, enabled);
                }
            }
            TestSuiteMessage::ToggleVersion(name) => {
                if let Some(n) = &mut self.test_suite {
                    if let Some(version) = n.versions.get_mut(&name) {
                        version.selected = !version.selected;
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::ToggleCategory(kind) => {
                if let Some(n) = &mut self.test_suite {
                    if !n.shown_categories.remove(&kind) {
                        n.shown_categories.insert(kind);
                    }
                    n.hovered = None;
                    n.confirm_delete = None;
                    n.grid_scroll = 0.0;
                    n.refresh();
                }
                return scrollable::scroll_to(
                    scrollable::Id::new(TEST_SUITE_GRID_SCROLL_ID),
                    scrollable::AbsoluteOffset::default(),
                );
            }
            TestSuiteMessage::ChangeTab(tab) => {
                if let Some(n) = &mut self.test_suite {
                    n.tab = tab;
                    n.hovered = None;
                    n.confirm_delete = None;
                    n.pending_delete = None;
                    n.grid_scroll = 0.0;
                    n.refresh();
                }
                return scrollable::scroll_to(
                    scrollable::Id::new(TEST_SUITE_GRID_SCROLL_ID),
                    scrollable::AbsoluteOffset::default(),
                );
            }
            TestSuiteMessage::ToggleModal(m) => {
                if let Some(n) = &mut self.test_suite {
                    n.toggle_modal(m);
                    return scrollable::scroll_to(
                        scrollable::Id::new(TEST_SUITE_GRID_SCROLL_ID),
                        scrollable::AbsoluteOffset {
                            x: 0.0,
                            y: n.grid_scroll,
                        },
                    );
                }
            }
            TestSuiteMessage::LaunchConcurrencyChanged(n) => {
                if let Some(menu) = &mut self.test_suite {
                    menu.launch_concurrency =
                        (n.round() as usize).clamp(LAUNCH_CONCURRENCY_MIN, LAUNCH_CONCURRENCY_MAX);
                }
            }
            TestSuiteMessage::TimeoutChanged(secs) => {
                if let Some(n) = &mut self.test_suite {
                    n.timeout_secs = (secs.round() as u64)
                        .clamp(LAUNCH_TIMEOUT_MIN_SECS, LAUNCH_TIMEOUT_MAX_SECS);
                    n.timeout_input = n.timeout_secs.to_string();
                }
            }
            TestSuiteMessage::TimeoutInput(input) => {
                if let Some(n) = &mut self.test_suite {
                    if let Ok(secs) = input.parse::<u64>() {
                        n.timeout_secs =
                            secs.clamp(LAUNCH_TIMEOUT_MIN_SECS, LAUNCH_TIMEOUT_MAX_SECS);
                    }
                    n.timeout_input = input;
                }
            }
            TestSuiteMessage::TimeoutInputSubmit => {
                if let Some(n) = &mut self.test_suite {
                    n.timeout_input = n.timeout_secs.to_string();
                }
            }
            TestSuiteMessage::GridScrolled(offset) => {
                if let Some(n) = &mut self.test_suite {
                    n.grid_scroll = offset;
                    n.hovered = None;
                    n.confirm_delete = None;
                }
            }
            TestSuiteMessage::ToggleSelectAll => {
                if let Some(n) = &mut self.test_suite {
                    n.confirm_delete = None;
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
                if let Some(n) = &mut self.test_suite {
                    n.confirm_delete = None;
                    let categories = &n.shown_categories;
                    for (name, version) in &mut n.versions {
                        if categories.contains(&version.kind) {
                            version.selected = ESSENTIAL.contains(&name.as_str());
                        }
                    }
                    n.refresh();
                }
            }
            TestSuiteMessage::StartSelected => {
                let Some(menu) = &mut self.test_suite else {
                    return Task::none();
                };
                menu.confirm_delete = None;
                let versions: Vec<String> = menu
                    .versions
                    .iter()
                    .filter(|(_, state)| state.selected && state.status == TestStatus::Idle)
                    .map(|(name, _)| name.clone())
                    .collect();
                for version in versions {
                    menu.start_version(&version);
                }
                menu.refresh();
                let records = menu.records();
                let pump = self.pump_test_jobs();
                return Task::batch([pump, save_test_records(records)]);
            }
            TestSuiteMessage::RestartFailed => {
                let Some(menu) = &mut self.test_suite else {
                    return Task::none();
                };
                menu.confirm_delete = None;
                menu.restart_failed();
                menu.refresh();
                let records = menu.records();
                let pump = self.pump_test_jobs();
                return Task::batch([pump, save_test_records(records)]);
            }
            TestSuiteMessage::StartVersion(version) => {
                let Some(menu) = &mut self.test_suite else {
                    return Task::none();
                };
                menu.confirm_delete = None;
                menu.start_version(&version);
                menu.refresh();
                let records = menu.records();
                let pump = self.pump_test_jobs();
                return Task::batch([pump, save_test_records(records)]);
            }
            TestSuiteMessage::ClearRecords => {
                let Some(menu) = &mut self.test_suite else {
                    return Task::none();
                };
                for state in menu.versions.values_mut() {
                    state.results.clear();
                    state.fails.clear();
                    state.error = None;
                }
                menu.refresh();
                return save_test_records(menu.records());
            }
            TestSuiteMessage::RowHovered(name) => {
                if let Some(n) = &mut self.test_suite {
                    n.hovered = Some(name);
                }
            }
            TestSuiteMessage::RowUnhovered(name) => {
                if let Some(n) = &mut self.test_suite {
                    if n.hovered.as_deref() == Some(&name) {
                        n.hovered = None;
                    }
                    if n.confirm_delete.as_deref() == Some(&name) {
                        n.confirm_delete = None;
                    }
                }
            }
            TestSuiteMessage::DeleteVersion(name) => {
                let result = {
                    let Some(n) = &mut self.test_suite else {
                        return Task::none();
                    };
                    if n.confirm_delete.as_deref() == Some(&name) {
                        n.delete_instances(&[name])
                    } else {
                        n.confirm_delete = Some(name);
                        Ok(())
                    }
                };
                if let Err(err) = result {
                    self.set_error(err);
                }
            }
            TestSuiteMessage::DeleteSelected => {
                let result = {
                    let Some(n) = &mut self.test_suite else {
                        return Task::none();
                    };
                    let versions = n.deletable_selected();
                    if versions.is_empty() {
                        return Task::none();
                    }
                    if versions.len() > 1 {
                        n.confirm_delete = None;
                        n.pending_delete = Some(versions);
                        return Task::none();
                    }
                    n.delete_instances(&versions)
                };
                if let Err(err) = result {
                    self.set_error(err);
                }
            }
            TestSuiteMessage::ConfirmDelete => {
                let result = {
                    let Some(n) = &mut self.test_suite else {
                        return Task::none();
                    };
                    let Some(versions) = n.pending_delete.take() else {
                        return Task::none();
                    };
                    n.delete_instances(&versions)
                };
                if let Err(err) = result {
                    self.set_error(err);
                }
            }
            TestSuiteMessage::CancelDelete => {
                if let Some(n) = &mut self.test_suite {
                    n.pending_delete = None;
                    n.confirm_delete = None;
                }
            }
            TestSuiteMessage::JobDone { job, result } => {
                let Some(menu) = &mut self.test_suite else {
                    return Task::none();
                };
                if !menu.jobs.is_running(&job) {
                    return Task::none();
                }
                menu.jobs.remove_running(&job);
                if let Some(next) = menu.on_job_done(job, result) {
                    menu.enqueue_job(next);
                }
                menu.refresh();
                let records = menu.records();
                let pump = self.pump_test_jobs();
                return Task::batch([pump, save_test_records(records)]);
            }
        }
        Task::none()
    }

    fn pump_test_jobs(&mut self) -> Task<Message> {
        let Some(menu) = &mut self.test_suite else {
            return Task::none();
        };

        let mut tasks = Vec::new();
        let timeout = Duration::from_secs(menu.timeout_secs);

        let global_settings = self.config.global_settings.clone();
        let extra_java_args = self.config.extra_java_args.clone().unwrap_or_default();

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
            let (running, task) = start_job(
                job,
                timeout,
                global_settings.clone(),
                extra_java_args.clone(),
            );
            menu.jobs.running.push(running);
            tasks.push(task);
        }

        while menu.jobs.running_launches.len() < menu.launch_concurrency {
            let Some(job) = menu.jobs.pop_launch() else {
                break;
            };
            if let TestJob::Launch { version, loader } = &job {
                menu.set_status(version, TestStatus::Launching(*loader));
            }
            let (running, task) = start_job(
                job,
                timeout,
                global_settings.clone(),
                extra_java_args.clone(),
            );
            menu.jobs.running_launches.push(running);
            tasks.push(task);
        }

        if menu.jobs.running_launches.is_empty() && menu.jobs.launch_queue.is_empty() {
            crate::message_handler::test_suite::cleanup();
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

fn default_launch_concurrency() -> usize {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    (threads / 4).clamp(LAUNCH_CONCURRENCY_MIN, LAUNCH_CONCURRENCY_MAX)
}

type JobFuture = Pin<Box<dyn Future<Output = Result<(), TestFail>> + Send>>;

static SAVE_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SAVE_LOCK: tokio::sync::Mutex<u64> = tokio::sync::Mutex::const_new(0);

fn save_test_records(records: HashMap<String, TestRecord>) -> Task<Message> {
    let revision = SAVE_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    Task::perform(
        async move {
            let mut last = SAVE_LOCK.lock().await;
            if revision <= *last {
                return Ok(());
            }
            let path = LAUNCHER_DIR.join("test_results.json");
            let json = serde_json::to_string(&records).map_err(|err| err.to_string())?;
            tokio::fs::write(&path, json)
                .await
                .map_err(|err| err.to_string())?;
            *last = revision;
            Ok(())
        },
        |result: Result<(), String>| {
            if let Err(err) = result {
                err!("Failed to save test results: {err}");
            }
            Message::Nothing
        },
    )
}

fn start_job(
    job: TestJob,
    timeout: Duration,
    global_settings: Option<GlobalSettings>,
    extra_java_args: Vec<String>,
) -> (RunningJob, Task<Message>) {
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
            let future = Box::pin(launch_test_instance(
                version.clone(),
                *loader,
                timeout,
                global_settings,
                extra_java_args,
            ));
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
