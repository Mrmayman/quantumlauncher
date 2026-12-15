use crate::config::discord_rpc::RpcConfig;
use crate::config::sidebar::{SidebarConfig, SidebarNode, SidebarNodeKind};
use crate::state::GraphicsBackend;
use crate::stylesheet::styles::{LauncherTheme, LauncherThemeColor, LauncherThemeLightness};
use crate::{WINDOW_HEIGHT, WINDOW_WIDTH};
use ql_auth::{AccountData, AccountType};
use ql_core::{
    InstanceKind, IntoIoError, IntoJsonError, JsonFileError, LAUNCHER_DIR, LAUNCHER_VERSION_NAME,
    ListEntryKind, err, json::GlobalSettings,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub mod discord_rpc;
pub mod sidebar;
#[cfg(target_os = "windows")]
pub mod windows_graphics;

pub const SIDEBAR_WIDTH: f32 = 0.33;
const OPACITY: f32 = 0.9;

/// Global launcher configuration stored in
/// `QuantumLauncher/config.json`.
///
/// For more info on the launcher directory see
/// <https://mrmayman.github.io/quantumlauncher#files-location>
///
/// # Why `Option`?
///
/// Many fields are `Option`'s for backwards compatibility.
/// If upgrading from an older version,
/// `serde` will deserialize missing fields as `None`,
/// which is treated as a default value.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LauncherConfig {
    /// The offline username set by the player when playing Minecraft.
    pub username: String,

    #[deprecated(
        since = "0.2.0",
        note = "removed feature, field left here for backwards compatibility"
    )]
    java_installs: Option<Vec<String>>,

    /// UI mode (Light/Dark/Auto) set by the user.
    // Since: v0.3
    #[serde(rename = "theme")]
    pub ui_mode: Option<LauncherThemeLightness>,
    /// UI color theme
    // Since: v0.3
    #[serde(rename = "style")]
    pub ui_theme: Option<LauncherThemeColor>,

    /// The launcher version when you last opened it
    // Since: v0.3
    pub version: Option<String>,

    /// Whether to enable various different caches.
    /// Since: v0.5.2
    #[serde(default = "btrue")]
    pub do_cache: bool,

    /// A list of Minecraft accounts logged into the launcher.
    ///
    /// `String (username) : ConfigAccount { uuid: String, skin: None (unimplemented) }`
    ///
    /// Upon opening the launcher,
    /// `read_refresh_token(username)` (in [`ql_instances::auth`])
    /// is called on each account's key value (username)
    /// to get the refresh token (stored securely on disk).
    // Since: v0.4
    pub accounts: Option<HashMap<String, ConfigAccount>>,
    /// Refers to the entry of the `accounts` map
    /// that's selected in the UI when you open the launcher.
    // Since: v0.4.2
    pub account_selected: Option<String>,

    /// The scale of the UI, i.e. how big everything is.
    ///
    /// - above 1.0: More zoomed in buttons/text/etc.
    ///   Useful for high DPI displays or bad eyesight
    /// - 1.0: default
    /// - 0.0-1.0: Zoomed out, smaller UI elements
    // Since: v0.4
    pub ui_scale: Option<f64>,

    /// Whether to enable antialiasing or not.
    /// Minor improvement in visual quality,
    /// also nudges launcher to use dedicated GPU
    /// for the interface.
    ///
    /// Default: `true`
    // Since: v0.4.2
    #[serde(rename = "antialiasing")]
    pub ui_antialiasing: Option<bool>,
    /// Many launcher window related config options.
    // Since: v0.4.2
    pub window: Option<WindowProperties>,

    /// Settings that apply both on a per-instance basis and with global overrides.
    // Since: v0.4.2
    pub global_settings: Option<GlobalSettings>,
    // Since: v0.5.0
    pub extra_java_args: Option<Vec<String>>,
    // Since: v0.5.0
    pub ui: Option<UiSettings>,
    // Since: v0.5.0
    pub persistent: Option<PersistentSettings>,
    // Since: v0.5.1
    pub sidebar: Option<SidebarConfig>,
    // Since: TBD
    pub launcher_render: Option<GraphicsBackend>,
    // Since: TBD
    pub ignore_backend_qldir: Option<bool>,
    /// Whether to enable automatic Safe Mode on crash.
    // Since: TBD
    pub enable_safe_mode: Option<bool>,
    // Since: TBD
    pub discord_rpc: Option<RpcConfig>,
    /// Time of the last automatic cleanup, in seconds since the Unix epoch.
    // Since: v0.5.2
    last_cleanup: Option<u64>,
    /// Time of last auto-update check result, in seconds since the Unix epoch.
    // Since: v0.5.2
    #[cfg(feature = "auto_update")]
    last_update_check: Option<u64>,

    /// Preserve fields when downgrading
    #[serde(flatten)]
    _extra: HashMap<String, serde_json::Value>,
}

