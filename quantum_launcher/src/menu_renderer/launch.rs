use cfg_if::cfg_if;
use frostmark::MarkWidget;
use iced::widget::{column, horizontal_space, row, text_editor, tooltip::Position, vertical_space};
use iced::{Alignment, Length, Padding, widget};
use ql_core::{Instance, InstanceKind, LAUNCHER_VERSION_NAME};

use crate::cli::EXPERIMENTAL_MMC_IMPORT;
use crate::config::sidebar::node_included;
use crate::menu_renderer::onboarding::x86_warning;
use crate::menu_renderer::{
    CTXI_SIZE, Column, FONT_MONO, barthin, ctx_button_icon, ctxbox, sidebar, tsubtitle,
    view_info_message,
};
use crate::state::{
    GameLogMessage, InstanceNotes, LaunchMessage, LaunchModal, LauncherSettingsTab,
    MainMenuMessage, NotesMessage, ShortcutMessage, SidebarMessage, SidebarScroll, WindowMessage,
};
use crate::{
    icons,
    menu_renderer::DISCORD,
    state::{
        AccountMessage, CreateInstanceMessage, InstanceLog, LaunchTab, Launcher,
        LauncherSettingsMessage, ManageModsMessage, MenuLaunch, Message, State, TestSuiteMessage,
    },
    stylesheet::{color::Color, styles::LauncherTheme, widgets::StyleButton},
};

use super::{Element, button_with_icon, shortcut_ctrl, tooltip};

pub const TAB_BUTTON_WIDTH: f32 = 64.0;

pub(super) fn import_description() -> widget::Row<'static, Message, LauncherTheme> {
    row![
        icons::upload_s(11),
        column![
            widget::text("Import Instance").size(13),
            widget::text("(MultiMC/Prism/QuantumLauncher...)")
                .size(10)
                .style(tsubtitle)
        ]
    ]
    .align_y(Alignment::Center)
    .spacing(10)
}

