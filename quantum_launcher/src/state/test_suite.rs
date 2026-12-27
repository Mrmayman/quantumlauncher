use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    time::Instant,
};

use indexmap::IndexMap;
use ql_core::{
    DownloadProgress, GenericProgress, Instance, LAUNCHER_DIR, ListEntryKind, Loader,
    is_instance_name_sanitized, sanitize_instance_name,
};
use ql_instances::DOWNLOAD_LOCK_FILE;
use serde::{Deserialize, Serialize};

use crate::state::ProgressBar;

pub const TEST_SUITE_GRID_SCROLL_ID: &str = "MenuTestSuite:grid";
pub const LAUNCH_TIMEOUT_DEFAULT_SECS: u64 = 60;
pub const LAUNCH_TIMEOUT_MIN_SECS: u64 = 10;
pub const LAUNCH_TIMEOUT_MAX_SECS: u64 = 300;
pub const LAUNCH_CONCURRENCY_MIN: usize = 1;
pub const LAUNCH_CONCURRENCY_MAX: usize = 4;

pub struct MenuTestSuite {
    pub versions: IndexMap<String, TestState>,
    pub versions_forge: Option<HashSet<String>>,
    pub versions_neoforge: Option<HashSet<String>>,
    /// Which loaders to test.
    pub loaders: TestLoaders,
    pub shown_categories: HashSet<ListEntryKind>,
    pub tab: TestSuiteTab,
    /// At most one dropdown/popover is open at a time.
    pub modal: Option<TestModal>,
    pub timeout_secs: u64,
    pub timeout_input: String,
    pub launch_concurrency: usize,
    pub jobs: TestJobs,
    pub installed: Option<HashSet<String>>,
    pub hovered: Option<String>,
    /// Row awaiting a second click to delete.
    pub confirm_delete: Option<String>,
    /// Versions awaiting confirmation in the bulk delete modal.
    pub pending_delete: Option<Vec<String>>,

    // Cached:
    pub visible_versions: Vec<String>,
    pub fail_count: usize,
    pub selected_count: usize,
    pub all_selected: bool,
    /// Scroll offset of the virtualized version grid.
    pub grid_scroll: f32,
}

impl MenuTestSuite {
    /// Opens `modal`, or closes it if already open. Only one modal is open at a time.
    pub fn toggle_modal(&mut self, modal: TestModal) {
        self.modal = if self.modal == Some(modal) {
            None
        } else {
            Some(modal)
        };
        self.hovered = None;
        self.confirm_delete = None;
    }

    /// Filters out instances whose download is still incomplete.
    pub fn filter_installed(names: impl IntoIterator<Item = String>) -> HashSet<String> {
        names
            .into_iter()
            .filter(|name| {
                !Instance::client(name)
                    .get_instance_path()
                    .join(DOWNLOAD_LOCK_FILE)
                    .exists()
            })
            .collect()
    }

    /// Recomputes all cached data. Call after any state change.
    pub fn refresh(&mut self) {
        let visible: Vec<String> = self
            .versions
            .iter()
            .filter(|(_, state)| self.is_visible(state))
            .map(|(name, _)| name.clone())
            .collect();
        self.visible_versions = visible;
        if self.visible_versions.is_empty() {
            self.grid_scroll = 0.0;
        }

        self.fail_count = self
            .versions
            .values()
            .map(|n| {
                let failed = n
                    .results
                    .values()
                    .filter(|n| **n == TestResult::Failed)
                    .count();
                failed + usize::from(n.error.is_some() && failed == 0)
            })
            .sum();

        self.selected_count = self.versions.values().filter(|n| n.selected).count();

        self.all_selected = !self.visible_versions.is_empty()
            && self
                .visible_versions
                .iter()
                .all(|name| self.versions.get(name).is_some_and(|state| state.selected));

        let confirm_stale = self.confirm_delete.as_ref().is_some_and(|name| {
            !self
                .versions
                .get(name)
                .is_some_and(|state| self.is_deletable(name, state))
        });
        if confirm_stale {
            self.confirm_delete = None;
        }
    }

