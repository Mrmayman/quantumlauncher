use std::{collections::HashSet, path::PathBuf};

use ql_core::{Instance, IoError, JsonError, RequestError, file_utils, impl_3_errs_jri};
use ql_mod_manager::loaders::{fabric::FabricInstallError, forge::ForgeInstallError};
use ql_servers::ServerError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use ql_instances::DownloadError;

mod export;
mod import;
mod multimc;

pub use export::{EXCEPTIONS, export_instance};
pub use import::import_instance;

const PKG_ERR_PREFIX: &str = "while importing/exporting instance:\n";
#[derive(Debug, Error)]
pub enum InstancePackageError {
    #[error("{PKG_ERR_PREFIX}can't get filename of path {0:?}")]
    PathFileName(PathBuf),
    #[error("{PKG_ERR_PREFIX}path contains invalid unicode characters:\n{0:?}")]
    PathBufToStr(PathBuf),
    #[error("{PKG_ERR_PREFIX}path doesn't have parent:\n{0:?}")]
    PathBufParent(PathBuf),

    #[error("{PKG_ERR_PREFIX}{0}")]
    Io(#[from] IoError),
    #[error("{PKG_ERR_PREFIX}{0}")]
    Json(#[from] JsonError),
    #[error("{PKG_ERR_PREFIX}{0}")]
    Request(#[from] RequestError),

    #[error("{PKG_ERR_PREFIX}while creating base instance for import:\n{0}")]
    Download(#[from] DownloadError),
    #[error("{PKG_ERR_PREFIX}while creating new base server for import:\n{0}")]
    Server(#[from] ServerError),
    #[error("{PKG_ERR_PREFIX}while installing packaged loader:\n{0}")]
    Loader(String),

    #[error("{PKG_ERR_PREFIX}{0}")]
    Forge(#[from] ForgeInstallError),
    #[error("{PKG_ERR_PREFIX}{0}")]
    Fabric(#[from] FabricInstallError),

    #[error("{PKG_ERR_PREFIX}while dealing with zip:\n{0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("{PKG_ERR_PREFIX}while creating temporary directory:\n{0}")]
    TempDir(std::io::Error),
    #[error("{PKG_ERR_PREFIX}while adding to zip:\n{0}")]
    ZipIo(std::io::Error),
    #[error("{PKG_ERR_PREFIX}while parsing ini file:\n{0}")]
    Ini(#[from] ini::ParseError),
    #[error("{PKG_ERR_PREFIX}in ini file:\nentry {1:?} of section {0:?} is missing!")]
    IniFieldMissing(String, String),
    #[error("{PKG_ERR_PREFIX}invalid instance name: {0:?}")]
    InvalidInstanceName(String),
    #[error("{PKG_ERR_PREFIX}invalid file name: {0:?}")]
    InvalidFileName(String),
    #[error("{PKG_ERR_PREFIX}invalid version: {0:?}")]
    InvalidVersion(String),
}

impl_3_errs_jri!(InstancePackageError, Json, Request, Io);

/// Ensures the instance path stays inside the launcher's instances/servers
/// directory after resolving symlinks.
pub(crate) async fn ensure_instance_path_safe(
    instance: &Instance,
) -> Result<(), InstancePackageError> {
    let root = file_utils::canonicalize_a(instance.kind.get_root_directory()).await;
    let path = file_utils::canonicalize_a(instance.get_instance_path()).await;
    if !path.starts_with(&root) {
        return Err(IoError::DirEscapeAttack.into());
    }

    Ok(())
}

#[derive(Debug, Deserialize, Serialize)]
pub struct InstanceInfo {
    instance_name: String,
    exceptions: HashSet<String>,
    is_server: bool,
}
