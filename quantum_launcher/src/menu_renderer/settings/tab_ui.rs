use iced::{
    Alignment,
    widget::{self, column, row},
};

use crate::{
    config::LauncherConfig,
    menu_renderer::{
        Column, checkered_list, get_mode_selector, settings::get_theme_selector, tsubtitle,
    },
    state::{GraphicsBackend, LauncherSettingsMessage, MenuLauncherSettings, Message},
    stylesheet::styles::LauncherTheme,
};

const SETTING_WIDTH: u16 = 180;

impl MenuLauncherSettings {
    pub(super) fn view_ui_tab<'a>(&'a self, config: &'a LauncherConfig) -> Column<'a> {
        let ui_scale_apply = row![
            widget::horizontal_space(),
            widget::button(widget::text("Apply").size(12))
                .padding([1.8, 5.0])
                .on_press(LauncherSettingsMessage::UiScaleApply.into())
        ];

        let idle_fps = config.c_idle_fps();

        checkered_list([
            column![widget::text("User Interface").size(20)],

            column![
                row!["Mode: ", get_mode_selector(config)]
                    .spacing(5)
                    .align_y(Alignment::Center),
                widget::Space::with_height(5),
                row!["Theme:", get_theme_selector().wrap()].spacing(5),
            ]
            .spacing(5),
            column![row![
                row![widget::text!("UI Scale ({:.2}x)  ", self.temp_scale).size(15)]
                    .push_maybe(
                        ((self.temp_scale - config.ui_scale.unwrap_or(1.0)).abs() > 0.01)
                            .then_some(ui_scale_apply)
                    )
                    .align_y(Alignment::Center).width(SETTING_WIDTH),
                widget::slider(
                    0.5..=3.0,
                    self.temp_scale,
                    |n| LauncherSettingsMessage::UiScale(n).into()
                ).step(0.1),
            ]
            .align_y(Alignment::Center)
            .spacing(5)],

            get_ui_opacity(config),

            column![
                // TODO: This requires launcher restart
                // widget::checkbox("Custom Window Decorations", !config.c_window_decorations()).on_toggle(|n| {
                //     LauncherSettingsMessage::ToggleWindowDecorations(n).into()
                // }),
                // widget::text("Use custom window borders and close/minimize/maximize buttons").size(12),
                // widget::Space::with_height(5),

                widget::checkbox("Antialiasing (UI) - Requires Restart", config.ui_antialiasing.unwrap_or(true))
                    .on_toggle(|n| LauncherSettingsMessage::ToggleAntialiasing(n).into()),
                widget::text("Makes text/menus crisper. Also nudges the launcher into using your dedicated GPU for the User Interface")
                    .size(12).style(tsubtitle),
                widget::Space::with_height(5),

                widget::checkbox("Remember window size", config.window.as_ref().is_none_or(|n| n.save_window_size))
                    .on_toggle(|n| LauncherSettingsMessage::ToggleWindowSize(n).into()),
                widget::Space::with_height(5),
                widget::checkbox("Remember last selected instance", config.persistent.clone().unwrap_or_default().selected_remembered)
                    .on_toggle(|n| LauncherSettingsMessage::ToggleInstanceRemembering(n).into()),
            ]
            .spacing(5),

            column![
                row![
                    widget::text("Launcher Render:").size(15).width(SETTING_WIDTH),
                    widget::pick_list(
                        GraphicsBackend::available_backends(),
                        Some(config.launcher_render.unwrap_or(GraphicsBackend::Default)),
                        |backend| Message::LauncherSettings(
                            LauncherSettingsMessage::AppearanceGraphicsBackend(backend),
                        ),
                    ),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                widget::text("Restart is required to apply the new rendering engine.")
                    .size(12)
                    .style(tsubtitle),
            ]
            .spacing(5),

            column![
                row![
                    widget::text("Safe Mode (on crash):")
                        .size(15)
                        .width(SETTING_WIDTH),
                    widget::pick_list(
                        &["Enabled", "Disabled"][..],
                        Some(if config.enable_safe_mode.unwrap_or(true) {
                            "Enabled"
                        } else {
                            "Disabled"
                        }),
                        |s| Message::LauncherSettings(LauncherSettingsMessage::ToggleSafeMode(
                            s == "Enabled",
                        )),
                    ),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                widget::text(
                    "Automatically use software rendering if the launcher previously crashed.",
                )
                .size(12)
                .style(tsubtitle),
            ]
            .spacing(5),

            column![
                row![
                    widget::text!("UI Idle FPS ({idle_fps})")
                        .size(15)
                        .width(SETTING_WIDTH),
                    widget::slider(2.0..=20.0, idle_fps as f64, |n| LauncherSettingsMessage::UiIdleFps(n).into())
                        .step(1.0)
                        .shift_step(1.0),
                ]
                .align_y(Alignment::Center)
                .spacing(5),
                widget::text(r#"(Default: 6) Reduces resource usage when launcher is idle.
Only increase if progress bars stutter or "not responding" dialogs show"#).size(12).style(tsubtitle),
            ].spacing(5)
        ])
    }
}

fn get_ui_opacity(config: &LauncherConfig) -> widget::Column<'static, Message, LauncherTheme> {
    let ui_opacity = config.c_ui_opacity();
    let t = |t| widget::text(t).size(12).style(tsubtitle);

    column![
        row![
            widget::text!("Window Opacity ({ui_opacity:.2}x)")
                .width(SETTING_WIDTH)
                .size(15),
            widget::slider(0.5..=1.0, ui_opacity, |n| {
                LauncherSettingsMessage::UiOpacity(n).into()
            })
            .step(0.1f32)
        ]
        .spacing(5)
        .align_y(Alignment::Center),
        t("Window background transparency\n(May not work on all systems/GPUs)"),
        t("0.5 (translucent) ..  1.0 (opaque)"),
    ]
    .spacing(5)
}
