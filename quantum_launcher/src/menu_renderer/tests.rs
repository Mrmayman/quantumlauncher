use iced::{
    Alignment, Length,
    widget::{self, column, row},
};

use crate::{
    icons,
    menu_renderer::{Element, barthin, button_with_icon},
    state::{
        LauncherSettingsMessage, LauncherSettingsTab, MenuTestSuite, TestLoaders, TestSuiteMessage,
    },
    stylesheet::{color::Color, styles::LauncherTheme},
};

impl MenuTestSuite {
    pub fn view(&self) -> Element<'_> {
        let top_bar = widget::container(
            row![
                button_with_icon(icons::back_s(12), "Back", 13)
                    .padding([5, 8])
                    .on_press(LauncherSettingsMessage::Open(LauncherSettingsTab::About).into()),
                widget::text("Test Suite").size(16).width(Length::Fill),
                self.view_loader_choices(),
            ]
            .align_y(Alignment::Center)
            .spacing(10),
        )
        .style(|n: &LauncherTheme| n.style_container_sharp_box(0.0, Color::ExtraDark))
        .padding([5, 10]);

        column![top_bar, widget::horizontal_rule(1).style(barthin), "TODO"].into()
    }

    fn view_loader_choices(&self) -> Element<'_> {
        let cb = |txt, ldr| {
            widget::checkbox(txt, self.loaders.contains(ldr))
                .on_toggle(move |n| TestSuiteMessage::ToggleLoader(ldr, n).into())
                .size(12)
                .text_size(12)
        };
        row![
            column![cb("Vanilla", TestLoaders::VANILLA)],
            column![
                cb("Forge", TestLoaders::FORGE),
                cb("NeoForge", TestLoaders::NEOFORGE),
            ],
            column![
                cb("Fabric", TestLoaders::FABRIC),
                cb("Quilt", TestLoaders::QUILT),
            ],
        ]
        .spacing(10)
        .into()
    }
}
