use std::sync::{LazyLock, Mutex};

use iced::{
    Length,
    widget::{self, column, row},
};

use super::{
    Element, back_button, back_to_launch_screen, button_with_icon, sidebar, sidebar_button, tooltip,
};
use crate::{
    config::LauncherConfig,
    icons,
    message_update::{MSG_RESIZE, PresenceConnectionState},
    state::{LauncherSettingsMessage, LauncherSettingsTab, MenuLauncherSettings, Message},
    stylesheet::{
        styles::{LauncherTheme, LauncherThemeColor},
        widgets::StyleButton,
    },
};

mod tab_about;
mod tab_game;
mod tab_launcher;
mod tab_presence;
mod tab_ui;

pub static IMG_ICED: LazyLock<widget::image::Handle> = LazyLock::new(|| {
    widget::image::Handle::from_bytes(include_bytes!("../../../../assets/iced.png").as_slice())
});

pub const PREFIX_EXPLANATION: &str =
    "Commands to add before the game launch command\nEg: prime-run/gamemoderun/mangohud";

impl MenuLauncherSettings {
    pub fn view<'a>(
        &'a self,
        config: &'a LauncherConfig,
        discord_connection_state: &Mutex<PresenceConnectionState>,
    ) -> Element<'a> {
        if self.waiting_for_resize {
            return column![widget::text(MSG_RESIZE)].padding(10).into();
        }

        let is_test_mode = crate::cli::is_test_mode();
        let back = if is_test_mode {
            button_with_icon(icons::back_s(13), "Back to Test Suite", 14)
        } else {
            back_button()
        };
        let return_to_launcher = is_test_mode.then(|| {
            tooltip(
                button_with_icon(icons::qm_s(12), "Open Launcher", 12)
                    .on_press(back_to_launch_screen(None)),
                widget::text("Open the main launcher screen instead of\nreturning to the test suite.\nOnly for advanced use!").size(12),
                widget::tooltip::Position::Right,
            )
        });

        row![
            sidebar(
                "MenuLauncherSettings:sidebar",
                Some(
                    column![back.on_press(LauncherSettingsMessage::Back.into())]
                        .push_maybe(return_to_launcher)
                        .push(Self::get_heading())
                        .spacing(10)
                        .into()
                ),
                LauncherSettingsTab::ALL.iter().map(|tab| {
                    let text = widget::text(tab.to_string());
                    sidebar_button(
                        tab,
                        &self.selected_tab,
                        text,
                        LauncherSettingsMessage::Open(*tab).into(),
                    )
                    .into()
                })
            ),
            widget::scrollable(
                self.selected_tab
                    .view(config, self, discord_connection_state)
            )
            .width(Length::Fill)
            .spacing(0)
        ]
        .into()
    }

    fn get_heading() -> widget::Row<'static, Message, LauncherTheme> {
        row![icons::gear_s(20), widget::text("Settings").size(20)]
            .padding(iced::Padding {
                top: 5.0,
                right: 0.0,
                bottom: 2.0,
                left: 10.0,
            })
            .spacing(10)
    }
}

pub fn get_theme_selector() -> widget::Row<'static, Message, LauncherTheme> {
    widget::row(LauncherThemeColor::ALL.iter().map(|color| {
        widget::button(widget::text(color.to_string()).size(13))
            .padding([2, 4])
            .style(|theme: &LauncherTheme, s| {
                LauncherTheme {
                    color: *color,
                    alpha: 1.0,
                    ..*theme
                }
                .style_button(s, StyleButton::Round)
            })
            .on_press(LauncherSettingsMessage::ColorSchemePicked(*color).into())
            .into()
    }))
    .spacing(5)
}

impl LauncherSettingsTab {
    fn view<'a>(
        &'a self,
        config: &'a LauncherConfig,
        menu: &'a MenuLauncherSettings,
        discord_connection_state: &Mutex<PresenceConnectionState>,
    ) -> Element<'a> {
        match self {
            LauncherSettingsTab::UserInterface => menu.view_ui_tab(config),
            LauncherSettingsTab::Presence => {
                menu.view_presence_tab(config, discord_connection_state)
            }
            LauncherSettingsTab::Launcher => menu.view_launcher_tab(config),
            LauncherSettingsTab::Game => menu.view_game_tab(config),
            LauncherSettingsTab::About => tab_about::view(),
        }
        .into()
    }
}
