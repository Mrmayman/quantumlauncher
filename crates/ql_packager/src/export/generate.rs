use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Write},
    path::PathBuf,
    sync::Arc,
};

use ql_core::{
    Instance, IntoIoError, IntoJsonError, LAUNCHER_VERSION_NAME, err, info, json::VersionDetails,
};
use zip::ZipWriter;

use ql_mod_manager::{
    presets::{ExtraMeta, OVERRIDES_NAME, PresetJson, get_instance_type},
    store::{ModConfig, ModError, ModId, ModIndex, SelectedMod},
};

/// Generates a `.qmp` preset from instance mods.
///
/// Packages `.minecraft/mods` and optionally `.minecraft/config` into a preset.
///
/// # Arguments
/// - `instance`: target instance
/// - `selected_mods`: mods to include (if empty, no mods will be included!)
/// - `include_config`: whether to include `config/` directory
///
/// Returns bytes of the generated `.qmp` file.
pub async fn generate(
    instance: Instance,
    selected_mods: HashSet<SelectedMod>,
    dotmc_files: Vec<String>,
    metadata: Option<ExtraMeta>,
) -> Result<Vec<u8>, ModError> {
    let opts = zip::write::FileOptions::<()>::default();

    let dotmc_dir = instance.get_dot_minecraft_path();
    let mods_dir = dotmc_dir.join("mods");

    let minecraft_version = get_minecraft_version(&instance).await?;
    let instance_type = get_instance_type(&instance).await?;

    let index = ModIndex::load(&instance).await?;

    let mut entries_downloaded = HashMap::new();
    let mut entries_local: Vec<(String, Vec<u8>)> = Vec::new();

    for entry in selected_mods {
        match entry {
            SelectedMod::Downloaded { id, .. } => {
                add_downloaded_mod_to_entries(&mut entries_downloaded, &index, &id);
            }
            SelectedMod::Local { file_name } => {
                if is_already_covered(&index, &file_name) {
                    continue;
                }

                let entry = mods_dir.join(&file_name);
                let mod_bytes = tokio::fs::read(&entry).await.path(&entry)?;
                entries_local.push((file_name.clone(), mod_bytes));
            }
        }
    }

    let json = PresetJson {
        is_server: Some(instance.is_server()),
        instance_name: Some(instance.name),
        instance_type,
        launcher_version: LAUNCHER_VERSION_NAME.to_owned(),
        minecraft_version,
        entries_downloaded,
        entries_local: entries_local.iter().map(|(n, _)| n).cloned().collect(),
        metadata,
    };

    let file: Vec<u8> = Vec::new();
    let mut zip = ZipWriter::new(Cursor::new(file));

    for (name, bytes) in entries_local {
        zip.start_file(&name, opts)?;
        zip.write_all(&bytes)
            .map_err(|n| ModError::ZipIoError(n, name.clone()))?;
    }

    zip_add_dotmc_files(dotmc_files, dotmc_dir, &mut zip).await?;

    zip.start_file("index.json", opts)?;
    zip.write_all(&serde_json::to_vec(&json).json_to()?)
        .map_err(|n| ModError::ZipIoError(n, "index.json".to_owned()))?;

    let file = zip.finish()?.get_ref().clone();
    info!("Built mod preset! Size: {} bytes", file.len());

    Ok(file)
}

/// Adds each selected `.minecraft`-relative file under `overrides/` in the archive.
async fn zip_add_dotmc_files(
    dotmc_files: Vec<String>,
    dotmc_dir: PathBuf,
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
) -> Result<(), ModError> {
    let opts = zip::write::FileOptions::<()>::default();

    zip.add_directory(OVERRIDES_NAME, opts)
        .map_err(ModError::Zip)?;

    for rel in dotmc_files {
        let path = dotmc_dir.join(&rel);
        zip.start_file(&format!("{OVERRIDES_NAME}/{rel}"), opts)?;
        let bytes = tokio::fs::read(&path).await.path(&path)?;
        zip.write_all(&bytes)
            .map_err(|n| ModError::ZipIoError(n, rel))?;
    }

    Ok(())
}

async fn get_minecraft_version(instance_name: &Instance) -> Result<Arc<str>, ModError> {
    let version_json = VersionDetails::load(instance_name).await?;
    let minecraft_version = version_json.get_id().into();
    Ok(minecraft_version)
}

fn add_downloaded_mod_to_entries(
    entries_modrinth: &mut HashMap<ModId, ModConfig>,
    index: &ModIndex,
    id: &ModId,
) {
    let Some(config) = index.mods.get(id) else {
        err!("Could not find id {id:?} in index!");
        return;
    };

    entries_modrinth.insert(id.clone(), config.clone());

    for dep in &config.dependencies {
        add_downloaded_mod_to_entries(entries_modrinth, index, dep);
    }
}

fn is_already_covered(index: &ModIndex, mod_name: &String) -> bool {
    for config in index.mods.values() {
        if config.files.iter().any(|n| n.filename == *mod_name) {
            return true;
        }
    }
    false
}


