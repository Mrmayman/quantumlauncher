use iced::{
    Alignment, Length,
    widget::{self, column, row, text::Wrapping, tooltip::Position},
};
use ql_core::{
    DownloadProgress, GenericProgress, LAUNCHER_DIR, LAUNCHER_VERSION_NAME, ListEntryKind, Progress,
};

use crate::{
    icons,
    menu_renderer::{
        Column, Element, FONT_DEFAULT, FONT_MONO, barthin, button_with_icon, ctxbox,
        style_button_color, tooltip, tsubtitle, widgets::SplitWrap,
    },
    state::{
        LAUNCH_CONCURRENCY_MAX, LAUNCH_CONCURRENCY_MIN, LAUNCH_TIMEOUT_MAX_SECS,
        LAUNCH_TIMEOUT_MIN_SECS, Launcher, LauncherSettingsMessage, LauncherSettingsTab,
        MenuTestSuite, Message, RunningJob, TEST_SUITE_GRID_SCROLL_ID, TestJob, TestJobProgress,
        TestLoaders, TestModal, TestResult, TestState, TestStatus, TestSuiteMessage, TestSuiteTab,
    },
    stylesheet::{color::Color, styles::LauncherTheme, widgets::StyleButton},
};

const BOX_WIDTH: f32 = 18.0;
const ROW_HEIGHT: f32 = 28.0;
const OVERSCAN_ROWS: usize = 3;

fn fail_color() -> iced::Color {
    iced::Color::from_rgb8(0xe3, 0x44, 0x59)
}

