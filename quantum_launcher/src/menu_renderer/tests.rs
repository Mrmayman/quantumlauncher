use iced::{
    Alignment, Length,
    widget::{self, column, row, text::Wrapping, tooltip::Position},
};
use ql_core::{LAUNCHER_DIR, LAUNCHER_VERSION_NAME, ListEntryKind, sanitize_instance_name};

use crate::{
    icons,
    menu_renderer::{
        Column, Element, FONT_MONO, barthin, button_with_icon, ctxbox, style_button_color, tooltip,
        tsubtitle,
    },
    state::{
        Launcher, LauncherSettingsMessage, LauncherSettingsTab, MenuTestSuite, TestLoaders,
        TestResult, TestState, TestSuiteMessage, TestSuiteTab,
    },
    stylesheet::{color::Color, styles::LauncherTheme, widgets::StyleButton},
};

const BOX_WIDTH: f32 = 18.0;

fn fail_color() -> iced::Color {
    iced::Color::from_rgb8(0xe3, 0x44, 0x59)
}

impl MenuTestSuite {
    pub fn view(&self, installed: Option<&[String]>) -> Element<'_> {
        let main = column![
            self.view_top_bar(),
            widget::horizontal_rule(1).style(barthin),
            self.view_select_bar(installed),
            self.view_grid(installed),
        ]
        .width(Length::Fill);

