use ql_core::json::manifest::ManifestVersion;

use super::{BATCH, cli::TestLoader};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::{mpsc, watch};

pub struct State {
    pub errors: Mutex<Vec<String>>,
    pub stop: watch::Sender<bool>,
    pub ignore_fails: bool,
}

impl State {
    pub fn new(ignore_fails: bool) -> Self {
        let (stop, _) = watch::channel(false);
        Self {
            errors: Mutex::new(Vec::new()),
            stop,
            ignore_fails,
        }
    }

    pub fn stop_receiver(&self) -> watch::Receiver<bool> {
        self.stop.subscribe()
    }

    pub fn add_error(&self, err: String) {
        let mut errors = self.errors.lock().unwrap();
        errors.push(err);
        if !self.ignore_fails && errors.len() > BATCH {
            let _ = self.stop.send(true);
        }
    }
}

/// A version to test, along with the loaders that should be tested on it
/// (after the vanilla baseline).
pub struct VersionPlan {
    pub name: String,
    pub version_id: String,
    pub loaders: Vec<TestLoader>,
}

pub struct Selection {
    pub versions: Vec<ManifestVersion>,
    /// Which versions each selected loader supports.
    pub supported: HashMap<TestLoader, HashSet<String>>,
}

pub struct LaunchJob {
    pub name: String,
    pub loader: Option<TestLoader>,
    pub next: Vec<TestLoader>,
}

impl LaunchJob {
    pub fn label(&self) -> String {
        match self.loader {
            Some(loader) => format!("{} ({loader})", self.name),
            None => format!("{} (vanilla)", self.name),
        }
    }
}

pub enum QueueItem {
    Job(LaunchJob),
    Done,
}

/// Tracks outstanding test chains. Every version is one chain; it moves from
/// vanilla to each loader and completes once the last stage is done.
#[derive(Clone)]
pub struct Queue {
    pub tx: mpsc::UnboundedSender<QueueItem>,
    pub pending: Arc<AtomicUsize>,
}

impl Queue {
    pub fn job(&self, job: LaunchJob) {
        _ = self.tx.send(QueueItem::Job(job));
    }

    pub fn finish(&self) {
        if self.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
            _ = self.tx.send(QueueItem::Done);
        }
    }
}