impl MenuTestSuite {
    pub fn view(&self) -> Element<'_> {
        let content: Element<'_> = if self.tab == TestSuiteTab::Jobs {
            self.view_jobs()
        } else {
            column![self.view_select_bar(), self.view_grid()]
                .width(Length::Fill)
                .into()
        };

        let main = column![
            self.view_top_bar(),
            widget::horizontal_rule(1).style(barthin),
            content,
        ]
        .width(Length::Fill);

        let main = self.render_filters_overlay(main);
        let main = self.render_info_overlay(main);
        self.render_delete_overlay(main)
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
                .push(
                    widget::rich_text!(widget::span("Test Suite").font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..FONT_DEFAULT
                    }))
                    .size(14),
                )
                .push(self.view_tabs())
                .push(widget::horizontal_space())
                .push(self.view_info_button())
                .push_maybe((self.tab != TestSuiteTab::Jobs).then(|| self.view_filters_button()))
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
                let mut txt = row![widget::text(tab.to_string()).size(13)]
                    .align_y(Alignment::End)
                    .height(Length::Fill);

                if tab == TestSuiteTab::Selected && self.selected_count > 0 {
                    txt = txt
                        .push(
                            widget::text!("({})", self.selected_count)
                                .size(13)
                                .style(tsubtitle),
                        )
                        .spacing(4);
                }

                if tab == TestSuiteTab::Fails && self.fail_count > 0 {
                    txt = txt
                        .push(
                            widget::text!("({})", self.fail_count)
                                .size(13)
                                .color(fail_color()),
                        )
                        .spacing(4);
                }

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
        widget::button(icons::lines_s(12))
            .padding([5, 9])
            .style(|t: &LauncherTheme, s| {
                t.style_button(
                    s,
                    if self.modal == Some(TestModal::Info) {
                        StyleButton::Round
                    } else {
                        StyleButton::RoundDark
                    },
                )
            })
            .on_press(TestSuiteMessage::ToggleModal(TestModal::Info).into())
            .into()
    }

    fn render_info_overlay<'a>(&'a self, base: Element<'a>) -> Element<'a> {
        if self.modal != Some(TestModal::Info) {
            return base;
        }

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

        let timeout = column![
            widget::text!("Launch Timeout ({}s)", self.timeout_secs)
                .size(13)
                .style(tsubtitle),
            row![
                widget::slider(
                    LAUNCH_TIMEOUT_MIN_SECS as f32..=LAUNCH_TIMEOUT_MAX_SECS as f32,
                    self.timeout_secs as f32,
                    |n| TestSuiteMessage::TimeoutChanged(n).into(),
                )
                .step(1.0_f32)
                .shift_step(5.0_f32),
                widget::text_input("60", &self.timeout_input)
                    .on_input(|n| TestSuiteMessage::TimeoutInput(n).into())
                    .on_submit(TestSuiteMessage::TimeoutInputSubmit.into())
                    .padding([3, 5])
                    .width(48)
                    .size(12),
                widget::text("s").size(12).style(tsubtitle),
            ]
            .align_y(Alignment::Center)
            .spacing(6),
        ];

        let concurrency = column![
            widget::text!("Concurrent Launches ({})", self.launch_concurrency)
                .size(13)
                .style(tsubtitle),
            widget::slider(
                LAUNCH_CONCURRENCY_MIN as f32..=LAUNCH_CONCURRENCY_MAX as f32,
                self.launch_concurrency as f32,
                |n| TestSuiteMessage::LaunchConcurrencyChanged(n).into(),
            )
            .step(1.0_f32),
        ];

        let has_results = self
            .versions
            .values()
            .any(|state| !state.results.is_empty() || state.error.is_some());

        let reset = has_results.then(|| {
            widget::button(
                row![
                    icons::deselectall_s(12),
                    widget::text("Reset Results").size(12)
                ]
                .align_y(Alignment::Center)
                .spacing(6),
            )
            .padding([4, 8])
            .on_press(TestSuiteMessage::ClearRecords.into())
        });

        widget::stack!(
            base,
            column![
                widget::Space::with_height(40),
                ctxbox(
                    column![
                        info,
                        widget::horizontal_rule(1).style(barthin),
                        timeout,
                        widget::horizontal_rule(1).style(barthin),
                        concurrency,
                        widget::horizontal_rule(1).style(barthin),
                        row![
                            widget::button(
                                row![icons::gear_s(12), widget::text("Open Settings").size(12)]
                                    .align_y(Alignment::Center)
                                    .spacing(6),
                            )
                            .padding([4, 8])
                            .on_press(
                                LauncherSettingsMessage::Open(LauncherSettingsTab::default())
                                    .into()
                            )
                        ]
                        .push_maybe(reset)
                        .spacing(5)
                    ]
                    .spacing(5)
                )
                .width(260),
            ]
            .width(Length::Fill)
            .align_x(Alignment::End)
        )
        .into()
    }

    fn view_filters_button(&self) -> Element<'_> {
        widget::button(
            row![
                icons::filter_s(12),
                widget::text("Filters").size(13).wrapping(Wrapping::None)
            ]
            .align_y(Alignment::Center)
            .spacing(6)
            .padding(1),
        )
        .padding([4, 8])
        .style(|t: &LauncherTheme, s| {
            t.style_button(
                s,
                if self.modal == Some(TestModal::Filters) {
                    StyleButton::Round
                } else {
                    StyleButton::RoundDark
                },
            )
        })
        .on_press(TestSuiteMessage::ToggleModal(TestModal::Filters).into())
        .into()
    }

    fn render_filters_overlay<'a>(&'a self, base: Column<'a>) -> Element<'a> {
        if self.modal != Some(TestModal::Filters) || self.tab == TestSuiteTab::Jobs {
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

    fn render_delete_overlay<'a>(&'a self, base: Element<'a>) -> Element<'a> {
        let Some(versions) = &self.pending_delete else {
            return widget::stack!(base).into();
        };

        let count = versions.len();
        let modal = ctxbox(
            column![
                widget::text!("Delete {count} instances?").size(16),
                widget::text("This removes their downloaded files. Test results are kept.")
                    .size(12)
                    .style(tsubtitle),
                row![
                    widget::button(
                        row![icons::cross_s(12), widget::text("Cancel").size(12)]
                            .align_y(Alignment::Center)
                            .spacing(6),
                    )
                    .padding([4, 8])
                    .on_press(TestSuiteMessage::CancelDelete.into()),
                    widget::button(
                        row![icons::bin_s(12), widget::text("Delete").size(12)]
                            .align_y(Alignment::Center)
                            .spacing(6),
                    )
                    .padding([4, 8])
                    .style(|_, status| {
                        style_button_color(status, (0x72, 0x22, 0x24), (0x9f, 0x2c, 0x2f))
                    })
                    .on_press(TestSuiteMessage::ConfirmDelete.into()),
                ]
                .spacing(8),
            ]
            .spacing(10),
        );

        widget::stack!(
            base,
            widget::mouse_area(
                widget::container(modal)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
            )
            .on_press(Message::Nothing)
        )
        .into()
    }

    fn view_select_bar(&self) -> Element<'_> {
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

        let any_selected_idle = self.is_ready()
            && self
                .versions
                .iter()
                .any(|(_, state)| state.selected && state.status == TestStatus::Idle);

        let start_selected = any_selected_idle.then(|| {
            widget::button(
                row![icons::play_s(12), widget::text("Start Selected").size(12)]
                    .align_y(Alignment::Center)
                    .spacing(6),
            )
            .padding([4, 8])
            .on_press(TestSuiteMessage::StartSelected.into())
        });

        let delete_count = self
            .versions
            .iter()
            .filter(|(name, state)| state.selected && self.is_deletable(name, state))
            .count();

        let delete_selected = (delete_count > 0).then(|| {
            tooltip(
                widget::button(
                    row![
                        icons::bin_s(12),
                        widget::text!("Delete Selected ({delete_count})").size(12)
                    ]
                    .align_y(Alignment::Center)
                    .spacing(6),
                )
                .padding([4, 8])
                .on_press(TestSuiteMessage::DeleteSelected.into()),
                widget::text("Only downloaded, idle instances are deleted").size(12),
                Position::Bottom,
            )
        });

        let restart_failed = (self.fail_count > 0).then(|| {
            widget::button(
                row![
                    icons::refresh_s(12),
                    widget::text("Restart Failed").size(12)
                ]
                .align_y(Alignment::Center)
                .spacing(6),
            )
            .padding([4, 8])
            .on_press(TestSuiteMessage::RestartFailed.into())
        });

        let active_jobs = self.jobs.running.len() + self.jobs.running_launches.len();
        let queued_jobs = self.jobs.install_queue.len() + self.jobs.launch_queue.len();
        let jobs_label = (active_jobs > 0 || queued_jobs > 0).then(|| {
            widget::text!("Jobs: {active_jobs} running, {queued_jobs} queued")
                .size(12)
                .style(tsubtitle)
        });

        let mut left: Vec<Element<'_>> = Vec::new();
        if let Some(jobs_label) = jobs_label {
            left.push(jobs_label.into());
        }
        left.push(select_all.into());
        left.push(select_essential.into());
        if let Some(delete_selected) = delete_selected {
            left.push(delete_selected.into());
        }

        let mut right: Vec<Element<'_>> = Vec::new();
        if let Some(restart_failed) = restart_failed {
            right.push(restart_failed.into());
        }
        if let Some(start_selected) = start_selected {
            right.push(start_selected.into());
        }

        widget::container(
            SplitWrap::new(left, right)
                .spacing(5)
                .vertical_spacing(5)
                .group_gap(12),
        )
        .padding([6, 10])
        .style(|t: &LauncherTheme| t.style_container_sharp_box(0.0, Color::Dark))
        .into()
    }

    fn view_jobs(&self) -> Element<'_> {
        let launching: Element<'_> = if self.jobs.running_launches.is_empty() {
            column![
                widget::text("No launches running")
                    .size(12)
                    .style(tsubtitle)
            ]
            .into()
        } else {
            column(self.jobs.running_launches.iter().map(|job| {
                let RunningJob {
                    job: TestJob::Launch { version, loader },
                    started,
                    ..
                } = job
                else {
                    return widget::text("").into();
                };
                let elapsed = started.elapsed().as_secs();
                widget::text!("{version} ({}) — {elapsed}s", loader.name())
                    .size(13)
                    .into()
            }))
            .spacing(4)
            .into()
        };

        let running: Element<'_> = if self.jobs.running.is_empty() {
            column![widget::text("No running jobs").size(12).style(tsubtitle)].into()
        } else {
            column(self.jobs.running.iter().map(view_running_job))
                .spacing(6)
                .into()
        };

        let queued_count = self.jobs.install_queue.len() + self.jobs.launch_queue.len();
        let queued: Element<'_> = if queued_count == 0 {
            column![widget::text("No queued jobs").size(12).style(tsubtitle)].into()
        } else {
            widget::lazy(self.jobs.revision, |_| -> Element<'static> {
                let items: Vec<Element<'static>> = self
                    .jobs
                    .install_queue
                    .iter()
                    .chain(self.jobs.launch_queue.iter())
                    .map(|job| widget::text(job.summary()).size(12).into())
                    .collect();
                column(items).spacing(2).into()
            })
            .into()
        };

        widget::scrollable(
            column![
                column![
                    widget::text!("Running Launches ({})", self.jobs.running_launches.len())
                        .size(13)
                        .style(tsubtitle),
                    launching,
                ]
                .spacing(6)
                .padding([8, 10]),
                widget::horizontal_rule(1).style(barthin),
                column![
                    widget::text!("Running Jobs ({})", self.jobs.running.len())
                        .size(13)
                        .style(tsubtitle),
                    running,
                ]
                .spacing(6)
                .padding([8, 10]),
                widget::horizontal_rule(1).style(barthin),
                column![
                    widget::text!("Queued Jobs ({queued_count})")
                        .size(13)
                        .style(tsubtitle),
                    queued,
                ]
                .spacing(6)
                .padding([8, 10]),
            ]
            .width(Length::Fill),
        )
        .style(LauncherTheme::style_scrollable_flat_extra_dark)
        .width(Length::Fill)
        .height(Length::Fill)
        .id(widget::scrollable::Id::new("MenuTestSuite:jobs"))
        .into()
    }

    fn view_grid(&self) -> Element<'_> {
        if self.visible_versions.is_empty() {
            return widget::container(
                widget::text("No versions match the filters")
                    .size(14)
                    .style(tsubtitle),
            )
            .padding(20)
            .into();
        }

        widget::responsive(move |size| self.view_grid_content(size.height)).into()
    }

    fn view_grid_content(&self, viewport_height: f32) -> Element<'_> {
        let total = self.visible_versions.len();
        let total_height = total as f32 * ROW_HEIGHT;
        let offset = self
            .grid_scroll
            .clamp(0.0, (total_height - viewport_height).max(0.0));

        let first = ((offset / ROW_HEIGHT).floor() as usize).saturating_sub(OVERSCAN_ROWS);
        let last_visible = ((offset + viewport_height) / ROW_HEIGHT).ceil() as usize;
        let last = last_visible.saturating_add(OVERSCAN_ROWS).min(total);

        let entries = self.visible_versions[first..last]
            .iter()
            .filter_map(|name| {
                let state = self.versions.get(name)?;
                Some(self.view_entry(name, state))
            });

        let mut content = widget::Column::new().width(Length::Fill);
        if first > 0 {
            content = content.push(widget::Space::with_height(first as f32 * ROW_HEIGHT));
        }
        content = content.extend(entries);
        if last < total {
            content = content.push(widget::Space::with_height(
                (total - last) as f32 * ROW_HEIGHT,
            ));
        }

        widget::scrollable(content)
            .style(LauncherTheme::style_scrollable_flat_extra_dark)
            .width(Length::Fill)
            .height(Length::Fill)
            .id(widget::scrollable::Id::new(TEST_SUITE_GRID_SCROLL_ID))
            .spacing(0)
            .on_scroll(|viewport| {
                TestSuiteMessage::GridScrolled(viewport.absolute_offset().y).into()
            })
            .into()
    }

    fn view_entry<'a>(&'a self, name: &'a str, state: &'a TestState) -> Element<'a> {
        let mut expected = self.expected_loaders(name).peekable();
        let all_success = expected.peek().is_some()
            && expected.all(|loader| state.result(loader) == TestResult::Success);
        let any_fail = state.error.is_some()
            || state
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
                let running = match state.status {
                    TestStatus::Launching(l) | TestStatus::Installing(l) => l == loader,
                    _ => false,
                };
                view_status_box(loader, active, state.result(loader), running)
            });

        let can_start = state.status == TestStatus::Idle && self.is_ready();
        let action_button = if self.is_downloaded(name) {
            can_start.then(|| {
                widget::button(icons::play_s(12))
                    .padding([2, 4])
                    .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
                    .on_press(TestSuiteMessage::StartVersion(name.to_owned()).into())
            })
        } else {
            Some(
                widget::button(icons::download_s(12))
                    .padding([2, 4])
                    .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
                    .on_press_maybe(
                        can_start.then_some(TestSuiteMessage::StartVersion(name.to_owned()).into()),
                    ),
            )
        };

        let status_label = state
            .status
            .label()
            .map(|label| widget::text(label).size(11).style(tsubtitle));

        let tiny_progress = (state.status != TestStatus::Idle)
            .then(|| self.running_job(name))
            .flatten()
            .and_then(|job| job.progress.as_ref())
            .map(TestJobProgress::view_tiny);

        let deletable = self.is_deletable(name, state);
        let confirming = self.confirm_delete.as_deref() == Some(name);
        let hovered = self.hovered.as_deref() == Some(name);
        let delete_slot: Element = if confirming && deletable {
            tooltip(
                widget::button(icons::checkmark_s(12))
                    .padding([2, 4])
                    .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
                    .on_press(TestSuiteMessage::DeleteVersion(name.to_owned()).into()),
                widget::text("Click again to delete").size(12),
                Position::FollowCursor,
            )
            .into()
        } else if hovered && deletable {
            tooltip(
                widget::button(icons::bin_s(12))
                    .padding([2, 4])
                    .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
                    .on_press(TestSuiteMessage::DeleteVersion(name.to_owned()).into()),
                widget::text("Delete instance").size(12),
                Position::FollowCursor,
            )
            .into()
        } else {
            widget::Space::with_width(20).into()
        };
        let delete_slot = widget::container(delete_slot).center_x(Length::Fixed(20.0));

        let name_text = widget::text(name)
            .size(12)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .style(move |t: &LauncherTheme| t.style_text(name_color));
        let name_widget: Element = if let Some(err) = &state.error {
            tooltip(
                name_text,
                widget::text(format!("{}: {}", err.part, err.message)).size(12),
                Position::FollowCursor,
            )
            .into()
        } else {
            name_text.into()
        };

        let entry = widget::container(
            row![
                widget::checkbox("", state.selected)
                    .size(12)
                    .on_toggle(
                        move |_| TestSuiteMessage::ToggleVersion(toggle_name.clone()).into()
                    ),
                name_widget,
            ]
            .push_maybe(status_label)
            .push_maybe(tiny_progress)
            .push_maybe(action_button)
            .push(row(status_boxes).spacing(2))
            .push(delete_slot)
            .align_y(Alignment::Center)
            .spacing(6),
        )
        .padding([3, 6])
        .height(Length::Fixed(ROW_HEIGHT))
        .width(Length::Fill)
        .style(move |t: &LauncherTheme| widget::container::Style {
            background: all_success.then_some(t.get_bg(Color::Dark)),
            border,
            ..Default::default()
        });

        widget::mouse_area(entry)
            .on_enter(TestSuiteMessage::RowHovered(name.to_owned()).into())
            .on_exit(TestSuiteMessage::RowUnhovered(name.to_owned()).into())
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