fn btrue() -> bool {
    true
}

impl Default for LauncherConfig {
    fn default() -> Self {
        #[allow(deprecated)]
        Self {
            username: String::new(),
            ui_mode: None,
            ui_theme: None,
            version: Some(LAUNCHER_VERSION_NAME.to_owned()),
            accounts: None,
            ui_scale: None,
            do_cache: true,
            java_installs: Some(Vec::new()),
            ui_antialiasing: Some(true),
            account_selected: None,
            window: None,
            global_settings: None,
            extra_java_args: None,
            ui: None,
            persistent: None,
            sidebar: None,
            launcher_render: None,
            ignore_backend_qldir: None,
            enable_safe_mode: Some(true),
            discord_rpc: None,
            last_cleanup: None,
            _extra: HashMap::new(),
            #[cfg(feature = "auto_update")]
            last_update_check: None,
        }
    }
}

impl LauncherConfig {
    /// Load the launcher configuration.
    ///
    /// # Errors
    /// - if the user doesn't have permission to access launcher directory
    ///
    /// This function is designed to *not* fail fast,
    /// resetting the config if it's nonexistent or corrupted
    /// (with an error log message).
    pub fn load_s() -> Result<Self, JsonFileError> {
        let config_path = LAUNCHER_DIR.join("config.json");
        if !config_path.exists() {
            return LauncherConfig::create(&config_path);
        }

        let mut config = std::fs::read_to_string(&config_path).path(&config_path)?;
        if config.is_empty() {
            for _ in 0..5 {
                config = std::fs::read_to_string(&config_path).path(&config_path)?;
                if !config.is_empty() {
                    break;
                }
            }
        }
        let mut config: Self = match serde_json::from_str(&config) {
            Ok(config) => config,
            Err(err) => {
                err!(
                    "Invalid launcher config! This may be a sign of corruption! Please report if this happens to you.\nError: {err}"
                );
                let old_path = LAUNCHER_DIR.join("config.json.bak");
                _ = std::fs::copy(&config_path, &old_path);
                return LauncherConfig::create(&config_path);
            }
        };
        config.fix();

        Ok(config)
    }

    pub async fn save(&self) -> Result<(), JsonFileError> {
        let config_path = LAUNCHER_DIR.join("config.json");
        let config = serde_json::to_string(&self).json_to()?;

        tokio::fs::write(&config_path, config.as_bytes())
            .await
            .path(config_path)?;
        Ok(())
    }

    /// Resets the Discord Rich Presence configuration to default.
    pub fn reset_presence(&mut self) {
        self.discord_rpc = Some(RpcConfig::default());
    }

    pub fn update_sidebar(&mut self, instances: &[String], kind: InstanceKind) {
        let sidebar = self.sidebar.get_or_insert_with(SidebarConfig::default);

        // Remove nonexistent instances
        sidebar.retain_instances(|node| match &node.kind {
            SidebarNodeKind::Instance(instance_kind) => {
                (*instance_kind == kind && instances.iter().any(|n| n == &*node.name))
                    || (*instance_kind != kind)
            }
            SidebarNodeKind::Folder { .. } => true,
        });
        // Add new instances
        for instance in instances {
            if !sidebar.contains_instance(instance, kind) {
                sidebar.list.push(SidebarNode::new_instance(
                    Arc::from(instance.as_str()),
                    kind,
                ));
            }
        }
    }

