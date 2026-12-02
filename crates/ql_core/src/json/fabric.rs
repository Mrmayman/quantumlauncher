use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR};

use serde::Deserialize;

use crate::json::version::{Arguments, Rule};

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
}