    /// Loads previous test results from disk, if present and valid.
    pub fn load_records(&mut self) {
        let path = LAUNCHER_DIR.join("test_results.json");
        let Ok(json) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(records) = serde_json::from_str::<HashMap<String, TestRecord>>(&json) else {
            return;
        };
        for (version, record) in records {
            let Some(state) = self.versions.get_mut(&version) else {
                continue;
            };
            for name in record.success {
                if let Some(loader) = TestLoaders::from_display_name(&name) {
                    state.results.insert(loader, TestResult::Success);
                }
            }
            let mut fails = record.fails;
            for loader in TestLoaders::ALL_LOADERS {
                if let Some(fail) = fails.remove(loader.name()) {
                    state.results.insert(loader, TestResult::Failed);
                    state.error = Some(fail.clone());
                    state.fails.insert(loader, fail);
                }
            }
            if let Some(error) = record.error {
                state.error = Some(error);
            }
        }
    }

    /// Collects the current results into a compact map for saving.
    pub fn records(&self) -> HashMap<String, TestRecord> {
        let mut records = HashMap::new();
        for (name, state) in &self.versions {
            let success: Vec<String> = TestLoaders::ALL_LOADERS
                .into_iter()
                .filter(|&loader| state.result(loader) == TestResult::Success)
                .map(|loader| loader.name().to_owned())
                .collect();
            let fails: HashMap<String, TestFail> = state
                .fails
                .iter()
                .map(|(loader, fail)| (loader.name().to_owned(), fail.clone()))
                .collect();
            let error = if fails.is_empty() {
                state.error.clone()
            } else {
                None
            };
            if success.is_empty() && fails.is_empty() && error.is_none() {
                continue;
            }
            records.insert(
                name.clone(),
                TestRecord {
                    success,
                    fails,
                    error,
                },
            );
        }
        records
    }

    /// Whether the compatibility lists and instance list have finished loading.
    pub fn is_ready(&self) -> bool {
        self.versions_forge.is_some()
            && self.versions_neoforge.is_some()
            && self.installed.is_some()
    }

    /// Whether `loader` can be tested on `version`.
    pub fn supports(&self, version: &str, loader: TestLoaders) -> bool {
        match loader {
            TestLoaders::VANILLA | TestLoaders::FABRIC | TestLoaders::QUILT => true,
            TestLoaders::FORGE => self
                .versions_forge
                .as_ref()
                .is_some_and(|n| n.contains(version)),
            TestLoaders::NEOFORGE => self
                .versions_neoforge
                .as_ref()
                .is_some_and(|n| n.contains(version)),
            _ => false,
        }
    }

    /// Whether `state` passes the current filters.
    pub fn is_visible(&self, state: &TestState) -> bool {
        self.shown_categories.contains(&state.kind)
            && match self.tab {
                TestSuiteTab::Selected => state.selected,
                TestSuiteTab::Fails => state.has_failed(),
                _ => true,
            }
    }

