use std::{
    collections::HashSet,
    fs::Metadata,
    path::{Path, PathBuf},
};

use fs::DirEntry;
use tokio::fs;

use crate::{
    InstanceKind, IntoIoError, IntoJsonError, IoError, JsonFileError, LAUNCHER_CACHE_DIR,
    LAUNCHER_DIR,
    file_utils::exists,
    info,
    json::{AssetIndex, FabricJSON, VersionDetails},
    pt,
};

const SIZE_LIMIT_BYTES: u64 = 100 * 1024 * 1024; // 100 MB

/// Cleans the contents of a directory (by last modified)
/// if it's larger than 100 MB.
///
/// # Arguments
/// - `dir`: An absolute path.
///
/// # Errors
/// Returns an error if:
/// - `dir` is invalid or cannot be created/accessed
/// - `dir` points to a non-directory path
/// - the user lacks permissions to create, scan, or delete entries in `dir`
pub async fn dir(dir: PathBuf) -> Result<(), IoError> {
    if dir == LAUNCHER_DIR.to_path_buf() {
        return Ok(());
    }
    if !exists(&dir).await {
        fs::create_dir_all(&dir).await.path(dir)?;
        return Ok(());
    }

    let (total_size, mut files) = scan_files_to_delete(&dir).await?;

    if total_size <= SIZE_LIMIT_BYTES {
        return Ok(());
    }

    info!("Cleaning up {dir:?}");
    files.sort_unstable_by_key(|(_, metadata)| file_time(metadata));
    let cleaned_amount = delete_files(total_size, &files).await?;

    pt!(
        "Cleaned {:.1} MB",
        cleaned_amount as f64 / (1024.0 * 1024.0)
    );

    Ok(())
}

fn file_time(metadata: &Metadata) -> std::time::SystemTime {
    // Modification time is a far more reliable "last used" signal than
    // access time. Access-time updates are disabled or delayed on many
    // setups (`noatime`/`relatime` on Linux, NTFS last-access updates off
    // on Windows), and merely reading a log in the launcher would otherwise
    // make it look fresh. Logs are append-only, so mtime tracks the last write.
    metadata
        .modified()
        .or_else(|_| metadata.accessed())
        .or_else(|_| metadata.created())
        .unwrap_or(std::time::SystemTime::now())
}

async fn scan_files_to_delete(dir: &Path) -> Result<(u64, Vec<(DirEntry, Metadata)>), IoError> {
    let mut total_size = 0;
    let mut files: Vec<(DirEntry, Metadata)> = Vec::new();
    let mut read_dir = fs::read_dir(dir).await.dir(dir)?;
    while let Some(entry) = read_dir.next_entry().await.dir(dir)? {
        let metadata = entry.metadata().await.path(entry.path())?;
        if metadata.is_file() {
            total_size += metadata.len();
            files.push((entry, metadata));
        }
    }
    Ok((total_size, files))
}

async fn delete_files(mut total_size: u64, files: &[(DirEntry, Metadata)]) -> Result<u64, IoError> {
    let mut cleaned_amount = 0;
    for (file, metadata) in files {
        let path = file.path();
        fs::remove_file(&path).await.path(path)?;
        let len = metadata.len();
        total_size -= len;
        cleaned_amount += len;

        if total_size <= SIZE_LIMIT_BYTES {
            break;
        }
    }
    Ok(cleaned_amount)
}

/// Clears the cache directory.
///
/// This will completely remove all cache since they are pretty much disposable.
pub async fn clear_cache_dir() -> Result<u64, IoError> {
    let cache_dir = LAUNCHER_CACHE_DIR.to_path_buf();
    if !exists(&cache_dir).await {
        return Ok(0);
    }
    let size = size_of_dir(&cache_dir).await?;
    fs::remove_dir_all(&cache_dir).await.path(&cache_dir)?;
    fs::create_dir_all(&cache_dir).await.path(&cache_dir)?;

    Ok(size)
}

pub async fn size_of_path(p: &Path) -> Result<u64, IoError> {
    let metadata = p.metadata().path(p)?;
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    if metadata.is_symlink() {
        return Ok(0);
    }

    size_of_dir(p).await
}