    fn create(path: &Path) -> Result<Self, JsonFileError> {
        let mut config = LauncherConfig::default();
        config.fix();
        std::fs::write(path, serde_json::to_string(&config).json_to()?.as_bytes()).path(path)?;
        Ok(config)
    }

    fn fix(&mut self) {
        if self.ui_antialiasing.is_none() {
            self.ui_antialiasing = Some(true);
        }
        if self.enable_safe_mode.is_none() {
            self.enable_safe_mode = Some(true);
        }
        if let (Some(accounts), Some(selected)) = (&self.accounts, &self.account_selected)
            && !accounts.contains_key(selected)
        {
            self.account_selected = None;
        }

        #[allow(deprecated)]
        {
            if self.java_installs.is_none() {
                self.java_installs = Some(Vec::new());
            }
        }

        if let Some(rpc) = &mut self.discord_rpc {
            rpc.fix();
        }
    }

    pub fn c_window_size(&self) -> (f32, f32) {
        let window = self.window.clone().unwrap_or_default();
        let scale = self.ui_scale.unwrap_or(1.0) as f32;
        let window_width = window
            .width
            .filter(|_| window.save_window_size)
            .unwrap_or(WINDOW_WIDTH * scale);
        let window_height = window.height.filter(|_| window.save_window_size).unwrap_or(
            (WINDOW_HEIGHT
                + if self.uses_system_decorations() {
                    0.0
                } else {
                    30.0
                })
                * scale,
        );
        (window_width, window_height)
    }

    pub fn c_ui_opacity(&self) -> f32 {
        self.ui.as_ref().map_or(OPACITY, |n| n.window_opacity)
    }

    pub fn c_after_launch_behavior(&self) -> AfterLaunchBehavior {
        self.ui
            .as_ref()
            .map_or(AfterLaunchBehavior::default(), |n| n.after_game_opens)
    }

    pub fn uses_system_decorations(&self) -> bool {
        // change this to `is_some_and` when enabling the experimental decorations
        self.ui
            .as_ref()
            .is_none_or(|n| matches!(n.window_decorations, UiWindowDecorations::System))
    }

    pub fn c_theme(&self) -> LauncherTheme {
        LauncherTheme {
            lightness: self.ui_mode.unwrap_or_default(),
            color: self.ui_theme.unwrap_or_default(),
            alpha: self.c_ui_opacity(),
            system_dark_mode: dark_light::detect().is_ok_and(|n| n == dark_light::Mode::Dark),
        }
    }

    pub fn c_window(&mut self) -> &mut WindowProperties {
        self.window.get_or_insert_default()
    }

    pub fn c_global(&mut self) -> &mut GlobalSettings {
        self.global_settings.get_or_insert_default()
    }

    pub fn c_persistent(&mut self) -> &mut PersistentSettings {
        self.persistent.get_or_insert_default()
    }

    pub fn c_sidebar(&mut self) -> &mut SidebarConfig {
        self.sidebar.get_or_insert_default()
    }

    pub fn c_idle_fps(&self) -> u64 {
        const IDLE_FPS: u64 = 6;

        let i = self
            .ui
            .as_ref()
            .and_then(|n| n.idle_fps)
            .unwrap_or(IDLE_FPS);

        if i > 0 {
            i
        } else {
            debug_assert!(false, "idle FPS shouldn't be zero");
            IDLE_FPS
        }
    }