impl Launcher {
    pub fn view_main_menu<'element>(
        &'element self,
        menu: &'element MenuLaunch,
    ) -> Element<'element> {
        widget::stack!(
            widget::pane_grid(&menu.sidebar_grid_state, |_, is_sidebar, _| {
                widget::mouse_area(if *is_sidebar {
                    self.get_sidebar(menu)
                } else {
                    self.get_tab(menu)
                })
                .on_press(Message::CoreHideModal)
                .into()
            })
            .on_resize(5, |t| SidebarMessage::Resize(t.ratio).into())
        )
        .push_maybe(Self::sidebar_context_menu(menu))
        .push_maybe(self.sidebar_drag_tooltip(menu))
        .into()
    }

    fn get_tab<'a>(&'a self, menu: &'a MenuLaunch) -> Element<'a> {
        let decor = self.config.uses_system_decorations();

        let tab_body = if let Some(selected) = &self.selected_instance {
            match menu.tab {
                LaunchTab::Buttons => self.get_tab_main(menu, selected),
                LaunchTab::Log => self.get_tab_logs(menu, selected.kind).into(),
                LaunchTab::Edit => {
                    if let Some(menu) = &menu.edit_instance {
                        menu.view(selected, self.custom_jar.as_ref())
                    } else {
                        column![
                            "Error: This instance hadn't finished downloading, or files are missing\n(Couldn't read config.json)",
                            button_with_icon(icons::bin(), "Delete Instance", 16)
                                .on_press(Message::DeleteInstanceMenu)
                        ]
                        .padding(10)
                        .spacing(10)
                        .into()
                    }
                }
            }
        } else {
            column![
                widget::text(if self.instances.list_has_no_instances() {
                    "Click \"New\" to create your first Minecraft instance"
                } else {
                    "Select an instance"
                })
                .size(14)
                .style(|t: &LauncherTheme| t.style_text(Color::Mid))
            ]
            .push_maybe(cfg!(target_arch = "x86").then(x86_warning))
            .push(vertical_space())
            .push(get_footer_text())
            .padding(16)
            .spacing(10)
            .into()
        };

        let mmc_import = EXPERIMENTAL_MMC_IMPORT.read().unwrap();

        widget::stack!(
            column![
                menu.get_tab_selector(decor),
                widget::horizontal_rule(1).style(barthin)
            ]
            .push_maybe(crate::cli::is_test_mode().then(|| -> Element {
                widget::container(
                    button_with_icon(icons::wrench_s(12), "Return to Test Suite", 12)
                        .padding([4, 8])
                        .on_press(TestSuiteMessage::Open.into()),
                )
                .width(Length::Fill)
                .padding([7, 10])
                .style(|t: &LauncherTheme| t.style_container_sharp_box(0.0, Color::ExtraDark))
                .into()
            }))
            .push_maybe(
                menu.message
                    .as_ref()
                    .map(|n| view_info_message(n, MainMenuMessage::SetInfoMessage(None).into()))
            )
            .push(
                widget::container(tab_body)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(|t: &LauncherTheme| t.style_container_bg(0.0, None)),
            )
        )
        .push_maybe(if let Some(LaunchModal::InstanceOptions) = &menu.modal {
            Some(
                column![
                    vertical_space(),
                    ctxbox(
                        column![
                            // Not ready for production yet
                            // ctx_button_icon(icons::file_zip_s(CTXI_SIZE), "Export Instance")
                            //     .on_press(Message::ExportInstanceOpen),
                            ctx_button_icon(icons::file_gear_s(CTXI_SIZE), "Create Shortcut")
                                .on_press(ShortcutMessage::Open.into()),
                        ]
                        .push_maybe(mmc_import.then_some(widget::horizontal_rule(1)))
                        .push_maybe(mmc_import.then(|| {
                            widget::button(import_description())
                                .width(Length::Fill)
                                .style(|t: &LauncherTheme, s| {
                                    t.style_button(s, StyleButton::FlatDark)
                                })
                                .padding(2)
                                .on_press(CreateInstanceMessage::Import.into())
                        }))
                        .push(widget::horizontal_rule(1).style(barthin))
                        .push(
                            widget::button(
                                row![
                                    icons::file_s(CTXI_SIZE),
                                    widget::Space::with_width(10),
                                    widget::text("Open Launcher Log ").size(11),
                                    widget::text(if cfg!(target_os = "macos") {
                                        "(Cmd+`)"
                                    } else {
                                        "(Ctrl+`)"
                                    })
                                    .size(10)
                                    .style(tsubtitle),
                                ]
                                .align_y(Alignment::Center)
                            )
                            .width(Length::Fill)
                            .style(|t: &LauncherTheme, s| {
                                t.style_button(s, StyleButton::FlatDark)
                            })
                            .padding(2)
                            .on_press(Message::CoreLogToggle),
                        )
                        .spacing(4)
                    )
                    .width(190),
                    widget::Space::with_height(26)
                ]
                .padding(16),
            )
        } else {
            None
        })
        .into()
    }

    fn get_tab_main<'a>(&'a self, menu: &'a MenuLaunch, selected: &'a Instance) -> Element<'a> {
        let is_running = self.instances.is_running(selected);

        let main_buttons = row![
            if selected.is_server() {
                self.get_server_play_button(selected)
            } else {
                self.get_client_play_button(selected)
            },
            Self::get_mods_button(),
            Self::get_files_button(selected),
        ]
        .spacing(5)
        .wrap();

        let notes: Element = match &menu.notes {
            None => vertical_space().into(),
            Some(InstanceNotes::Viewing { content, .. }) if content.trim().is_empty() => {
                vertical_space().into()
            }
            Some(InstanceNotes::Viewing { mark_state, .. }) => widget::scrollable(
                column![MarkWidget::new(mark_state).heading_scale(0.7).text_size(14)].padding(5),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            Some(InstanceNotes::Editing { text_editor, .. }) => {
                return column![
                    widget::text("Editing Notes").size(20),
                    widget::text_editor(text_editor)
                        .size(14)
                        .height(Length::Fill)
                        .on_action(|a| NotesMessage::Edit(a).into()),
                    row![
                        button_with_icon(icons::floppydisk_s(14), "Save", 14)
                            .on_press(NotesMessage::SaveEdit.into()),
                        button_with_icon(icons::close_s(14), "Cancel", 14)
                            .on_press(NotesMessage::CancelEdit.into()),
                    ]
                    .spacing(5)
                ]
                .padding(10)
                .spacing(10)
                .into();
            }
        };

        let mut content = column![
            row![widget::text(selected.get_name()).font(FONT_MONO).size(20)]
                .push_maybe(is_running.then_some(icons::play_s(20)))
                .push_maybe(
                    is_running.then_some(
                        widget::text("Running...")
                            .size(16)
                            .style(tsubtitle)
                            .font(FONT_MONO)
                    )
                )
                .spacing(16)
                .align_y(Alignment::Center),
            main_buttons,
        ];

        if let Some(message) = self
            .library_recv
            .as_ref()
            .and_then(|n| n.message.as_deref())
        {
            content = content.push(widget::text(message).size(12).style(tsubtitle));
        }

        content
            .push(notes)
            .push(
                row![
                    row![
                        widget::button(icons::lines_s(10)).padding([5, 8]).on_press(
                            MainMenuMessage::Modal(Some(LaunchModal::InstanceOptions)).into()
                        ),
                        widget::button(
                            row![
                                icons::edit_s(10),
                                widget::text("Edit Notes").size(12).style(tsubtitle)
                            ]
                            .align_y(Alignment::Center)
                            .spacing(8),
                        )
                        .padding([4, 8])
                        .on_press(NotesMessage::OpenEdit.into()),
                    ]
                    .spacing(5),
                    get_footer_text(),
                ]
                .align_y(Alignment::End),
            )
            .padding(16)
            .spacing(10)
            .into()
    }

    fn get_mods_button() -> widget::Button<'static, Message, LauncherTheme> {
        button_with_icon(icons::download(), "Mods", 15)
            .on_press(ManageModsMessage::Open.into())
            .width(98)
    }

    fn get_tab_logs<'element>(
        &'element self,
        // TODO: wtf is this doing here
        _menu: &'element MenuLaunch,
        kind: InstanceKind,
    ) -> Column<'element> {
        const TEXT_SIZE: f32 = 12.0;

        let State::Launch(menu) = &self.state else {
            return get_no_logs_message();
        };
        let Some(log_state) = &menu.log_state else {
            return get_no_logs_message();
        };

        let Some(InstanceLog {
            log: log_data,
            has_crashed,
            command,
        }) = self
            .selected_instance
            .as_ref()
            .and_then(|selection| self.instances.logs_get(selection))
        else {
            return get_no_logs_message();
        };

        let log = widget::text_editor(&log_state.content)
            .font(FONT_MONO)
            .size(TEXT_SIZE)
            .height(Length::Fill)
            .on_action(|a| GameLogMessage::Action(a).into());

        let small_button = |i, t| button_with_icon(i, t, 12).padding([4, 8]);

        column![
            row![
                small_button(icons::file_s(12), "Copy Log").on_press(GameLogMessage::Copy.into()),
                small_button(icons::upload_s(12), "Share Logs (mclo.gs)").on_press_maybe(
                    (!log_data.is_empty() && !menu.is_uploading_mclogs)
                        .then_some(GameLogMessage::Upload.into())
                ),
                small_button(icons::discord_s(12), "Join Discord")
                    .on_press(Message::CoreOpenLink(DISCORD.to_owned())),
            ]
            .spacing(7)
            .wrap(),
            row![
                widget::text(" Having issues? Copy and send the game log for support")
                    .size(12)
                    .width(Length::Fill),
                widget::mouse_area(widget::container(icons::arrow_up_s(12))).on_press(
                    GameLogMessage::Action(text_editor::Action::Move(text_editor::Motion::PageUp))
                        .into()
                ),
                widget::mouse_area(widget::container(icons::arrow_down_s(12))).on_press(
                    Message::GameLog(GameLogMessage::Action(text_editor::Action::Move(
                        text_editor::Motion::PageDown
                    )))
                ),
            ]
        ]
        .push_maybe(
            has_crashed.then_some(
                widget::text!(
                    "The {} has crashed!",
                    match kind {
                        InstanceKind::Client => "game",
                        InstanceKind::Server => "server",
                    }
                )
                .size(18),
            ),
        )
        .push(log)
        .push_maybe(
            matches!(kind, InstanceKind::Server).then_some(
                widget::text_input("Enter command...", command)
                    .width(Length::Fill)
                    .on_input(Message::ServerCommandEdit)
                    .on_submit(Message::ServerCommandSubmit)
                    .width(190),
            ),
        )
        .padding(10)
        .spacing(5)
    }

    fn get_sidebar<'a>(&'a self, menu: &'a MenuLaunch) -> Element<'a> {
        let decor = self.config.uses_system_decorations();

        let search_query = match &menu.modal {
            Some(LaunchModal::SSearch(q)) => Some(q.trim()),
            _ => None,
        };

        let list = if let Some(sidebar) = &self.config.sidebar {
            let search = search_query
                .filter(|q| !q.is_empty())
                .map(|query| sidebar::NodeSearch {
                    query,
                    expanded: &menu.sidebar_search_expanded,
                });
            widget::column(sidebar.list.iter().filter_map(|node| {
                if let Some(search) = search
                    && !node_included(node, search.query)
                {
                    return None;
                }
                Some(self.get_node_rendered(menu, node, sidebar::NodeMode::InTree(0), search))
            }))
            .push(widget::Space::with_height(10))
        } else {
            let dots = ".".repeat((self.tick_timer % 3) + 1);
            column![widget::text!("Loading{dots}")].padding(10)
        };

        let list = column![
            widget::mouse_area(
                widget::scrollable(list)
                    .height(Length::Fill)
                    .style(LauncherTheme::style_scrollable_flat_extra_dark)
                    .id(widget::scrollable::Id::new("MenuLaunch:sidebar"))
                    .on_scroll(|n| {
                        let remaining = n.content_bounds().height - n.bounds().height;
                        SidebarMessage::Scroll(SidebarScroll {
                            remaining,
                            offset: n.absolute_offset().y,
                            bounds: Some(n.bounds()),
                        })
                        .into()
                    })
            )
            .on_right_press(
                MainMenuMessage::Modal(Some(LaunchModal::SCtxMenu(
                    None,
                    self.window_state.mouse_pos
                )))
                .into()
            )
            .on_press(SidebarMessage::DragDrop(None).into()),
            widget::horizontal_rule(1).style(|t: &LauncherTheme| t.style_rule(Color::Dark, 1)),
            self.get_accounts_bar(),
        ]
        .spacing(5)
        .width(Length::Fill);

        let search = if let Some(LaunchModal::SSearch(search)) = &menu.modal {
            let count = self
                .config
                .sidebar
                .as_ref()
                .map_or(0, |s| s.search_count(search));
            Some(
                column![
                    search_input(search),
                    widget::text!(" {} results found", count)
                        .size(10)
                        .style(|t: &LauncherTheme| t.style_text(Color::Mid)),
                ]
                .padding([5, 4])
                .spacing(4),
            )
        } else {
            None
        };

        widget::container(
            column![
                row![
                    get_sidebar_new_button(),
                    get_sidebar_search_button(search.is_some()),
                    get_sidebar_new_folder_button(),
                    get_sidebar_settings_button()
                ]
                .padding(3)
                .spacing(3)
            ]
            .push_maybe(search)
            .push(list),
        )
        .height(Length::Fill)
        .style(move |t: &LauncherTheme| {
            t.style_container_bg_semiround(
                [!decor, false, false, false],
                Some((Color::ExtraDark, 1.0)),
            )
        })
        .into()
    }

    pub(super) fn get_running_icon(
        &self,
        name: &str,
        kind: InstanceKind,
    ) -> Option<widget::Row<'static, Message, LauncherTheme>> {
        if self.instances.is_running(&Instance::new(name, kind)) {
            Some(row![
                horizontal_space(),
                icons::play_s(12),
                widget::Space::with_width(16),
            ])
        } else {
            None
        }
    }

    fn get_accounts_bar(&self) -> Element<'_> {
        let dropdown: Element = widget::pick_list(
            self.accounts.ui_dropdown(),
            Some(&self.accounts.selected),
            |n| AccountMessage::Selected(n).into(),
        )
        .width(Length::Fill)
        .into();

        column![
            row![widget::text(" Accounts:").size(14).width(Length::Fill)].push_maybe(
                (!self.accounts.has_selected_offline()).then_some(
                    widget::button(widget::text("Logout").size(11))
                        .padding(3)
                        .on_press(AccountMessage::LogoutCheck.into())
                        .style(|n: &LauncherTheme, status| n
                            .style_button(status, StyleButton::FlatExtraDark))
                )
            ),
            dropdown
        ]
        .push_maybe(
            self.accounts.has_selected_offline().then_some(
                widget::text_input("Enter username...", &self.config.username)
                    .on_input(|t| MainMenuMessage::UsernameSet(t).into())
                    .width(Length::Fill),
            ),
        )
        .padding(Padding::from(5).top(0).bottom(7))
        .spacing(5)
        .into()
    }

    fn get_client_play_button(
        &'_ self,
        selected: &Instance,
    ) -> widget::Tooltip<'_, Message, LauncherTheme> {
        let play_button = button_with_icon(icons::play(), "Play", 16).width(98);
        let is_offline = self.accounts.has_selected_offline();

        if self.config.username.is_empty() && is_offline {
            tooltip(play_button, "Username is empty!", Position::Bottom)
        } else if self.config.username.contains(' ') && is_offline {
            tooltip(play_button, "Username contains spaces!", Position::Bottom)
        } else if self.instances.is_running(selected) {
            tooltip(
                button_with_icon(icons::play(), "Kill", 16)
                    .on_press(LaunchMessage::Kill.into())
                    .width(98),
                shortcut_ctrl("Backspace"),
                Position::Bottom,
            )
        } else if self.is_launching_game {
            tooltip(
                button_with_icon(icons::play(), "...", 16).width(98),
                "Launching game...",
                Position::Bottom,
            )
        } else {
            tooltip(
                play_button.on_press(LaunchMessage::Start.into()),
                shortcut_ctrl("Enter"),
                Position::Bottom,
            )
        }
    }

    fn get_files_button(
        selected_instance: &Instance,
    ) -> widget::Button<'_, Message, LauncherTheme> {
        button_with_icon(icons::folder(), "Files", 16)
            .on_press(Message::CoreOpenPath(
                selected_instance.get_dot_minecraft_path(),
            ))
            .width(97)
    }

    fn get_server_play_button(
        &self,
        selected: &Instance,
    ) -> widget::Tooltip<'_, Message, LauncherTheme> {
        if self.instances.is_running(selected) {
            tooltip(
                button_with_icon(icons::play(), "Stop", 16)
                    .width(98)
                    .on_press(LaunchMessage::Kill.into()),
                shortcut_ctrl("Escape"),
                Position::Bottom,
            )
        } else if self.is_launching_game {
            tooltip(
                button_with_icon(icons::play(), "...", 16).width(98),
                "Starting server...",
                Position::Bottom,
            )
        } else {
            tooltip(
                button_with_icon(icons::play(), "Start", 16)
                    .width(98)
                    .on_press(LaunchMessage::Start.into()),
                "By starting the server, you agree to the EULA",
                Position::Bottom,
            )
        }
    }
}

