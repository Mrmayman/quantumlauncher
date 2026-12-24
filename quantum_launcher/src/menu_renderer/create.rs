use std::collections::HashSet;

use iced::{
    Alignment, Length, Padding,
    widget::{self, column, row, tooltip::Position},
};
use ql_core::{InstanceKind, ListEntryKind, Loader};

use crate::{
    cli::{EXPERIMENTAL_MMC_IMPORT, EXPERIMENTAL_SERVERS},
    icons,
    menu_renderer::{
        Column, Element, FONT_DEFAULT_BOLD, back_to_launch_screen, barthin, button_with_icon,
        checkered_list, dots, fabric::version_picker, launch::import_description, shortcut_ctrl,
        sidebar_button, tooltip, tsubtitle,
    },
    state::{
        CreateInstanceFabricVersions, CreateInstanceMessage, CreateInstanceTab, MenuCreateInstance,
        MenuCreateInstanceChoosing, Message,
    },
    stylesheet::{color::Color, styles::LauncherTheme, widgets::StyleButton},
};

impl MenuCreateInstance {
    pub fn view(&self, existing_instances: Option<&[String]>, timer: usize) -> Element<'_> {
        match self {
            MenuCreateInstance::Choosing(menu) => menu.view(existing_instances, timer).into(),
            MenuCreateInstance::DownloadingInstance(progress, kind, loader) => column![
                widget::text!(
                    "Downloading {}...",
                    match kind {
                        InstanceKind::Server => "Server",
                        InstanceKind::Client => "Instance",
                    }
                )
                .size(20),
                progress.view()
            ]
            .push_maybe(
                loader
                    .loader
                    .not_vanilla()
                    .map(|n| widget::text!("To install: {n}").size(14)),
            )
            .padding(10)
            .spacing(5)
            .into(),
            MenuCreateInstance::ImportingInstance(progress) => column![
                widget::text("Importing Instance...").size(20),
                progress.view()
            ]
            .padding(10)
            .spacing(5)
            .into(),
        }
    }
}

