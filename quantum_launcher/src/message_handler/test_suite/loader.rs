use std::sync::{Arc, mpsc::Sender};

use ql_core::{
    GenericProgress, Instance, IntoStringError, json::InstanceConfigJson, sanitize_instance_name,
};
use ql_mod_manager::loaders::{LoaderInstallResult, install_specified_loader, uninstall_loader};

use crate::state::TestLoaders;

pub async fn install_test_loader(
    version: String,
    loader: TestLoaders,
    progress: Option<Arc<Sender<GenericProgress>>>,
) -> Result<(), String> {
    let instance_name = sanitize_instance_name(version);
    let instance = Instance::client(&instance_name);

    let config = InstanceConfigJson::read(&instance).await.strerr()?;
    if !config.mod_type.is_vanilla() {
        uninstall_loader(instance.clone()).await?;
    }

    match install_specified_loader(instance, loader.to_loader(), progress, None).await? {
        LoaderInstallResult::Ok => Ok(()),
        result => Err(format!("unsupported loader install: {result:?}")),
    }
}