    pub fn set_backend_env_vars(&self, safe_mode: bool, override_backend: Option<GraphicsBackend>) {
        let backend = if let Some(b) = override_backend {
            b
        } else if safe_mode {
            GraphicsBackend::TinySkia
        } else {
            self.launcher_render.unwrap_or(GraphicsBackend::Default)
        };

        match backend {
            GraphicsBackend::Default => {
                #[cfg(target_os = "windows")]
                windows_graphics::configure_default_backend();
            }
            GraphicsBackend::Vulkan => unsafe {
                std::env::set_var("WGPU_BACKEND", "vulkan");
            },
            GraphicsBackend::OpenGL => unsafe {
                std::env::set_var("WGPU_BACKEND", "opengl");
            },
            #[cfg(target_os = "windows")]
            GraphicsBackend::DirectX => unsafe {
                std::env::set_var("WGPU_BACKEND", "dx12");
            },
            #[cfg(target_os = "macos")]
            GraphicsBackend::Metal => unsafe {
                std::env::set_var("WGPU_BACKEND", "metal");
            },
            GraphicsBackend::TinySkia => unsafe {
                std::env::set_var("ICED_BACKEND", "tiny-skia");
            },
        }
    }

    pub fn migrate_from_qldir(&mut self, status: &ql_core::file_utils::FullPortableStatus) -> bool {
        if self.ignore_backend_qldir.unwrap_or(false) {
            return false;
        }

        let mut flags = HashSet::new();
        if let Some(p) = &status.portable {
            flags.extend(p.flags.clone());
        }
        if let Some(s) = &status.system_redirect {
            flags.extend(s.flags.clone());
        }

        let backend = GraphicsBackend::from_flags(&flags);
        if backend != GraphicsBackend::Default {
            self.launcher_render = Some(backend);
        }
        self.ignore_backend_qldir = Some(true);
        true
    }

    pub fn c_rpc_enabled(&self) -> bool {
        self.discord_rpc.as_ref().is_some_and(|n| n.enable)
    }

    #[cfg(feature = "auto_update")]
    pub fn should_update_check(&self) -> bool {
        const INTERVAL_SECS: u64 = 60 * 60;

        if let Some(last) = self.last_update_check
            && let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        {
            let elapsed = now.as_secs().saturating_sub(last);
            return elapsed >= INTERVAL_SECS;
        }
        true
    }

    #[cfg(feature = "auto_update")]
    pub fn update_set_now(&mut self) {
        self.last_update_check = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }

    /// Whether the automatic cleanup should run (at most once a week).
    pub fn should_cleanup(&self) -> bool {
        const INTERVAL_SECS: u64 = 7 * 24 * 60 * 60;

        if let Some(last) = self.last_cleanup
            && let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        {
            let elapsed = now.as_secs().saturating_sub(last);
            return elapsed >= INTERVAL_SECS;
        }
        true
    }

