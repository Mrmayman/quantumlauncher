use std::sync::mpsc::Sender;

use ql_core::{DownloadProgress, Instance, ListEntry, sanitize_instance_name};

mod launch;
mod loader;
mod search;

pub use launch::launch_test_instance;
pub use loader::install_test_loader;
pub use search::cleanup;

pub async fn create_test_instance(
    version: String,
    progress: Option<Sender<DownloadProgress>>,
) -> Result<(), String> {
    let instance_name = sanitize_instance_name(version.clone());
    let path = Instance::client(&instance_name).get_instance_path();
    _ = tokio::fs::remove_dir_all(&path).await;

    ql_instances::create_instance(instance_name, ListEntry::new(version), progress, false)
        .await
        .map(|_| ())
        .map_err(|err| err.to_string())
}