fn search_input(search: &str) -> widget::Stack<'_, Message, LauncherTheme> {
    widget::stack!(
        widget::text_input("Type to search...", search)
            .on_input(|s| MainMenuMessage::Modal(Some(LaunchModal::SSearch(s))).into())
            .on_submit(MainMenuMessage::SearchSubmit.into())
            .size(14)
            .padding([4, 8]),
        column![
            widget::Row::new()
                .push_maybe((!search.is_empty()).then(|| {
                    widget::button(icons::close_s(10))
                        .padding([3, 6])
                        .style(move |n, status| n.style_button(status, StyleButton::RoundDark))
                        .on_press(
                            MainMenuMessage::Modal(Some(LaunchModal::SSearch(String::new())))
                                .into(),
                        )
                }))
                .align_y(Alignment::Center)
                .height(Length::Fill)
        ]
        .padding(2)
        .width(Length::Fill)
        .align_x(Alignment::End)
    )
}

fn get_sidebar_settings_button() -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(icons::gear_s(14))
        .padding([4, 8])
        .style(move |n, status| n.style_button(status, StyleButton::RoundDark))
        .on_press(LauncherSettingsMessage::Open(LauncherSettingsTab::default()).into())
}

fn get_sidebar_new_folder_button() -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(widget::stack!(
        icons::folder_s(14).width(Length::Fill).height(Length::Fill),
        row![
            icons::new_s(6)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::End)
        ]
        .padding(iced::Padding::new(0.0).right(1.0)) // Fix edge pixel being cut off
    ))
    .width(28)
    .height(26)
    .padding([2, 4])
    .style(move |t: &LauncherTheme, status| t.style_button(status, StyleButton::RoundDark))
    .on_press(SidebarMessage::NewFolder(None).into())
}