fn view_running_job(job: &RunningJob) -> Element<'_> {
    let content = column![widget::text(job.job.summary()).size(12)]
        .push_maybe(job.progress.as_ref().map(TestJobProgress::view))
        .spacing(4);

    let content = widget::container(content)
        .padding([4, 6])
        .width(Length::Fill)
        .style(|t: &LauncherTheme| t.style_container_sharp_box(0.0, Color::Dark));

    if let Some(message) = job.progress.as_ref().and_then(TestJobProgress::message) {
        tooltip(
            content,
            widget::text(message).size(12),
            Position::FollowCursor,
        )
        .into()
    } else {
        content.into()
    }
}

impl TestJobProgress {
    fn view(&self) -> Element<'static> {
        let (num, total) = self.num_and_total();
        view_progress_bar(num, total, Length::Fill, 8.0)
    }

    fn view_tiny(&self) -> Element<'static> {
        let (num, total) = self.num_and_total();
        view_progress_bar(num, total, Length::Fixed(48.0), 4.0)
    }

    fn num_and_total(&self) -> (f32, f32) {
        match self {
            Self::Download(bar) => (bar.num, DownloadProgress::total()),
            Self::Generic(bar) => (bar.num, GenericProgress::total()),
        }
    }

    fn message(&self) -> Option<&str> {
        match self {
            Self::Download(bar) => bar.message.as_deref(),
            Self::Generic(bar) => bar.message.as_deref(),
        }
    }
}

fn view_progress_bar(num: f32, total: f32, width: Length, height: f32) -> Element<'static> {
    widget::progress_bar(0.0..=total, num)
        .width(width)
        .height(height)
        .into()
}

fn view_status_box(
    loader: TestLoaders,
    active: bool,
    result: TestResult,
    running: bool,
) -> Element<'static> {
    let (background, text_color, border) = if running {
        (Color::Mid, Color::ExtraDark, iced::Border::default())
    } else {
        match result {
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
        }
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
