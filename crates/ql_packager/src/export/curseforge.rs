use std::{collections::HashSet, path::PathBuf};

use ql_core::{Instance, Loader, json::VersionDetails};
use serde::Serialize;

use ql_mod_manager::store::{
    ModId, ModIndex,
};
use crate::export::{
    ModpackExportError,
    create_override_mods_full_path,
    overrides_fn,
    package_format_1_modpack
};

#[derive(Serialize)]
struct CurseForgeModpackManifest {
    minecraft: CurseForgeMinecraftConfig,
    #[serde(rename = "manifestType")]
    manifest_type: String,
    #[serde(rename = "manifestVersion")]
    manifest_version: u32,
    name: String,
    version: String,
    author: String,
    files: Vec<CurseForgeFileEntry>,
    overrides: String,
    image: String,
}

#[derive(Serialize)]
struct CurseForgeMinecraftConfig {
    version: String,
    #[serde(rename = "modLoaders")]
    mod_loaders: Vec<CurseForgeModLoader>,
}

#[derive(Serialize)]
struct CurseForgeModLoader {
    id: String,
    primary: bool,
}

#[derive(Serialize)]
struct CurseForgeFileEntry {
    #[serde(rename = "projectID")]
    project_id: u64,
    #[serde(rename = "fileID")]
    file_id: u64,
    required: bool,
}

pub async fn export_curseforge_modpack(
    author: String,
    modpack_name: String,
    modpack_version: String,
    mod_ids: HashSet<ModId>,
    modpack_path: String,
    overrides: Vec<String>, // MUST BE FULL PATH!!
    icon_url: String,
    instance: Instance,
    file_name: Option<String>,
)-> Result<(), ModpackExportError> {
    let index = ModIndex::load(&instance).await?;

    let mut override_filenames: Vec<String> = Vec::new();
    let mut project_ids: Vec<String> = Vec::new();
    let mut file_ids: Vec<u64> = Vec::new();

    for id in &mod_ids {
        let is_curseforge = matches!(id, ModId::Curseforge(_));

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

        if is_curseforge {
            let file_id = file_id_from_url(&primary_file.url).ok_or_else(|| {
                ModpackExportError::InvalidCurseforgeFileUrl(primary_file.url.clone())
            })?;
            project_ids.push(id.get_internal_id().to_string());
            file_ids.push(file_id);
        } else {
            override_filenames.push(primary_file.filename.clone());
        }
    }

    let details = VersionDetails::load(&instance).await?;
    let minecraft_version = details.get_id().to_string();
    let config = ql_core::InstanceConfigJson::read(&instance).await?;
    let loader_id = match config.mod_type {
        Loader::Forge => "forge",
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::Neoforge => "neoforge",
        other => return Err(ModpackExportError::UnsupportedLoader(other.to_string())),
    };
    let loader_version = config
        .mod_type_info
        .and_then(|info| info.version)
        .ok_or(ModpackExportError::MissingLoaderVersionInfo)?;
    let loader = loader_id.to_string() + "-" + loader_version.as_str();

    let mods_folder_path = instance.get_dot_minecraft_path().join("mods");
    let override_mods_full_path_string: Vec<String> =
        create_override_mods_full_path(override_filenames, &mods_folder_path);

    let zip_path = PathBuf::from(&modpack_path)
        .join(file_name.unwrap_or(format!("{}.zip", modpack_name)))
        .to_string_lossy()
        .to_string();

    let overrides: Vec<(String, String)> =
        overrides_fn(override_mods_full_path_string, overrides, instance);

    let json_data = write_curseforge_manifest_json(
        project_ids,
        file_ids,
        author,
        modpack_version,
        modpack_name,
        loader,
        minecraft_version,
        icon_url,
    )
    ?;

    package_format_1_modpack("manifest.json".to_string(), json_data, zip_path, overrides)
        .await
        ?;

    Ok(())
}

fn write_curseforge_manifest_json(
    mod_id: Vec<String>,
    file_id: Vec<u64>,
    author: String,
    modpack_version: String,
    name: String,
    loader_id: String,
    version: String,
    image: String,
) -> Result<String, ModpackExportError> {
    let primary = true;

    let files: Vec<CurseForgeFileEntry> = mod_id
        .into_iter()
        .zip(file_id)
        .map(|(proj_str, file_id)| {
            Ok(CurseForgeFileEntry {
                project_id: proj_str
                    .parse::<u64>()
                    .map_err(|_| ModpackExportError::InvalidProjectId(proj_str))?,
                file_id,
                required: true,
            })
        })
        .collect::<Result<Vec<_>, ModpackExportError>>()?;

    let manifest = CurseForgeModpackManifest {
        minecraft: CurseForgeMinecraftConfig {
            version,
            mod_loaders: vec![CurseForgeModLoader {
                id: loader_id,
                primary,
            }],
        },
        manifest_type: "minecraftModpack".to_string(),
        manifest_version: 1,
        name,
        version: modpack_version,
        author,
        files,
        overrides: "overrides".to_string(),
        image,
    };

    let manifest_json = serde_json::to_string_pretty(&manifest)?;

    Ok(manifest_json)
}

fn file_id_from_url(url: &str) -> Option<u64> {
    let path = url.split_once("forgecdn.net/files/")?.1;
    let (id, rest) = path.split_once('/')?;
    let (sub_id, _) = rest.split_once('/')?;
    Some(id.parse::<u64>().ok()? * 1000 + sub_id.parse::<u64>().ok()?)
}