fn get_sidebar_search_button(
    is_searching: bool,
) -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(icons::search_s(14))
        .padding([4, 8])
        .style(move |n, status| {
            n.style_button(
                status,
                if is_searching {
                    StyleButton::Round
                } else {
                    StyleButton::RoundDark
                },
            )
        })
        .on_press(if is_searching {
            MainMenuMessage::Modal(None).into()
        } else {
            Message::Multiple(vec![
                MainMenuMessage::Modal(Some(LaunchModal::SSearch(String::new()))).into(),
                Message::CoreFocusNext,
            ])
        })
}

impl MenuLaunch {
    fn get_tab_selector(&'_ self, decor: bool) -> Element<'_> {
        let tab_bar = row![widget::Space::with_width(5)]
            .extend(
                [LaunchTab::Buttons, LaunchTab::Edit, LaunchTab::Log]
                    .into_iter()
                    .map(|n| render_tab_button(n, decor, self)),
            )
            // .push_maybe(window_handle_buttons)
            // .height(tab_height(decor) + decorh(decor))
            .width(Length::Fill)
            .align_y(Alignment::End)
            .wrap();

        widget::mouse_area(
            widget::container(tab_bar)
                .width(Length::Fill)
                .style(move |n| {
                    n.style_container_bg_semiround(
                        [false, !decor, false, false],
                        Some((Color::ExtraDark, 1.0)),
                    )
                }),
        )
        .on_press(WindowMessage::Dragged.into())
        .into()
    }
}

fn render_tab_button(tab: LaunchTab, decor: bool, menu: &'_ MenuLaunch) -> Element<'_> {
    let padding = Padding {
        top: 4.0,
        right: 5.0,
        bottom: if decor { 5.0 } else { 7.0 },
        left: 5.0,
    };

    let txt = widget::text(tab.to_string())
        .size(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::End);

    let is_warn = if let LaunchTab::Log = tab {
        menu.message
            .as_ref()
            .is_some_and(|n| n.text.contains("crashed!"))
    } else {
        false
    };

    widget::button(txt)
        .style(move |n: &LauncherTheme, status| {
            let shape = [!decor, !decor, false, false];
            n.style_button(
                status,
                if is_warn {
                    StyleButton::SemiWarnExtraDark(shape)
                } else {
                    StyleButton::SemiExtraDark(shape)
                },
            )
        })
        .on_press_maybe((menu.tab != tab).then_some(MainMenuMessage::ChangeTab(tab).into()))
        .width(TAB_BUTTON_WIDTH)
        .height(if decor { 31.0 } else { 28.0 })
        .padding(padding)
        .into()
}

fn get_no_logs_message<'a>() -> Column<'a> {
    const BASE_MESSAGE: &str = "No logs found";

    column![widget::text(BASE_MESSAGE).style(|t: &LauncherTheme| t.style_text(Color::Mid))]
        // WARN: non x86_64
        .push_maybe(cfg!(not(target_arch = "x86_64")).then_some(widget::text(
            "This version is experimental. If you want to get help join our discord",
        )))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(10)
        .spacing(10)
}

fn get_footer_text() -> widget::Row<'static, Message, LauncherTheme> {
    cfg_if! (
        if #[cfg(feature = "simulate_linux_arm64")] {
            let subtext = "(Simulating Linux aarch64)";
        } else if #[cfg(feature = "simulate_linux_arm32")] {
            let subtext = "(Simulating Linux arm32)";
        } else if #[cfg(feature = "simulate_macos_arm64")] {
            let subtext = "(Simulating macOS aarch64)";
        } else if #[cfg(target_arch = "aarch64")] {
            let subtext = "A Minecraft Launcher by Mrmayman\n(Running on aarch64)";
        } else if #[cfg(target_arch = "arm")] {
            let subtext = "A Minecraft Launcher by Mrmayman\n(Running on arm32)";
        } else if #[cfg(target_arch = "x86")] {
            let subtext = "You are running the 32 bit version.\nTry using the 64 bit version if possible.";
        } else {
            let subtext = "A Minecraft Launcher by Mrmayman";
        }
    );

    row![
        horizontal_space(),
        column![
            widget::text(constcat::concat!(
                "QuantumLauncher v",
                LAUNCHER_VERSION_NAME
            ))
            .size(12)
            .style(|t: &LauncherTheme| t.style_text(Color::Mid)),
            widget::text(subtext)
                .size(10)
                .style(|t: &LauncherTheme| t.style_text(Color::Mid)),
        ]
        .align_x(Alignment::End)
    ]
}

fn get_sidebar_new_button() -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(
        row![icons::new_s(13), widget::text("New").size(14)]
            .align_y(Alignment::Center)
            .spacing(8),
    )
    .padding([4, 10])
    .style(move |n, status| n.style_button(status, StyleButton::RoundDark))
    .on_press(Message::CreateInstance(CreateInstanceMessage::ScreenOpen(
        InstanceKind::Client,
    )))
    .width(Length::Fill)
}
