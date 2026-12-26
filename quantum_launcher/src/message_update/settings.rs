use crate::{
    config::UiWindowDecorations,
    message_update::MSG_RESIZE,
    state::{AutoSaveKind, Launcher, LauncherSettingsMessage, LauncherSettingsTab, Message, State},
};
use iced::Task;
use ql_core::IntoStringError;

impl Launcher {
    pub fn update_launcher_settings(&mut self, msg: LauncherSettingsMessage) -> Task<Message> {
        match msg {
            LauncherSettingsMessage::ThemePicked(theme) => {
                self.config.ui_mode = Some(theme);
                self.theme.lightness = theme;
            }
            LauncherSettingsMessage::Open(tab) => {
                self.go_to_launcher_settings(tab);
            }
            LauncherSettingsMessage::Back => {
                if let State::LauncherSettings(menu) = &self.state
                    && menu.return_to_test_suite
                {
                    self.state = State::TestSuite;
                } else {
                    return self.go_to_main_menu(None);
                }
            }
            LauncherSettingsMessage::ColorSchemePicked(color) => {
                self.config.ui_theme = Some(color);
                self.theme.color = color;
            }
            LauncherSettingsMessage::UiScale(scale) => {
                if let State::LauncherSettings(menu) = &mut self.state {
                    menu.temp_scale = scale;
                }
            }
            LauncherSettingsMessage::UiOpacity(opacity) => {
                self.config.ui.get_or_insert_default().window_opacity = opacity;
                self.theme.alpha = opacity;
            }
            LauncherSettingsMessage::UiScaleApply => {
                if let State::LauncherSettings(menu) = &self.state {
                    self.config.ui_scale = Some(menu.temp_scale);
                    self.state = State::GenericMessage(MSG_RESIZE.to_owned());
                }
            }
            LauncherSettingsMessage::UiIdleFps(fps) => {
                debug_assert!(fps > 0.0);
                self.config.ui.get_or_insert_default().idle_fps = Some(fps as u64);
            }
            LauncherSettingsMessage::ClearJavaInstalls => {
                self.state = State::ConfirmAction {
                    msg1: "delete auto-installed Java files".to_owned(),
                    msg2: "They will get reinstalled automatically as needed.\nNote: This does take a while to redownload.".to_owned(),
                    yes: LauncherSettingsMessage::ClearJavaInstallsConfirm.into(),
                    no: LauncherSettingsMessage::Open(LauncherSettingsTab::Launcher).into(),
                };
            }

            LauncherSettingsMessage::ClearJavaInstallsConfirm => {
                return Task::perform(ql_instances::delete_java_installs(), |()| {
                    LauncherSettingsMessage::Open(LauncherSettingsTab::Launcher).into()
                });
            }
            LauncherSettingsMessage::CleanAssets => {
                return Task::perform(ql_core::clean::assets_dir(), |r| {
                    LauncherSettingsMessage::CleanAssetsFinished(r.strerr()).into()
                });
            }
            LauncherSettingsMessage::CleanAssetsFinished(r) => match r {
                Ok(b) => {
                    if let State::LauncherSettings(menu) = &mut self.state {
                        menu.outmsg = Some(super::format_memory_bytes(b));
                        menu.outmsg_at = crate::state::SettingsOutmsg::Assets;
                    }
                }
                Err(err) => self.set_error(err),
            },
            LauncherSettingsMessage::CleanLibraries => {
                return Task::perform(ql_core::clean::libraries_dir(), |r| {
                    LauncherSettingsMessage::CleanLibrariesFinished(r.strerr()).into()
                });
            }
            LauncherSettingsMessage::CleanLibrariesFinished(r) => match r {
                Ok(b) => {
                    if let State::LauncherSettings(menu) = &mut self.state {
                        menu.outmsg = Some(super::format_memory_bytes(b));
                        menu.outmsg_at = crate::state::SettingsOutmsg::Libraries;
                    }
                }
                Err(err) => self.set_error(err),
            },
            LauncherSettingsMessage::ClearDownloadCache => {
                return Task::perform(ql_core::clean::clear_cache_dir(), |r| {
                    LauncherSettingsMessage::ClearDownloadCacheDone(r.strerr()).into()
                });
            }
            LauncherSettingsMessage::ClearDownloadCacheDone(res) => match res {
                Ok(b) => {
                    if let State::LauncherSettings(menu) = &mut self.state {
                        menu.outmsg = Some(super::format_memory_bytes(b));
                        menu.outmsg_at = crate::state::SettingsOutmsg::Cache;
                    }
                }
                Err(err) => self.set_error(err),
            },
            LauncherSettingsMessage::ToggleAntialiasing(t) => {
                self.config.ui_antialiasing = Some(t);
            }
            LauncherSettingsMessage::ToggleWindowSize(t) => {
                self.config.c_window().save_window_size = t;
            }
            LauncherSettingsMessage::ToggleInstanceRemembering(t) => {
                let persistent = self.config.c_persistent();
                persistent.selected_remembered = t;
                if !t {
                    persistent.selected_instance = None;
                    persistent.selected_instance_kind = None;
                }
            }
            LauncherSettingsMessage::ToggleModUpdateChangelog(t) => {
                self.config.c_persistent().write_mod_update_changelog = t;
            }
            LauncherSettingsMessage::ToggleCaching(t) => {
                self.config.do_cache = t;
            }
            LauncherSettingsMessage::AfterLaunchBehaviorChanged(behavior) => {
                self.config.ui.get_or_insert_default().after_game_opens = behavior;
                self.autosave.remove(&AutoSaveKind::LauncherConfig);
            }
            LauncherSettingsMessage::DefaultMinecraftWidthChanged(input) => {
                self.config.c_global().window_width = input.trim().parse::<u32>().ok();
            }
            LauncherSettingsMessage::DefaultMinecraftHeightChanged(input) => {
                self.config.c_global().window_height = input.trim().parse::<u32>().ok();
            }
            LauncherSettingsMessage::GlobalJavaArgs(msg) => {
                let split = self.should_split_args();
                msg.apply(self.config.extra_java_args.get_or_insert_default(), split);
            }
            LauncherSettingsMessage::GlobalPreLaunchPrefix(msg) => {
                let split = self.should_split_args();
                msg.apply(
                    self.config
                        .c_global()
                        .pre_launch_prefix
                        .get_or_insert_default(),
                    split,
                );
            }
            LauncherSettingsMessage::GlobalEnvVars(msg) => {
                let split = self.should_split_args();
                msg.apply(
                    self.config.c_global().env_vars.get_or_insert_default(),
                    split,
                );
            }
            LauncherSettingsMessage::ToggleWindowDecorations(b) => {
                let decor = if b {
                    UiWindowDecorations::default()
                } else {
                    UiWindowDecorations::System
                };
                self.config.ui.get_or_insert_default().window_decorations = decor;
            }
            LauncherSettingsMessage::LoadedSystemTheme(mode) => {
                self.theme.system_dark_mode = mode == dark_light::Mode::Dark;
            }
            LauncherSettingsMessage::Rpc(msg) => return self.update_rpc(msg),
        }
        Task::none()
    }
}