        self.render_filters_overlay(main)
    }

    fn view_top_bar(&self) -> Element<'_> {
        let back = (!crate::cli::is_test_mode()).then_some(
            button_with_icon(icons::back_s(12), "Back", 13)
                .padding([5, 8])
                .on_press(LauncherSettingsMessage::Open(LauncherSettingsTab::About).into()),
        );

        widget::container(
            widget::Row::new()
                .push_maybe(back)
                .push(widget::text("Test Suite").size(16))
                .push(self.view_tabs())
                .push(widget::horizontal_space())
                .push(self.view_info_button())
                .push(self.view_filters_button())
                .align_y(Alignment::Center)
                .padding([0, 15])
                .spacing(10),
        )
        .style(|n: &LauncherTheme| n.style_container_sharp_box(0.0, Color::ExtraDark))
        .into()
    }

    fn view_tabs(&self) -> Element<'_> {
        widget::Row::new()
            .extend(TestSuiteTab::ALL.into_iter().map(|tab| {
                let txt = widget::text(tab.to_string())
                    .size(13)
                    .height(Length::Fill)
                    .align_y(Alignment::End);

                widget::button(txt)
                    .style(move |t: &LauncherTheme, status| {
                        t.style_button(status, StyleButton::SemiExtraDark([false; 4]))
                    })
                    .on_press_maybe(
                        (self.tab != tab).then_some(TestSuiteMessage::ChangeTab(tab).into()),
                    )
                    .height(36.0)
                    .padding([8, 8])
                    .into()
            }))
            .align_y(Alignment::End)
            .into()
    }

    fn view_info_button(&self) -> Element<'_> {
        let info = column![
            widget::text!("OS: {} ({})", std::env::consts::OS, std::env::consts::ARCH).size(12),
            widget::text!("Launcher Version: {LAUNCHER_VERSION_NAME}").size(12),
            widget::text!(
                "Test Mode: {}",
                if crate::cli::is_test_mode() {
                    "Yes"
                } else {
                    "No"
                }
            )
            .size(12),
        ]
        .spacing(2);

        tooltip(icons::file_info_s(12), info, Position::Bottom).into()
    }

    fn view_filters_button(&self) -> Element<'_> {
        widget::button(
            row![icons::filter_s(12), widget::text("Filters").size(13)]
                .align_y(Alignment::Center)
                .spacing(6)
                .padding(1),
        )
        .padding([4, 8])
        .style(|t: &LauncherTheme, s| {
            t.style_button(
                s,
                if self.filters_open {
                    StyleButton::Round
                } else {
                    StyleButton::RoundDark
                },
            )
        })
        .on_press(TestSuiteMessage::ToggleFilters.into())
        .into()
    }

    fn render_filters_overlay<'a>(&'a self, base: Column<'a>) -> Element<'a> {
        if !self.filters_open {
            return base.into();
        }

        let version_types = column![
            widget::text("Version Types").size(13).style(tsubtitle),
            widget::column(ListEntryKind::ALL.iter().map(|kind| {
                widget::checkbox(kind.to_string(), self.shown_categories.contains(kind))
                    .text_size(12)
                    .size(12)
                    .spacing(4)
                    .style(|t: &LauncherTheme, s| t.style_checkbox(s, Some(Color::SecondLight)))
                    .on_toggle(move |_| TestSuiteMessage::ToggleCategory(*kind).into())
                    .into()
            }))
            .spacing(4),
        ]
        .spacing(6);

        let loaders = column![
            widget::text("Loaders Tested").size(13).style(tsubtitle),
            widget::column(TestLoaders::ALL_LOADERS.iter().map(|&loader| {
                widget::checkbox(loader.name(), self.loaders.contains(loader))
                    .text_size(12)
                    .size(12)
                    .spacing(4)
                    .style(|t: &LauncherTheme, s| t.style_checkbox(s, Some(Color::SecondLight)))
                    .on_toggle(move |n| TestSuiteMessage::ToggleLoader(loader, n).into())
                    .into()
            }))
            .spacing(4),
        ]
        .spacing(6);

        widget::stack!(
            base,
            column![
                widget::Space::with_height(40),
                ctxbox(row![version_types, loaders].spacing(20)).width(260),
            ]
            .width(Length::Fill)
            .align_x(Alignment::End)
        )
        .into()
    }

    fn view_select_bar(&self, installed: Option<&[String]>) -> Element<'_> {
        let fails_label = if self.fail_count == 0 {
            widget::text!("Fails: {}", self.fail_count)
                .size(12)
                .style(tsubtitle)
        } else {
            widget::text!("Fails: {}", self.fail_count)
                .size(12)
                .color(fail_color())
        };

        let selected_label = if self.selected_count == 0 {
            widget::text("Selected: None").size(12).style(tsubtitle)
        } else {
            widget::text!("Selected: {}", self.selected_count)
                .size(12)
                .style(tsubtitle)
        };

        let select_all = widget::button(
            widget::text(if self.all_selected {
                "Unselect All"
            } else {
                "Select All"
            })
            .size(12),
        )
        .padding([4, 8])
        .on_press(TestSuiteMessage::ToggleSelectAll.into());

        let select_essential = widget::button(widget::text("Select Essential").size(12))
            .padding([4, 8])
            .on_press(TestSuiteMessage::SelectEssential.into());

        let any_selected_to_download = self
            .versions
            .iter()
            .any(|(name, state)| state.selected && !is_downloaded(installed, name));

        let download_selected = any_selected_to_download.then(|| {
            widget::button(
                row![
                    icons::download_s(12),
                    widget::text("Download Selected").size(12)
                ]
                .align_y(Alignment::Center)
                .spacing(6),
            )
            .padding([4, 8])
        });

        widget::container(
            row![
                fails_label,
                selected_label,
                widget::horizontal_space(),
                select_all,
                select_essential,
            ]
            .push_maybe(download_selected)
            .align_y(Alignment::Center)
            .spacing(10),
        )
        .padding([6, 10])
        .style(|t: &LauncherTheme| t.style_container_sharp_box(0.0, Color::Dark))
        .into()
    }

    fn view_grid(&self, installed: Option<&[String]>) -> Element<'_> {
        if self.visible_versions.is_empty() {
            return widget::container(
                widget::text("No versions match the filters")
                    .size(14)
                    .style(tsubtitle),
            )
            .padding(20)
            .into();
        }

        let entries = self.visible_versions.iter().filter_map(|name| {
            let state = self.versions.get(name)?;
            if self.tab == TestSuiteTab::ToDownload
                && (!state.selected || is_downloaded(installed, name))
            {
                return None;
            }
            Some(self.view_entry(name, state, installed))
        });

        widget::scrollable(widget::column(entries))
            .style(LauncherTheme::style_scrollable_flat_extra_dark)
            .width(Length::Fill)
            .height(Length::Fill)
            .id(widget::scrollable::Id::new("MenuTestSuite:grid"))
            .spacing(0)
            .into()
    }

    fn view_entry<'a>(
        &'a self,
        name: &'a str,
        state: &'a TestState,
        installed: Option<&[String]>,
    ) -> Element<'a> {
        let mut expected = self.expected_loaders(name).peekable();
        let all_success = expected.peek().is_some()
            && expected.all(|loader| state.result(loader) == TestResult::Success);
        let any_fail = state
            .results
            .values()
            .any(|&result| result == TestResult::Failed);

        let border = if any_fail {
            iced::Border {
                color: fail_color(),
                width: 2.0,
                radius: 2.0.into(),
            }
        } else {
            iced::Border::default()
        };

        let name_color = if state.selected {
            Color::Light
        } else {
            Color::Mid
        };

        let toggle_name = name.to_owned();
        let status_boxes = TestLoaders::ALL_LOADERS
            .iter()
            .filter(|&&loader| self.loaders.contains(loader))
            .map(|&loader| {
                let active = self.supports(name, loader);
                view_status_box(loader, active, state.result(loader))
            });

        let download_button = (!is_downloaded(installed, name)).then(|| {
            widget::button(icons::download_s(12))
                .padding([2, 4])
                .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
        });

        widget::container(
            row![
                widget::checkbox("", state.selected)
                    .size(12)
                    .on_toggle(
                        move |_| TestSuiteMessage::ToggleVersion(toggle_name.clone()).into()
                    ),
                widget::text(name)
                    .size(12)
                    .width(Length::Fill)
                    .wrapping(Wrapping::None)
                    .style(move |t: &LauncherTheme| t.style_text(name_color)),
            ]
            .push_maybe(download_button)
            .push(row(status_boxes).spacing(2))
            .align_y(Alignment::Center)
            .spacing(6),
        )
        .padding([3, 6])
        .style(move |t: &LauncherTheme| widget::container::Style {
            background: all_success.then_some(t.get_bg(Color::Dark)),
            border,
            ..Default::default()
        })
        .into()
    }
}