pub async fn size_of_dir(p: &Path) -> Result<u64, IoError> {
    let mut size = 0;
    let mut entries = fs::read_dir(p).await.path(p)?;

    while let Some(entry) = entries.next_entry().await.path(p)? {
        let p = entry.path();
        let file_type = entry.file_type().await.path(&p)?;
        if file_type.is_dir() {
            size += Box::pin(size_of_dir(&p)).await?;
        } else if file_type.is_file() {
            size += entry.metadata().await.path(p)?.len();
        }
    }

    Ok(size)
}

/// Cleans the assets directory by deleting unused files.
///
/// What this does:
/// - Traverses the JSONs of each instance
/// - Removes unused asset indexes (not referenced by any instance)
/// - Removes unused files (not referenced by asset indexes)
///
/// # Errors
/// - User lacks permissions
/// - File/directory/JSON structure is invalid
pub async fn assets_dir() -> Result<u64, JsonFileError> {
    let assets_dir = LAUNCHER_DIR.join("assets/dir");
    let indexes_dir = assets_dir.join("indexes");

    let indexes = get_used_indexes().await?;
    let hashes = get_used_hashes(&indexes_dir, &indexes).await?;

    let mut cleaned_size = 0;

    let objects_dir = assets_dir.join("objects");
    let mut objects = fs::read_dir(&objects_dir).await.path(&objects_dir)?;
    while let Some(next) = objects.next_entry().await.path(&objects_dir)? {
        let o_dir_path = next.path();
        let mut o_dir = fs::read_dir(&o_dir_path).await.path(&o_dir_path)?;

        let mut dir_is_empty = true;
        while let Some(object) = o_dir.next_entry().await.path(&o_dir_path)? {
            let name = object.file_name().to_string_lossy().to_string();
            if hashes.contains(&name) {
                dir_is_empty = false;
            } else {
                let path = object.path();
                let metadata = object.metadata().await.path(&path)?;
                cleaned_size += metadata.len();

                fs::remove_file(&path).await.path(path)?;
            }
        }

        if dir_is_empty {
            fs::remove_dir_all(&o_dir_path).await.path(&o_dir_path)?;
        }
    }

    Ok(cleaned_size)
}

async fn get_used_hashes(
    indexes_dir: &Path,
    index_files: &[String],
) -> Result<HashSet<String>, JsonFileError> {
    let mut jsons = Vec::new();
    if !fs::try_exists(indexes_dir).await.path(indexes_dir)? {
        fs::create_dir_all(indexes_dir).await.path(indexes_dir)?;
        return Ok(HashSet::new());
    }

    let mut indexes = fs::read_dir(indexes_dir).await.path(indexes_dir)?;
    while let Some(next) = indexes.next_entry().await.path(indexes_dir)? {
        let path = next.path();
        let name = next.file_name();
        if !index_files.iter().any(|n| **n == name) {
            fs::remove_file(&path).await.path(path)?;
            continue;
        }

        let json = fs::read_to_string(&path).await.path(path)?;
        let json: AssetIndex = serde_json::from_str(&json).json(json)?;
        jsons.push(json);
    }

    let hashes: HashSet<String> = jsons
        .into_iter()
        .flat_map(|n| n.objects.into_values().map(|n| n.hash))
        .collect();

    Ok(hashes)
}

async fn get_used_indexes() -> Result<Vec<String>, JsonFileError> {
    let instances_dir = LAUNCHER_DIR.join("instances");
    if !fs::try_exists(&instances_dir).await.path(&instances_dir)? {
        fs::create_dir_all(&instances_dir)
            .await
            .path(instances_dir)?;
        return Ok(Vec::new());
    }
    let mut instances = fs::read_dir(&instances_dir).await.path(&instances_dir)?;

    let mut used_files = Vec::new();

    while let Some(instance) = instances.next_entry().await.path(&instances_dir)? {
        let json_path = instance.path().join("details.json");
        if !fs::try_exists(&json_path).await.path(&json_path)? {
            continue;
        }
        let Ok(json) = fs::read_to_string(&json_path).await else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<VersionDetails>(&json) else {
            continue;
        };
        used_files.push(format!("{}.json", json.assetIndex.id));
    }

    Ok(used_files)
}