    /// The loaders that should be tested on `version`.
    pub fn expected_loaders<'a>(
        &'a self,
        version: &'a str,
    ) -> impl Iterator<Item = TestLoaders> + 'a {
        TestLoaders::ALL_LOADERS
            .into_iter()
            .filter(move |&loader| self.loaders.contains(loader) && self.supports(version, loader))
    }

    pub fn enqueue_job(&mut self, job: TestJob) {
        let is_create = matches!(job, TestJob::CreateInstance { .. });
        let version = job.version();
        if self.confirm_delete.as_deref() == Some(version) {
            self.confirm_delete = None;
        }
        self.set_status(version, TestStatus::Queued);
        if is_create && let Some(state) = self.versions.get_mut(version) {
            state.error = None;
        }
        self.jobs.enqueue(job);
    }

    pub fn set_status(&mut self, version: &str, status: TestStatus) {
        if let Some(state) = self.versions.get_mut(version) {
            state.status = status;
        }
    }

    pub fn running_job(&self, version: &str) -> Option<&RunningJob> {
        self.jobs
            .running
            .iter()
            .chain(self.jobs.running_launches.iter())
            .find(|n| n.job.version() == version)
    }

    pub fn is_downloaded(&self, version: &str) -> bool {
        let Some(installed) = &self.installed else {
            return false;
        };
        if installed.contains(version) {
            return true;
        }
        if is_instance_name_sanitized(version) {
            return false;
        }
        let name = sanitize_instance_name(version.to_owned());
        installed.contains(&name)
    }

    pub fn is_deletable(&self, name: &str, state: &TestState) -> bool {
        state.status == TestStatus::Idle && self.is_downloaded(name)
    }

    /// Selected versions that can currently be deleted.
    pub fn deletable_selected(&self) -> Vec<String> {
        self.versions
            .iter()
            .filter(|(name, state)| state.selected && self.is_deletable(name, state))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Deletes the downloaded files for `versions`, keeping test results.
    pub fn delete_instances(&mut self, versions: &[String]) -> Result<(), String> {
        let mut error = None;
        for version in versions {
            let deletable = self
                .versions
                .get(version)
                .is_some_and(|state| self.is_deletable(version, state));
            if !deletable {
                continue;
            }

            let instance_name = sanitize_instance_name(version.clone());
            let path = Instance::client(&instance_name).get_instance_path();
            if let Err(err) = std::fs::remove_dir_all(&path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                error.get_or_insert(format!("Could not delete {version}: {err}"));
                continue;
            }
            if let Some(installed) = &mut self.installed {
                installed.remove(&instance_name);
                installed.remove(version);
            }
        }
        self.confirm_delete = None;
        self.pending_delete = None;
        self.refresh();
        match error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    /// Starts testing `version`, downloading it first if needed.
    ///
    /// Re-runs only failed loaders if any, otherwise restarts from scratch.
    pub fn start_version(&mut self, version: &str) {
        if !self.is_ready() {
            return;
        }
        let Some(state) = self.versions.get(version) else {
            return;
        };
        if state.status != TestStatus::Idle {
            return;
        }

        let downloaded = self.is_downloaded(version);
        let failed: Vec<TestLoaders> = if downloaded {
            self.expected_loaders(version)
                .filter(|&loader| state.result(loader) == TestResult::Failed)
                .collect()
        } else {
            Vec::new()
        };

        let Some(state) = self.versions.get_mut(version) else {
            return;
        };

        if failed.is_empty() {
            state.results.clear();
            state.fails.clear();
        } else {
            for loader in &failed {
                state.results.remove(loader);
                state.fails.remove(loader);
            }
        }
        state.error = None;

        let job = if !downloaded {
            Some(TestJob::CreateInstance {
                version: version.to_owned(),
            })
        } else if let Some(&loader) = failed.first() {
            Some(Self::job_for_loader(version.to_owned(), loader))
        } else {
            self.next_job(version)
        };
        if let Some(job) = job {
            self.enqueue_job(job);
        }
    }

    /// Restarts every failed version.
    pub fn restart_failed(&mut self) {
        let failed_versions: Vec<String> = self
            .versions
            .iter()
            .filter(|(_, state)| state.has_failed())
            .map(|(name, _)| name.clone())
            .collect();
        for version in failed_versions {
            self.start_version(&version);
        }
    }

    /// The next job for `version`, based on what has already been tested.
    fn next_job(&self, version: &str) -> Option<TestJob> {
        let state = self.versions.get(version)?;
        let loader = self
            .expected_loaders(version)
            .find(|&loader| state.result(loader) == TestResult::NotLaunched)?;
        Some(Self::job_for_loader(version.to_owned(), loader))
    }

    fn job_for_loader(version: String, loader: TestLoaders) -> TestJob {
        if loader == TestLoaders::VANILLA {
            TestJob::Launch { version, loader }
        } else {
            TestJob::InstallLoader { version, loader }
        }
    }

    /// Reacts to a finished job and returns the next job for that instance.
    pub fn on_job_done(&mut self, job: TestJob, result: Result<(), TestFail>) -> Option<TestJob> {
        let version = job.version().to_owned();
        let state = self.versions.get_mut(&version)?;
        state.status = TestStatus::Idle;

        match job {
            TestJob::CreateInstance { .. } => {
                if let Err(err) = result {
                    state.error = Some(truncate_fail(err));
                    return None;
                }
                if let Some(installed) = &mut self.installed {
                    installed.insert(sanitize_instance_name(version.clone()));
                }
                self.next_job(&version)
            }
            TestJob::Launch { loader, .. } => {
                match result {
                    Ok(()) => {
                        state.results.insert(loader, TestResult::Success);
                        state.fails.remove(&loader);
                    }
                    Err(err) => {
                        let fail = truncate_fail(err);
                        state.results.insert(loader, TestResult::Failed);
                        state.error = Some(fail.clone());
                        state.fails.insert(loader, fail);
                    }
                }
                self.next_job(&version)
            }
            TestJob::InstallLoader { loader, .. } => match result {
                Ok(()) => Some(TestJob::Launch { version, loader }),
                Err(err) => {
                    let fail = truncate_fail(err);
                    state.results.insert(loader, TestResult::Failed);
                    state.error = Some(fail.clone());
                    state.fails.insert(loader, fail);
                    self.next_job(&version)
                }
            },
        }
    }
}

/// A unit of work in the test suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestJob {
    CreateInstance {
        version: String,
    },
    Launch {
        version: String,
        loader: TestLoaders,
    },
    InstallLoader {
        version: String,
        loader: TestLoaders,
    },
}