impl Launcher {
    pub fn view_test_suite_warning(&self) -> Element<'_> {
        fn bigbutton<'a>(
            icon: iced::widget::Text<'a, LauncherTheme>,
            txt: &'a str,
        ) -> widget::Button<'a, crate::state::Message, LauncherTheme> {
            widget::button(
                row![
                    icon.style(|_| widget::text::Style {
                        color: Some(iced::Color::WHITE),
                    }),
                    widget::text(txt).size(14).style(|_| widget::text::Style {
                        color: Some(iced::Color::WHITE),
                    })
                ]
                .align_y(Alignment::Center)
                .spacing(8)
                .padding(2),
            )
        }

        let warning = column![
            icons::warn_s(48).style(|_| widget::text::Style {
                color: Some(fail_color()),
            }),
            widget::text("Warning: Test Suite").size(24),
            widget::text("You are about to run the test suite in your current launcher directory:")
                .size(14),
            widget::text(LAUNCHER_DIR.display().to_string())
                .size(13)
                .font(FONT_MONO),
            widget::text(
                "This will download, create, and delete instances and other files.\nDo not run this in a launcher installation you actually daily drive and use."
            )
            .size(14),
            row![
                bigbutton(icons::cross(), "Cancel")
                    .on_press(TestSuiteMessage::WarningCancel.into())
                    .style(|_, status| {
                        style_button_color(status, (0x72, 0x22, 0x24), (0x9f, 0x2c, 0x2f))
                    }),
                bigbutton(icons::warn(), "Proceed Anyway")
                    .on_press(TestSuiteMessage::WarningProceedAnyway.into())
                    .style(|_, status| {
                        style_button_color(status, (0x72, 0x22, 0x24), (0x9f, 0x2c, 0x2f))
                    }),
                bigbutton(icons::folder(), "Use Tests Directory (safe)")
                    .on_press(TestSuiteMessage::WarningUseTestsDir.into())
                    .style(|_, status| {
                        style_button_color(status, (0x3f, 0x6a, 0x31), (0x46, 0x7e, 0x35))
                    }),
            ]
            .spacing(8)
            .wrap(),
        ]
        .align_x(Alignment::Center)
        .spacing(12)
        .padding(20);

        widget::container(warning)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }
}

fn is_downloaded(installed: Option<&[String]>, version: &str) -> bool {
    let name = sanitize_instance_name(version.to_owned());
    installed.is_some_and(|list| list.contains(&name))
}

fn view_status_box(loader: TestLoaders, active: bool, result: TestResult) -> Element<'static> {
    let (background, text_color, border) = match result {
        // Dim loaders that aren't part of the current run.
        TestResult::NotLaunched if !active => {
            (Color::ExtraDark, Color::SecondDark, iced::Border::default())
        }
        TestResult::NotLaunched => (Color::ExtraDark, Color::Light, iced::Border::default()),
        TestResult::Success => (
            Color::SecondLight,
            Color::ExtraDark,
            iced::Border::default(),
        ),
        TestResult::Failed => (
            Color::ExtraDark,
            Color::White,
            iced::Border {
                color: fail_color(),
                width: 2.0,
                radius: 2.0.into(),
            },
        ),
    };

    tooltip(
        widget::container(
            widget::text(loader.short_name())
                .size(11)
                .style(move |t: &LauncherTheme| t.style_text(text_color)),
        )
        .center_x(Length::Fixed(BOX_WIDTH))
        .padding([1, 0])
        .style(move |t: &LauncherTheme| widget::container::Style {
            background: Some(t.get_bg(background)),
            border,
            ..Default::default()
        }),
        widget::text(loader.name()).size(12),
        Position::FollowCursor,
    )
    .into()
}