/// Cleans the launcher-wide libraries directory by deleting library files
/// that are not used by any instance.
///
/// Libraries referenced by an existing client or server instance are never
/// deleted, so launching an instance won't have to redownload them.
///
/// # Returns
/// The number of bytes freed.
///
/// # Errors
/// - User lacks permissions
/// - File/directory/JSON structure is invalid
pub async fn libraries_dir() -> Result<u64, JsonFileError> {
    let libraries_dir = crate::libraries::get_libraries_dir();
    if !exists(&libraries_dir).await {
        return Ok(0);
    }

    let used = get_used_libraries().await?;
    let cleaned_size = clean_unused_libraries(&libraries_dir, &libraries_dir, &used).await?;

    Ok(cleaned_size)
}

/// Collects the library paths (relative to the libraries directory) that are
/// referenced by any client or server instance.
async fn get_used_libraries() -> Result<HashSet<PathBuf>, JsonFileError> {
    let mut used = HashSet::new();

    for kind in [InstanceKind::Client, InstanceKind::Server] {
        let root = kind.get_root_directory();
        if !exists(&root).await {
            continue;
        }

        let mut instances = fs::read_dir(&root).await.dir(&root)?;
        while let Some(instance) = instances.next_entry().await.dir(&root)? {
            let instance_dir = instance.path();
            if !instance.file_type().await.path(&instance_dir)?.is_dir() {
                continue;
            }

            // Vanilla libraries are listed in details.json.
            let details_path = instance_dir.join("details.json");
            if let Ok(json) = fs::read_to_string(&details_path).await
                && let Ok(mut details) = serde_json::from_str::<VersionDetails>(&json)
            {
                // Include libraries that aren't in the JSON but get added at launch
                details.fix();
                for library in &details.libraries {
                    if let Some(artifact) = library.get_artifact() {
                        used.insert(PathBuf::from(artifact.get_path()));
                    }
                }
            }

            // Fabric libraries are listed in fabric.json.
            let fabric_path = instance_dir.join("fabric.json");
            if let Ok(json) = fs::read_to_string(&fabric_path).await
                && let Ok(fabric) = serde_json::from_str::<FabricJSON>(&json)
            {
                for library in &fabric.libraries {
                    used.insert(PathBuf::from(library.get_path()));
                }
            }
        }
    }

    Ok(used)
}

/// Recursively deletes library files that are not in `used`, then removes any
/// directories that became empty. Returns the number of bytes freed.
async fn clean_unused_libraries(
    root: &Path,
    dir: &Path,
    used: &HashSet<PathBuf>,
) -> Result<u64, IoError> {
    let mut cleaned_size = 0;
    let mut entries = fs::read_dir(dir).await.dir(dir)?;

    while let Some(entry) = entries.next_entry().await.dir(dir)? {
        let path = entry.path();
        let file_type = entry.file_type().await.path(&path)?;

        if file_type.is_dir() {
            cleaned_size += Box::pin(clean_unused_libraries(root, &path, used)).await?;
            if is_dir_empty(&path).await? {
                fs::remove_dir(&path).await.path(&path)?;
            }
        } else if file_type.is_file() {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            if !used.contains(relative) {
                let metadata = entry.metadata().await.path(&path)?;
                fs::remove_file(&path).await.path(&path)?;
                cleaned_size += metadata.len();
            }
        }
    }

    Ok(cleaned_size)
}

async fn is_dir_empty(dir: &Path) -> Result<bool, IoError> {
    let mut entries = fs::read_dir(dir).await.dir(dir)?;
    Ok(entries.next_entry().await.dir(dir)?.is_none())
}

/// Runs all non-destructive cleanups: unused assets, unused libraries, old
/// logs and the download cache.
///
/// Individual failures are logged and skipped, so one cleanup can't prevent
/// the others from running.
///
/// # Returns
/// The total number of bytes freed.
pub async fn all() -> u64 {
    let mut cleaned = 0;

    match assets_dir().await {
        Ok(n) => cleaned += n,
        Err(err) => crate::err!("While cleaning assets: {err}"),
    }
    match libraries_dir().await {
        Ok(n) => cleaned += n,
        Err(err) => crate::err!("While cleaning libraries: {err}"),
    }
    if let Err(err) = dir(LAUNCHER_DIR.join("logs")).await {
        crate::err!("While cleaning logs: {err}");
    }
    match clear_cache_dir().await {
        Ok(n) => cleaned += n,
        Err(err) => crate::err!("While cleaning cache: {err}"),
    }

    cleaned
}
