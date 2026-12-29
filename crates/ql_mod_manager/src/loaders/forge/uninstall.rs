use std::path::Path;

use ql_core::{
    Instance, InstanceKind, IntoIoError, IntoStringError, Loader, err, find_forge_shim_file,
    json::InstanceConfigJson,
};

use crate::loaders::{self, change_instance_type};

use super::error::ForgeInstallError;

pub async fn uninstall(instance: Instance) -> Result<(), String> {
    let instance_dir = instance.get_instance_path();
    match instance.kind {
        InstanceKind::Client => uninstall_client(&instance_dir, instance).await,
        InstanceKind::Server => uninstall_server(&instance_dir).await.strerr(),
    }
}

async fn uninstall_client(instance_dir: &Path, instance: Instance) -> Result<(), String> {
    let forge_dir = instance_dir.join("forge");
    if forge_dir.is_dir()
        && let Err(err) = tokio::fs::remove_dir_all(&forge_dir)
            .await
            .path(forge_dir)
            .strerr()
    {
        err!("While uninstalling forge: {err}");
    }

    let mut config = InstanceConfigJson::read_from_dir(instance_dir)
        .await
        .strerr()?;
    if let Some(jar) = config
        .mod_type_info
        .as_ref()
        .and_then(|n| n.optifine_jar.as_deref())
        .map(str::to_owned)
    {
        let installer_path = instance_dir.join(".minecraft/mods").join(&jar);
        if tokio::fs::try_exists(&installer_path)
            .await
            .path(&installer_path)
            .strerr()?
        {
            loaders::optifine::install(instance, installer_path.clone(), None, None, None)
                .await
                .strerr()?;
            tokio::fs::remove_file(&installer_path)
                .await
                .path(&installer_path)
                .strerr()?;

            let mut updated_config = InstanceConfigJson::read_from_dir(instance_dir)
                .await
                .strerr()?;
            let has_stale_optifine_jar = updated_config
                .mod_type_info
                .as_ref()
                .is_some_and(|n| n.optifine_jar.is_some());

            if updated_config.mod_type != Loader::OptiFine || has_stale_optifine_jar {
                updated_config.mod_type = Loader::OptiFine;
                if has_stale_optifine_jar {
                    updated_config.mod_type_info = None;
                }
                updated_config.save_to_dir(instance_dir).await.strerr()?;
            }
            return Ok(());
        }
    }

    config.mod_type = Loader::Vanilla;
    config.mod_type_info = None;
    config.save_to_dir(instance_dir).await.strerr()?;

    Ok(())
}

async fn uninstall_server(instance_dir: &Path) -> Result<(), ForgeInstallError> {
    change_instance_type(instance_dir, Loader::Vanilla, None).await?;

    if let Some(forge_shim_file) = find_forge_shim_file(instance_dir).await {
        tokio::fs::remove_file(&forge_shim_file)
            .await
            .path(forge_shim_file)?;
    }

    let libraries_dir = instance_dir.join("libraries");
    if libraries_dir.is_dir() {
        tokio::fs::remove_dir_all(&libraries_dir)
            .await
            .path(libraries_dir)?;
    }
    let forge_dir = instance_dir.join("forge");
    if forge_dir.is_dir() {
        tokio::fs::remove_dir_all(&forge_dir)
            .await
            .path(forge_dir)?;
    }

    delete_file(&instance_dir.join("run.sh")).await?;
    delete_file(&instance_dir.join("run.bat")).await?;
    delete_file(&instance_dir.join("user_jvm_args.txt")).await?;
    delete_file(&instance_dir.join("README.txt")).await?;

    Ok(())
}

async fn delete_file(file: &Path) -> Result<(), ForgeInstallError> {
    if file.is_file() {
        tokio::fs::remove_file(&file).await.path(file)?;
    }
    Ok(())
}