    /// Records that the automatic cleanup just ran.
    pub fn cleanup_set_now(&mut self) {
        self.last_cleanup = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ConfigAccount {
    /// UUID of the Minecraft account. Stored as string without dashes
    ///
    /// Eg: `2553495fc9094d40a82646cfc92cd7a5`
    ///
    /// A UUID is like an alternate username that can be used to identify
    /// an account. Unlike a username it can't be changed, so it's useful for
    /// dealing with accounts in a stable manner.
    ///
    /// You can find someone's UUID through many online services where you
    /// input their username.
    pub uuid: String,

    /// Currently unimplemented, does nothing.
    skin: Option<String>, // TODO: Add skin visualization?

    /// Type of account (default: `Microsoft`)
    pub account_type: Option<AccountType>,

    /// The original login identifier used for keyring operations.
    /// This is the email address or username that was used during login.
    /// For email/password logins, this will be the email.
    /// For username/password logins, this will be the username.
    pub keyring_identifier: Option<String>,

    /// A game-readable "nice" username.
    ///
    /// This will be identical to the regular
    /// username of the account in most cases
    /// except for the case where the user
    /// has an `ely.by` account with an email.
    /// In that case, this will be the actual
    /// username while the regular "username"
    /// would be an email.
    pub username_nice: Option<String>,

    #[serde(flatten)]
    _extra: HashMap<String, serde_json::Value>,
}

impl ConfigAccount {
    pub fn from_account(data: &AccountData) -> Self {
        Self {
            uuid: data.uuid.clone(),
            skin: None,
            account_type: Some(data.account_type),
            keyring_identifier: Some(data.username.clone()),
            username_nice: Some(data.nice_username.clone()),
            _extra: HashMap::new(),
        }
    }

    pub fn get_keyring_identifier<'a>(&'a self, key_username: &'a str) -> &'a str {
        self.keyring_identifier.as_deref().unwrap_or_else(|| {
            // Fallback to old behavior for backwards compatibility
            match self.account_type.unwrap_or_default() {
                AccountType::ElyBy => key_username.strip_suffix(" (elyby)"),
                AccountType::LittleSkin => key_username.strip_suffix(" (littleskin)"),
                AccountType::Microsoft => Some(key_username),
            }
            .unwrap_or(key_username)
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WindowProperties {
    /// Whether to retain window size in the first place.
    // Since: v0.4.2
    pub save_window_size: bool,

    /// The width of the window when the launcher was last closed.
    /// Used to restore the window size between launches.
    // Since: v0.4.2
    pub width: Option<f32>,
    /// The height of the window when the launcher was last closed.
    /// Used to restore the window size between launches.
    // Since: v0.4.2
    pub height: Option<f32>,

    #[serde(flatten)]
    _extra: HashMap<String, serde_json::Value>,
}

impl Default for WindowProperties {
    fn default() -> Self {
        Self {
            save_window_size: true,
            width: None,
            height: None,
            _extra: HashMap::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct UiSettings {
    // Since: v0.5.0
    pub window_decorations: UiWindowDecorations,
    // Since: v0.5.0
    pub window_opacity: f32,
    // Since: v0.5.0
    pub idle_fps: Option<u64>,
    /// When the game is launched, the launcher can either
    /// minimize itself, close itself, or do nothing (default).
    // Since: v0.5.2
    #[serde(default)]
    pub after_game_opens: AfterLaunchBehavior,
    #[serde(flatten)]
    _extra: HashMap<String, serde_json::Value>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            window_decorations: UiWindowDecorations::default(),
            window_opacity: OPACITY,
            idle_fps: None,
            after_game_opens: AfterLaunchBehavior::default(),
            _extra: HashMap::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AfterLaunchBehavior {
    /// Enable to reduce taskbar icons; leaving it open has negligible impact.
    #[serde(rename = "close_launcher")]
    CloseLauncher,
    #[serde(rename = "minimize_launcher")]
    MinimizeLauncher,
    #[serde(rename = "do_nothing")]
    #[default]
    #[serde(other)]
    DoNothing,
}

impl AfterLaunchBehavior {
    pub const fn desc(self) -> &'static str {
        match self {
            Self::CloseLauncher => "Close launcher",
            Self::MinimizeLauncher => "Minimize launcher",
            Self::DoNothing => "Do nothing",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default)]
pub enum UiWindowDecorations {
    #[serde(rename = "left")]
    Left,
    #[serde(rename = "right")]
    Right,
    #[serde(rename = "system")]
    #[default]
    #[serde(other)]
    System,
}

/*impl Default for UiWindowDecorations {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        return Self::Left;
        #[cfg(not(target_os = "macos"))]
        Self::Right
    }
}*/

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PersistentSettings {
    pub selected_instance: Option<Arc<str>>,
    pub selected_remembered: bool,
    // Since: v0.5.2
    pub selected_instance_kind: Option<InstanceKind>,

    #[serde(default = "default_true")]
    pub write_mod_update_changelog: bool,

    /// Remembers version filters (eg: snapshot, release, etc) in Create Instance
    pub create_instance_filters: Option<HashSet<ListEntryKind>>,

    #[serde(flatten)]
    _extra: HashMap<String, serde_json::Value>,
}

impl Default for PersistentSettings {
    fn default() -> Self {
        Self {
            selected_instance: None,
            selected_instance_kind: None,
            selected_remembered: true,
            write_mod_update_changelog: true,
            create_instance_filters: None,
            _extra: HashMap::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

impl PersistentSettings {
    #[must_use]
    pub fn get_create_instance_filters(&self) -> HashSet<ListEntryKind> {
        self.create_instance_filters
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(ListEntryKind::default_selected)
    }
}
