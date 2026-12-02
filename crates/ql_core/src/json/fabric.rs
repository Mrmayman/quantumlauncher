use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path};

use serde::Deserialize;

use crate::{
    DownloadFileError,
    json::{
        V_1_12_2, VersionDetails,
        version::{Arguments, Rule},
    },
};

#[derive(Deserialize, Debug)]
#[allow(non_snake_case)]
pub struct FabricJSON {
    pub mainClassServer: Option<String>,
    pub mainClass: String,
    pub arguments: Option<Arguments>,
    pub libraries: Vec<Library>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    pub url: Option<String>,
    pub rules: Option<Vec<Rule>>,
}

impl Library {
    /// QuantumLauncher 0.5.1 and below stored fabric libraries in incorrect locations.
    ///
    /// It still worked then, but is ugly and confusing so we've switched to the new convention
    /// matching other launchers. ([`Library::get_path`]).
    ///
    /// This function exists only for migration.
    pub fn get_old_path(&self) -> String {
        let parts: Vec<&str> = self.name.split(':').collect();
        format!(
            "{}{MAIN_SEPARATOR}{one}{MAIN_SEPARATOR}{two}{MAIN_SEPARATOR}{one}-{two}{MAIN_SEPARATOR}{}.jar",
            parts[0].replace('.', MAIN_SEPARATOR_STR),
            parts[0].replace(' ', "_"),
            one = parts[1],
            two = parts[2],
        )
    }

    #[must_use]
    pub fn get_path_dir(&self) -> String {
        let parts: Vec<&str> = self.name.split(':').collect();
        format!(
            "{}{MAIN_SEPARATOR}{one}{MAIN_SEPARATOR}{two}",
            parts[0].replace('.', MAIN_SEPARATOR_STR),
            one = parts[1],
            two = parts[2],
        )
    }

    #[must_use]
    pub fn get_path(&self) -> String {
        let parts: Vec<&str> = self.name.split(':').collect();
        format!(
            "{}{MAIN_SEPARATOR}{one}{MAIN_SEPARATOR}{two}{MAIN_SEPARATOR}{one}-{two}.jar",
            parts[0].replace('.', MAIN_SEPARATOR_STR),
            one = parts[1],
            two = parts[2],
        )
    }

    #[must_use]
    pub fn get_url(&self) -> Option<String> {
        let parts: Vec<&str> = self.name.split(':').collect();
        self.url.as_deref().map(|url| {
            format!(
                "{url}{}/{p1}/{p2}/{p1}-{p2}.jar",
                parts[0].replace('.', "/"),
                p1 = parts[1],
                p2 = parts[2],
            )
        })
    }

    #[must_use]
    pub fn is_allowed(&self) -> bool {
        crate::json::version::Library {
            downloads: None,
            extract: None,
            name: Some(self.name.clone()),
            rules: self.rules.clone(),
            natives: None,
            url: self.url.clone(),
        }
        .is_allowed()
    }

    #[must_use]
    pub fn is_lwjgl2(&self) -> bool {
        self.name.contains("org.lwjgl.lwjgl:") && self.name.contains(":2.")
    }

    pub async fn download(
        &self,
        libraries_dir: &Path,
        details: &VersionDetails,
    ) -> Result<(), DownloadFileError> {
        if !self.is_allowed() || (self.is_lwjgl2() && details.is_before_or_eq(V_1_12_2)) {
            return Ok(());
        }
        let Some(url) = self.get_url() else {
            return Ok(());
        };
        let path = libraries_dir.join(self.get_path());
        crate::libraries::redownload_library_file(&url, &path).await?;
        Ok(())
    }
}
