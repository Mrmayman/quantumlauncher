use super::{
    cli::{Cli, TestLoader},
    model::{Selection, VersionPlan},
};
use ql_core::json::{
    Manifest, V_1_12_2, V_1_20_2, forge::ForgeVersionsJson, manifest::ManifestVersion,
};
use std::collections::{HashMap, HashSet};

pub async fn select_versions(cli: &Cli, loaders: &[TestLoader]) -> Result<Selection, String> {
    let manifest = Manifest::download().await.map_err(|err| err.to_string())?;

    let mut versions = if let Some(specific) = &cli.specific {
        let version = manifest
            .find_name(specific)
            .cloned()
            .ok_or_else(|| format!("version not found in manifest: {specific}"))?;
        vec![version]
    } else {
        let last_lwjgl2 =
            chrono::DateTime::parse_from_rfc3339(V_1_12_2).expect("statically known to be valid");

        manifest
            .versions
            .into_iter()
            .filter(|version| !version.id.ends_with("-lwjgl3"))
            .filter(|version| {
                let is_lwjgl3 = version.releaseTime > last_lwjgl2;
                if cli.only_lwjgl2 {
                    !is_lwjgl3
                } else if cli.only_lwjgl3 {
                    is_lwjgl3
                } else {
                    true
                }
            })
            .collect()
    };

    let supported = supported_versions(loaders, &versions).await?;

    // A specific version is always tested, but unsupported loaders are skipped later.
    if cli.specific.is_none() && !loaders.is_empty() {
        versions.retain(|version| {
            loaders
                .iter()
                .any(|loader| supported[loader].contains(&version.id))
        });
    }

    let versions = if cli.specific.is_some() {
        versions
    } else {
        versions
            .into_iter()
            .skip(cli.offset.unwrap_or(0))
            .take(cli.limit.unwrap_or(usize::MAX))
            .collect()
    };

    Ok(Selection {
        versions,
        supported,
    })
}

async fn supported_versions(
    loaders: &[TestLoader],
    versions: &[ManifestVersion],
) -> Result<HashMap<TestLoader, HashSet<String>>, String> {
    let mut supported = HashMap::new();
    for &loader in loaders {
        let ids = match loader {
            TestLoader::Fabric | TestLoader::Quilt => {
                versions.iter().map(|version| version.id.clone()).collect()
            }
            TestLoader::Forge => forge_supported_versions(versions).await?,
            TestLoader::NeoForge => neoforge_supported_versions(versions).await?,
        };
        supported.insert(loader, ids);
    }
    Ok(supported)
}

async fn forge_supported_versions(versions: &[ManifestVersion]) -> Result<HashSet<String>, String> {
    let json = ForgeVersionsJson::download()
        .await
        .map_err(|err| format!("failed to download Forge versions: {err}"))?;

    let promoted: HashSet<&str> = json
        .promos
        .keys()
        .filter_map(|key| {
            key.strip_suffix("-latest")
                .or_else(|| key.strip_suffix("-recommended"))
        })
        .collect();

    Ok(versions
        .iter()
        .filter(|version| promoted.contains(version.id.as_str()))
        .map(|version| version.id.clone())
        .collect())
}

async fn neoforge_supported_versions(
    versions: &[ManifestVersion],
) -> Result<HashSet<String>, String> {
    let v1_20_2 =
        chrono::DateTime::parse_from_rfc3339(V_1_20_2).expect("statically known to be valid");

    let candidates: Vec<String> = versions
        .iter()
        .filter(|version| version.releaseTime >= v1_20_2)
        .map(|version| version.id.clone())
        .collect();

    let supported = ql_mod_manager::loaders::neoforge::supported_minecraft_versions(&candidates)
        .await
        .map_err(|err| format!("failed to download NeoForge versions: {err}"))?;

    Ok(supported.into_iter().collect())
}

pub fn build_plans(selection: Selection, loaders: &[TestLoader]) -> Vec<VersionPlan> {
    let Selection {
        versions,
        supported,
    } = selection;
    versions
        .into_iter()
        .map(|version| {
            let loaders = loaders
                .iter()
                .copied()
                .filter(|loader| supported[loader].contains(&version.id))
                .collect();
            VersionPlan {
                name: ql_core::sanitize_instance_name(version.id.clone()),
                version_id: version.id,
                loaders,
            }
        })
        .collect()
}
