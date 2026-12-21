use std::{collections::HashSet, path::PathBuf};
use ql_core::{Instance, json::VersionDetails};
use serde::Serialize;
use serde_json::{Map, Value};
use ql_mod_manager::store::{
    ModId, ModIndex,
};
use crate::export::{Hashes, ModpackExportError,
                    create_override_mods_full_path,
                    hash_file,
                    overrides_fn,
                    package_format_1_modpack,
};

#[derive(Serialize)]
pub struct ModrinthModpackManifest {
    #[serde(rename = "formatVersion")]
    format_version: u8,
    game: String,
    #[serde(rename = "versionId")]
    version_id: String,
    name: String,
    #[serde(rename = "summary")]
    description: String,
    files: Vec<ModrinthFileEntry>,
    dependencies: Value,
}

#[derive(Serialize)]
pub struct ModrinthFileEntry {
    path: String,
    hashes: Hashes,
    downloads: Vec<String>,
    #[serde(rename = "fileSize")]
    file_size: u64,
}

pub async fn export_modrinth_modpack(
    modpack_path: String,
    modpack_name: String,
    modpack_version: String,
    modpack_description: String,
    mod_ids: HashSet<ModId>,
    overrides: Vec<String>, // MUST BE FULL PATH!!
    instance: Instance,
    file_name: Option<String>,
    ) -> Result<(), ModpackExportError> {
    let index = ModIndex::load(&instance).await?;

    let mut urls: Vec<String> = Vec::new();
    let mut filenames: Vec<String> = Vec::new();
    let mut override_filenames: Vec<String> = Vec::new();

    for id in &mod_ids {
        let is_modrinth = matches!(id, ModId::Modrinth(_));

        let Some(config) = index.mods.get(id) else {
            continue;
        };
        let Some(primary_file) = config
            .files
            .iter()
            .find(|file| file.primary)
            .or_else(|| config.files.first())
        else {
            continue;
        };

        if is_modrinth {
            urls.push(primary_file.url.clone());
            filenames.push(primary_file.filename.clone());
        } else {
            override_filenames.push(primary_file.filename.clone());
        }
    }

    let details = VersionDetails::load(&instance).await?;
    let minecraft_version = details.get_id();
    let config = ql_core::InstanceConfigJson::read(&instance).await?;
    let loader_id = match config.mod_type.to_modrinth_str() {
        // Modrinth only supports these for modpacks
        "fabric" => "fabric-loader",
        "quilt" => "quilt-loader",
        "forge" => "forge",
        "neoforge" => "neoforge",
        other => return Err(ModpackExportError::UnsupportedLoader(other.to_string())),
    };
    let loader_version = config
        .mod_type_info
        .and_then(|info| info.version)
        .ok_or(ModpackExportError::MissingLoaderVersionInfo)?;
    let mods_folder_path = instance.get_dot_minecraft_path().join("mods");
    let override_mods_full_path_string: Vec<String> =
        create_override_mods_full_path(override_filenames, &mods_folder_path);

    let full_path: Vec<PathBuf> = filenames
        .iter()
        .map(|rel_path| mods_folder_path.join(rel_path))
        .collect();

    let mut sha1s = Vec::new();
    let mut sha512s = Vec::new();
    let mut file_sizes = Vec::new();

    for path in &full_path {
        let hashes = hash_file(path).await?;
        sha1s.push(hashes.sha1);
        sha512s.push(hashes.sha512);
        file_sizes.push(hashes.file_size);
    }

    let json_data = create_modrinth_index_json(
        1,
        modpack_name.clone(),
        modpack_version,
        modpack_description,
        loader_id.to_string(),
        loader_version,
        minecraft_version.to_string(),
        filenames
            .iter()
            .map(|name| format!("mods/{}", name))
            .collect::<Vec<String>>(),
        sha1s,
        sha512s,
        urls,
        file_sizes,
    )?;

    let zip_path = PathBuf::from(&modpack_path)
        .join(file_name.unwrap_or(format!("{}.mrpack", modpack_name)))
        .to_string_lossy()
        .to_string();

    let overrides: Vec<(String, String)> =
        overrides_fn(override_mods_full_path_string, overrides, instance);

    package_format_1_modpack("modrinth.index.json".to_string(), json_data, zip_path, overrides)
        .await?;

    Ok(())
}

fn create_modrinth_index_json(
    format_version: u8,
    name: String,
    version_id: String,
    description: String,
    loader_id: String,
    loader_version: String,
    minecraft_version: String,
    paths: Vec<String>,
    sha1: Vec<String>,
    sha512: Vec<String>,
    links: Vec<String>,
    file_size: Vec<u64>,
) -> Result<String, serde_json::Error> {
    let mut dependencies = Map::new();
    dependencies.insert("minecraft".to_string(), Value::String(minecraft_version));
    dependencies.insert(loader_id.to_string(), Value::String(loader_version));

    let sha1: Vec<&str> = sha1.iter().map(|s| s.as_str()).collect();
    let sha512: Vec<&str> = sha512.iter().map(|s| s.as_str()).collect();

    let files: Vec<ModrinthFileEntry> = paths
        .iter()
        .zip(&sha1)
        .zip(&sha512)
        .zip(&links)
        .zip(&file_size)
        .map(
            |((((path, sha1), sha512), download), &file_size)| ModrinthFileEntry {
                path: path.to_string(),
                hashes: Hashes {
                    sha1: sha1.to_string(),
                    sha512: sha512.to_string(),
                },
                downloads: vec![download.to_string()],
                file_size,
            },
        )
        .collect();

    let manifest = ModrinthModpackManifest {
        format_version,
        game: "minecraft".to_string(),
        version_id,
        name,
        description,
        files,
        dependencies: Value::Object(dependencies),
    };

    let json_data = serde_json::to_string_pretty(&manifest)?;

    Ok(json_data)
}