impl TestJob {
    pub fn version(&self) -> &str {
        match self {
            Self::CreateInstance { version }
            | Self::Launch { version, .. }
            | Self::InstallLoader { version, .. } => version,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::CreateInstance { version } => format!("Downloading {version}"),
            Self::InstallLoader { version, loader } => {
                format!("Installing {} for {version}", loader.name())
            }
            Self::Launch { version, loader } => {
                format!("Launching {version} ({})", loader.name())
            }
        }
    }
}

/// A job that is currently running.
pub struct RunningJob {
    pub job: TestJob,
    pub progress: Option<TestJobProgress>,
    pub started: Instant,
}

/// Queues for the test suite job system.
///
/// Installs (creating instances and installing loaders) run in parallel,
/// and launches run in parallel up to a CPU-based limit.
#[derive(Default)]
pub struct TestJobs {
    pub install_queue: VecDeque<TestJob>,
    pub launch_queue: VecDeque<TestJob>,
    pub running: Vec<RunningJob>,
    pub running_launches: Vec<RunningJob>,
    /// Bumped whenever a queue changes, for view caching.
    pub revision: u64,
}

impl TestJobs {
    pub fn enqueue(&mut self, job: TestJob) {
        match job {
            TestJob::Launch { .. } => self.launch_queue.push_back(job),
            TestJob::CreateInstance { .. } | TestJob::InstallLoader { .. } => {
                self.install_queue.push_back(job);
            }
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn pop_install(&mut self) -> Option<TestJob> {
        let job = self.install_queue.pop_front()?;
        self.revision = self.revision.wrapping_add(1);
        Some(job)
    }

    pub fn pop_launch(&mut self) -> Option<TestJob> {
        let job = self.launch_queue.pop_front()?;
        self.revision = self.revision.wrapping_add(1);
        Some(job)
    }

    pub fn is_running(&self, job: &TestJob) -> bool {
        self.running
            .iter()
            .chain(self.running_launches.iter())
            .any(|n| n.job == *job)
    }

    pub fn tick(&mut self) {
        for job in self
            .running
            .iter_mut()
            .chain(self.running_launches.iter_mut())
        {
            if let Some(progress) = &mut job.progress {
                progress.tick();
            }
        }
    }

    pub fn remove_running(&mut self, job: &TestJob) {
        match job {
            TestJob::Launch { .. } => self.running_launches.retain(|n| n.job != *job),
            TestJob::CreateInstance { .. } | TestJob::InstallLoader { .. } => {
                self.running.retain(|n| n.job != *job);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestStatus {
    #[default]
    Idle,
    Queued,
    Downloading,
    Launching(TestLoaders),
    Installing(TestLoaders),
}

impl TestStatus {
    pub fn label(self) -> Option<Cow<'static, str>> {
        match self {
            Self::Idle => None,
            Self::Queued => Some(Cow::Borrowed("Queued")),
            Self::Downloading => Some(Cow::Borrowed("Downloading")),
            Self::Launching(loader) => Some(Cow::Owned(format!("Launching {}", loader.name()))),
            Self::Installing(loader) => Some(Cow::Owned(format!("Installing {}", loader.name()))),
        }
    }
}

/// Progress reported by a running test job.
pub enum TestJobProgress {
    Download(ProgressBar<DownloadProgress>),
    Generic(ProgressBar<GenericProgress>),
}

impl TestJobProgress {
    pub fn tick(&mut self) {
        match self {
            Self::Download(bar) => {
                bar.tick();
            }
            Self::Generic(bar) => {
                bar.tick();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestSuiteTab {
    #[default]
    All,
    Selected,
    Fails,
    Jobs,
}

impl TestSuiteTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Selected, Self::Fails, Self::Jobs];
}

impl std::fmt::Display for TestSuiteTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TestSuiteTab::All => "All",
            TestSuiteTab::Selected => "Selected",
            TestSuiteTab::Fails => "Fails",
            TestSuiteTab::Jobs => "Jobs",
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TestModal {
    Filters,
    Info,
}

bitflags::bitflags! {
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
    pub struct TestLoaders: u8 {
        const VANILLA = 1;
        const FORGE = 1 << 1;
        const NEOFORGE = 1 << 2;
        const FABRIC = 1 << 3;
        const QUILT = 1 << 4;
    }
}

impl TestLoaders {
    /// Display order of the loaders.
    pub const ALL_LOADERS: [TestLoaders; 5] = [
        Self::VANILLA,
        Self::FABRIC,
        Self::QUILT,
        Self::FORGE,
        Self::NEOFORGE,
    ];

    pub fn short_name(self) -> &'static str {
        match self {
            Self::VANILLA => "Va",
            Self::FABRIC => "Fa",
            Self::FORGE => "Fo",
            Self::NEOFORGE => "Ne",
            Self::QUILT => "Qu",
            _ => "??",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::VANILLA => "Vanilla",
            Self::FABRIC => "Fabric",
            Self::FORGE => "Forge",
            Self::NEOFORGE => "NeoForge",
            Self::QUILT => "Quilt",
            _ => "Unknown",
        }
    }

    pub fn from_display_name(name: &str) -> Option<Self> {
        Self::ALL_LOADERS.into_iter().find(|n| n.name() == name)
    }

    pub fn to_loader(self) -> Loader {
        match self {
            Self::VANILLA => Loader::Vanilla,
            Self::FABRIC => Loader::Fabric,
            Self::FORGE => Loader::Forge,
            Self::NEOFORGE => Loader::NeoForge,
            Self::QUILT => Loader::Quilt,
            _ => Loader::Vanilla,
        }
    }
}

pub struct TestState {
    pub selected: bool,
    pub kind: ListEntryKind,
    /// Per-loader results. Missing entries are [`TestResult::NotLaunched`].
    pub results: HashMap<TestLoaders, TestResult>,
    /// Failure details per loader.
    pub fails: HashMap<TestLoaders, TestFail>,
    pub status: TestStatus,
    /// Last failure, or a version-level failure (e.g. downloading).
    pub error: Option<TestFail>,
}

impl TestState {
    pub fn result(&self, loader: TestLoaders) -> TestResult {
        self.results.get(&loader).copied().unwrap_or_default()
    }

    pub fn has_failed(&self) -> bool {
        self.error.is_some() || self.results.values().any(|&r| r == TestResult::Failed)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestResult {
    #[default]
    NotLaunched,
    Success,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestFail {
    /// Which part failed, e.g. "Fabric launch" or "Download".
    pub part: String,
    pub message: String,
    pub log: String,
}

impl TestFail {
    pub fn new(part: impl Into<String>, message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            part: part.into(),
            log: message.clone(),
            message,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct TestRecord {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub success: Vec<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fails: HashMap<String, TestFail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<TestFail>,
}

const FAIL_LOG_LINES: usize = 50;

fn truncate_fail(mut fail: TestFail) -> TestFail {
    fail.log = truncate_log(&fail.log);
    fail
}

fn truncate_log(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    if lines.len() <= FAIL_LOG_LINES * 2 {
        return log.to_owned();
    }
    let mut out = lines[..FAIL_LOG_LINES].join("\n");
    out.push_str("\n...\n");
    out.push_str(&lines[lines.len() - FAIL_LOG_LINES..].join("\n"));
    out
}