impl MenuCreateInstanceChoosing {
    fn view(
        &self,
        existing_instances: Option<&[String]>,
        timer: usize,
    ) -> widget::PaneGrid<'_, Message, LauncherTheme> {
        widget::pane_grid(&self.sidebar_grid_state, |_, is_sidebar, _| {
            if *is_sidebar {
                self.get_sidebar_contents(timer).into()
            } else {
                self.get_main_page(existing_instances).into()
            }
        })
        .on_resize(10, |t| CreateInstanceMessage::SidebarResize(t.ratio).into())
    }

    fn get_sidebar_contents(&self, timer: usize) -> widget::Container<'_, Message, LauncherTheme> {
        fn side_box<'a>(
            e: impl Into<Element<'a>>,
        ) -> widget::Container<'a, Message, LauncherTheme> {
            widget::container(e)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|t: &LauncherTheme| t.style_container_sharp_box(0.0, Color::ExtraDark))
        }

        let header = self.get_sidebar_header();

        let versions = match &self.list {
            Ok(Some(v)) => v,
            Ok(None) => {
                return side_box(
                    column![
                        header,
                        widget::text!("Loading versions{}", dots(timer))
                            .style(tsubtitle)
                            .size(12)
                    ]
                    .spacing(10)
                    .padding(10),
                );
            }
            Err(err) => {
                let err_box = widget::container(
                    column![
                        row![icons::warn(), widget::text(err)].spacing(10),
                        widget::text!(
                            "Press {} ` to open logs\nfor more info",
                            if cfg!(target_os = "macos") {
                                "Cmd"
                            } else {
                                "Ctrl"
                            }
                        )
                        .size(12)
                        .style(tsubtitle)
                    ]
                    .spacing(10),
                )
                .padding(10);

                return side_box(column![header, err_box].spacing(10).padding(10));
            }
        };

        let versions_iter = versions
            .iter()
            .filter(|n| n.supports_server || !matches!(self.kind, InstanceKind::Server))
            .filter(|n| self.selected_categories.contains(&n.kind))
            .filter(|n| {
                self.search_box.trim().is_empty()
                    || n.name
                        .to_lowercase()
                        .contains(&self.search_box.trim().to_lowercase())
            });

        side_box(
            column![
                column![header].padding(10),
                widget::scrollable(widget::column(versions_iter.map(|n| {
                    let label = widget::text(&n.name).size(14).style(|t: &LauncherTheme| {
                        t.style_text(if n.kind == ListEntryKind::Snapshot {
                            Color::Mid
                        } else {
                            Color::Light
                        })
                    });

                    sidebar_button(
                        n,
                        &self.selected_version,
                        label,
                        CreateInstanceMessage::VersionSelected(n.clone()).into(),
                    )
                    .into()
                })))
                .spacing(0)
                .style(LauncherTheme::style_scrollable_flat_extra_dark)
                .height(Length::Fill)
                .id(widget::scrollable::Id::new("MenuCreateInstance:sidebar"))
            ]
            .padding(iced::Padding::new(0.0).right(5.0)),
        )
    }

    fn get_sidebar_header(&self) -> Column<'_> {
        let pb = [4, 10];

        let back_button = button_with_icon(icons::back_s(12), "Back", 13)
            .padding(pb)
            .style(|t: &LauncherTheme, s| t.style_button(s, StyleButton::RoundDark))
            .on_press(back_to_launch_screen(None));

        let enabled_servers = EXPERIMENTAL_SERVERS.read().is_ok_and(|n| *n);

        column![
            back_button,
            widget::text_input("Search...", &self.search_box)
                .size(14)
                .on_input(|t| CreateInstanceMessage::SearchInput(t).into())
                .on_submit(CreateInstanceMessage::SearchSubmit.into()),
        ]
        .push_maybe(
            (!self.search_box.trim().is_empty())
                .then_some(widget::text("Search Results:").style(tsubtitle).size(12)),
        )
        .push_maybe(enabled_servers.then(|| {
            let radio = |l, v| {
                widget::radio(l, v, Some(self.kind), |t| {
                    CreateInstanceMessage::ChangeKind(t).into()
                })
                .spacing(4)
                .size(12)
                .text_size(12)
            };
            row![
                widget::text("Create:").size(12),
                radio("Instance", InstanceKind::Client),
                radio("Server", InstanceKind::Server)
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .wrap()
        }))
        .spacing(7)
    }

    fn get_main_page(&self, existing_instances: Option<&[String]>) -> Element<'_> {
        let tab_body = match self.tab {
            CreateInstanceTab::Details => self.get_details_tab(existing_instances),
            CreateInstanceTab::Advanced => self.get_advanced_tab(),
        };

        let mut page = column![
            self.get_tab_selector(),
            widget::horizontal_rule(1).style(barthin),
            tab_body,
        ];

        if self.tab == CreateInstanceTab::Details {
            page = page
                .push(widget::horizontal_rule(1).style(barthin))
                .push(Self::get_version_filters(&self.selected_categories));
        }

        widget::container(page)
            .style(|t: &LauncherTheme| t.style_container_bg(0.0, None))
            .into()
    }

    fn get_tab_selector(&self) -> Element<'_> {
        let tab_bar = row![widget::Space::with_width(5)]
            .extend(
                [CreateInstanceTab::Details, CreateInstanceTab::Advanced]
                    .into_iter()
                    .map(|n| self.render_tab_button(n)),
            )
            .width(Length::Fill)
            .align_y(Alignment::End)
            .wrap();

        widget::container(tab_bar)
            .width(Length::Fill)
            .style(|n: &LauncherTheme| {
                n.style_container_bg_semiround(
                    [false, true, false, false],
                    Some((Color::ExtraDark, 1.0)),
                )
            })
            .into()
    }

    fn render_tab_button(&self, tab: CreateInstanceTab) -> Element<'_> {
        let padding = Padding {
            top: 4.0,
            right: 10.0,
            bottom: 7.0,
            left: 10.0,
        };

        let txt = widget::text(tab.to_string())
            .size(12)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::End);

        widget::button(txt)
            .style(move |n: &LauncherTheme, status| {
                n.style_button(status, StyleButton::SemiExtraDark([false; 4]))
            })
            .on_press_maybe(
                (self.tab != tab).then_some(CreateInstanceMessage::TabChanged(tab).into()),
            )
            .height(28.0)
            .padding(padding)
            .into()
    }

    fn get_details_tab(&self, existing_instances: Option<&[String]>) -> Element<'_> {
        let already_exists = existing_instances.is_some_and(|n| {
            n.contains(&self.instance_name)
                || (self.instance_name.is_empty() && n.contains(&self.selected_version.name))
        });

        let mmc_import = EXPERIMENTAL_MMC_IMPORT.read().unwrap();

        let loader_pill = |loader: Loader| -> widget::Button<'static, Message, LauncherTheme> {
            let is_selected = self.loader.loader == loader;
            let label = if loader.is_vanilla() {
                "None".to_owned()
            } else {
                loader.to_string()
            };
            widget::button(widget::text(label).size(12))
                .padding([3, 7])
                .style(move |t: &LauncherTheme, s| {
                    let mut style = t.style_button(
                        s,
                        if is_selected {
                            StyleButton::Round
                        } else {
                            StyleButton::RoundDark
                        },
                    );
                    if is_selected {
                        style.border.color = t.get(Color::Mid);
                        style.border.width = 1.0;
                    }
                    style
                })
                .on_press(CreateInstanceMessage::ChangeLoader(loader).into())
        };

        let mut loaders = vec![
            Loader::Vanilla,
            Loader::Fabric,
            Loader::Quilt,
            Loader::Forge,
            Loader::NeoForge,
        ];
        match self.kind {
            InstanceKind::Client => loaders.push(Loader::OptiFine),
            InstanceKind::Server => loaders.push(Loader::Paper),
        }

        column![
            widget::scrollable(column![
                row![
                    widget::rich_text!(widget::span(format!("Create {}", match self.kind {
                       InstanceKind::Client => "Instance",
                       InstanceKind::Server => "Server",
                   }))).font(FONT_DEFAULT_BOLD)
                   .size(20).width(Length::Fill),
                ]
                .push_maybe(mmc_import.then_some(tooltip(
                   widget::button(import_description())
                       .padding([4, 8])
                       .on_press(CreateInstanceMessage::Import.into()),
                   widget::text("Import Instance... (VERY EXPERIMENTAL right now)").size(14),
                   Position::Top
                ))),
                row![
                   widget::text("Name:").size(14),
                   match self.kind {
                       InstanceKind::Server => widget::text_input(&format!("{} server", self.selected_version.name), &self.instance_name),
                       InstanceKind::Client => widget::text_input(&self.selected_version.name, &self.instance_name),
                   }.size(14)
                   .on_input(|n| CreateInstanceMessage::NameInput(n).into())
                ].spacing(10).align_y(Alignment::Center),
                row![
                    widget::text("Loader:").size(14),
                    row(loaders.into_iter().map(|n| loader_pill(n).into()))
                       .spacing(5)
                       .align_y(Alignment::Center)
                       .wrap()
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                widget::text("To sideload custom JARs, create an instance with a similar version, then go to Edit->Custom Jar File")
                    .size(12)
                    .style(|t: &LauncherTheme| t.style_text(Color::Mid)),
            ]
            .spacing(8)
            .padding(16)
            .push_maybe({
               let real_platform = if cfg!(target_arch = "x86") { "x86_64" } else { "aarch64" };
               cfg!(target_pointer_width = "32").then_some(column![
                   // WARN: 32-bit
                   widget::text("Minecraft 1.20.5 and above dropped support for 32-bit systems.").size(20),
                   widget::text!("If your computer isn't outdated, you might have wanted to download QuantumLauncher 64 bit ({real_platform})"),
               ])
            }))
            .height(Length::Fill)
            .width(Length::Fill)
            .style(|t: &LauncherTheme, s| t.style_scrollable_transparent(s))
        ]
        .push(row![
            widget::horizontal_space(),
            get_create_button(already_exists),
        ].padding(10))
        .into()
    }

    fn get_advanced_tab(&self) -> Element<'_> {
        let mut items: Vec<Element<'_>> = Vec::new();

        if matches!(self.kind, InstanceKind::Client) {
            items.push(
                column![
                    widget::checkbox("Download assets?", self.download_assets)
                        .text_size(14)
                        .size(14)
                        .on_toggle(|t| Message::CreateInstance(
                            CreateInstanceMessage::ChangeAssetToggle(t)
                        )),
                    widget::text(
                        "If disabled, creating instance will be MUCH faster\nbut no sound or music will play"
                    )
                    .size(12)
                    .style(tsubtitle),
                ]
                .spacing(5)
                .into(),
            );
        }

        if matches!(self.loader.loader, Loader::Fabric | Loader::Quilt) {
            items.push(self.get_fabric_options());
        }

        if items.is_empty() {
            items.push(
                widget::text("No advanced options available.")
                    .size(14)
                    .style(tsubtitle)
                    .into(),
            );
        }

        widget::scrollable(checkered_list(items))
            .spacing(1)
            .height(Length::Fill)
            .into()
    }

    fn get_fabric_options(&self) -> Element<'_> {
        let is_quilt = matches!(self.loader.loader, Loader::Quilt);
        let loader_name = if is_quilt { "Quilt" } else { "Fabric" };

        let CreateInstanceFabricVersions::Loaded { list, .. } = &self.fabric_versions else {
            let text = match &self.fabric_versions {
                CreateInstanceFabricVersions::Error { err, .. } => {
                    format!("Failed to load {loader_name} versions:\n{err}")
                }
                _ => format!("Loading {loader_name} versions..."),
            };
            return column![widget::text(text).size(14)].into();
        };

        if list.is_unsupported() {
            return column![
                widget::text!("{loader_name} is unsupported for this Minecraft version.").size(14)
            ]
            .into();
        }

        let picker = version_picker(
            list,
            self.loader.fabric_backend,
            self.loader.fabric_version.as_deref(),
            None,
            |b| CreateInstanceMessage::FabricBackendChanged(b).into(),
            |n| CreateInstanceMessage::FabricVersionSelected(n.loader.version).into(),
        );

        column![widget::text!("{loader_name} Version").size(16), picker]
            .spacing(5)
            .into()
    }

    fn get_version_filters(selected_categories: &HashSet<ListEntryKind>) -> Column<'static> {
        let list = widget::row(ListEntryKind::ALL.iter().map(|kind| {
            let is_selected = selected_categories.contains(kind);
            widget::button(widget::text(kind.to_string()).size(12))
                .padding([3, 7])
                .style(move |t: &LauncherTheme, s| {
                    t.style_button(
                        s,
                        if is_selected {
                            StyleButton::Round
                        } else {
                            StyleButton::RoundDark
                        },
                    )
                })
                .on_press(CreateInstanceMessage::CategoryToggle(*kind).into())
                .into()
        }))
        .spacing(5)
        .wrap();

        let some_versions_are_hidden = (selected_categories.len() != ListEntryKind::ALL.len())
            .then_some(
                widget::text!(
                    "Some versions are hidden {}",
                    if selected_categories.contains(&ListEntryKind::Release) {
                        ""
                    } else {
                        "(!)"
                    }
                )
                .size(11)
                .style(tsubtitle),
            );

        column![
            row![
                icons::filter_s(12).style(|t: &LauncherTheme| t.style_text(Color::Mid)),
                widget::text("Version Types").size(12).style(tsubtitle),
                widget::horizontal_space(),
            ]
            .push_maybe(some_versions_are_hidden)
            .spacing(6)
            .align_y(Alignment::Center),
            list
        ]
        .spacing(8)
        .padding(10)
    }
}

fn get_create_button(already_exists: bool) -> widget::Tooltip<'static, Message, LauncherTheme> {
    let create_button = button_with_icon(icons::new(), "Create", 16)
        .on_press_maybe((!already_exists).then_some(CreateInstanceMessage::Start.into()));

    if already_exists {
        tooltip(
            create_button,
            "An instance with that name already exists!",
            Position::FollowCursor,
        )
    } else {
        tooltip(create_button, shortcut_ctrl("Enter"), Position::Bottom)
    }
}
