use std::collections::HashSet;

use iced::{
    Alignment, Length,
    widget::{self, column, row},
};
use ql_mod_manager::store::SelectedMod;

use crate::{
    icons,
    menu_renderer::{
        Element, FONT_MONO, back_button, barthin, button_with_icon, tooltip, tsubtitle,
    },
    state::{
        DirEntryNode, EditPresetsMessage, ExportField, ExportFields, ExportFormat, ImageState,
        ManageModsMessage, MenuEditPresets, MenuRecommendedMods, Message, ModListEntry,
        OverwriteAction, PresetsTab, PresetsViewStyle, SelectedState,
    },
    stylesheet::{color::Color, styles::LauncherTheme, widgets::StyleButton},
};

impl MenuEditPresets {
    pub fn view<'a>(&'a self, images: &'a ImageState) -> Element<'a> {
        match self {
            MenuEditPresets::Loading(t) => widget::column![widget::text(*t).size(20)]
                .padding(10)
                .into(),
            MenuEditPresets::Installing(progress) => widget::column!(
                widget::text("Importing Mods...").size(20),
                progress.view(),
                widget::text("Check debug log (at the bottom) for more info")
                    .size(12)
                    .style(tsubtitle),
            )
            .padding(10)
            .spacing(10)
            .into(),
            MenuEditPresets::Selecting {
                mods_selected,
                mods_selected_state,
                mods_entries,
                mc_dir_entries,
                mc_dir_selected,
                mc_dir_selected_state,
                format,
                fields,
                left_tab,
                view_style,
                dir_view_style,
                search,
                dir_search,
                show_missing_required,
                panes,
                panes_split: _,
                overwrite_prompt,
                drag_and_drop_hovered,
            } => {
                let selected_text = |len| {
                    widget::text!("{len} selected")
                        .size(12)
                        .style(tsubtitle)
                };

                let build_mods_panel = || -> Element<'_> {
                    let mods_list: Element<'_> = match *view_style {
                        PresetsViewStyle::Grid => {
                            entry_list(
                                mods_entries,
                                |entry| name_matches(entry.name(), search),
                                |entry| get_mod_entry(mods_selected, images, entry),
                            )
                            .into()
                        }
                        PresetsViewStyle::List => widget::scrollable(
                            widget::column(
                                mods_entries
                                    .iter()
                                    .filter(|entry| name_matches(entry.name(), search))
                                    .map(|entry| get_mod_entry(mods_selected, images, entry)),
                            )
                            .padding(10)
                            .spacing(5),
                        )
                        .style(|t: &LauncherTheme, s| t.style_scrollable_flat_extra_dark(s))
                        .height(Length::Fill)
                        .into(),
                    };

                    let mods_body: Element<'_> = column![
                        row![
                            select_all_button(*mods_selected_state, false)
                                .on_press(EditPresetsMessage::ModSelectAll.into()),
                            selected_text(mods_selected.len()),
                            search_input(false, search),
                            view_style_toggle(false, *view_style == PresetsViewStyle::Grid),
                        ]
                        .spacing(10)
                        .padding([5, 10])
                        .align_y(Alignment::Center),
                        widget::horizontal_rule(1).style(barthin),
                        mods_list,
                    ]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into();

                    let side_body: Element<'_> = match *left_tab {
                        PresetsTab::Mods => mods_body,
                        PresetsTab::ResourcePacks | PresetsTab::Shaders | PresetsTab::Worlds => {
                            let folder = match *left_tab {
                                PresetsTab::ResourcePacks => "resourcepacks",
                                PresetsTab::Shaders => "shaderpacks",
                                _ => "saves",
                            };
                            let prefix = format!("{folder}/");
                            let count =
                                mc_dir_selected.iter().filter(|p| p.starts_with(&prefix)).count();
                            let enabled = mc_dir_selected.contains(folder);
                            let children: &[DirEntryNode] = mc_dir_entries
                                .iter()
                                .find(|n| n.path == folder)
                                .map(|n| n.children.as_slice())
                                .unwrap_or(&[]);

                            let style = *view_style;

                            let list: Element<'_> = match style {
                                PresetsViewStyle::List => widget::scrollable(
                                    widget::column(
                                        children
                                            .iter()
                                            .filter(|c| name_matches(&c.name, search))
                                            .map(|c| dir_entry_view(c, mc_dir_selected, enabled)),
                                    )
                                    .padding(10)
                                    .spacing(5),
                                )
                                .style(|t: &LauncherTheme, s| t.style_scrollable_flat_extra_dark(s))
                                .height(Length::Fill)
                                .into(),
                                PresetsViewStyle::Grid => {
                                    entry_list(
                                        &children,
                                        |c| name_matches(&c.name, search),
                                        move |c| dir_entry_view(c, mc_dir_selected, enabled),
                                    )
                                    .into()
                                }
                            };

                            let mut header: Vec<Element<'_>> = vec![
                                select_all_button(
                                    SelectedState::compute(count, children.len()),
                                    false,
                                )
                                .on_press(EditPresetsMessage::TabSelectAll(*left_tab).into())
                                .into(),
                                selected_text(count).into(),
                                search_input(false, search).into(),
                            ];
                            header.push(view_style_toggle(false, *view_style == PresetsViewStyle::Grid));

                            column![
                                widget::row(header)
                                    .spacing(10)
                                    .padding([5, 10])
                                    .align_y(Alignment::Center),
                                widget::horizontal_rule(1).style(barthin),
                                list,
                            ]
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .into()
                        }
                    };

                    column![presets_tabs(*left_tab, mc_dir_selected), side_body]
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                };

                let build_dir_panel = || -> Element<'_> {
                    let folder_list: Element<'_> = match *dir_view_style {
                        PresetsViewStyle::List => widget::scrollable(
                            widget::column(
                                mc_dir_entries
                                    .iter()
                                    .filter(|n| name_matches(&n.name, dir_search))
                                    .map(|n| dir_entry_view(n, mc_dir_selected, true)),
                            )
                            .padding(10)
                            .spacing(5),
                        )
                        .style(|t: &LauncherTheme, s| t.style_scrollable_flat_extra_dark(s))
                        .height(Length::Fill)
                        .into(),
                        PresetsViewStyle::Grid => {
                            entry_list(
                                mc_dir_entries,
                                |n| name_matches(&n.name, dir_search),
                                |n| dir_entry_view(n, mc_dir_selected, true),
                            )
                            .into()
                        }
                    };

                    column![
                        widget::row![widget::text(".minecraft folder").size(13)]
                            .spacing(4)
                            .padding([9, 10]),
                        row![
                            select_all_button(*mc_dir_selected_state, false)
                                .on_press(EditPresetsMessage::DirSelectAll.into()),
                            selected_text(mc_dir_selected.len()),
                            search_input(true, dir_search),
                            view_style_toggle(true, *dir_view_style == PresetsViewStyle::Grid),
                        ]
                        .spacing(8)
                        .padding([5, 10])
                        .align_y(Alignment::Center),
                        widget::horizontal_rule(1).style(barthin),
                        folder_list,
                    ]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
                };

                let p_main = column![
                    top_bar(),
                    widget::horizontal_rule(1).style(barthin),

                    widget::container(
                        widget::container(
                            column![
                                get_format_selector(*format),
                                get_export_fields(*format, fields, *show_missing_required),
                            ]
                            .spacing(4)
                        )
                        .style(ql_box_style)
                        .padding(iced::Padding {
                            top: 5.0,
                            right: 2.5,
                            bottom: 5.0,
                            left: 2.5,
                        })
                        .width(Length::Fill),
                    )
                    .style(|_| widget::container::Style::default())
                    .padding(2)
                    .width(Length::Fill),

                    widget::pane_grid(panes, |_, is_mods, _| {
                        let panel: Element<'_> = if *is_mods {
                            build_mods_panel()
                        } else {
                            build_dir_panel()
                        };
                        let top = if *is_mods { 5.0 } else { 3.0 };
                        let panel = widget::container(panel)
                            .style(|_| widget::container::Style::default())
                            .padding(iced::Padding {
                                top,
                                right: 2.5,
                                bottom: 5.0,
                                left: 2.5,
                            });
                        widget::pane_grid::Content::new(
                            widget::container(widget::container(panel).style(ql_box_style))
                                .style(|_| widget::container::Style::default())
                                .padding(2),
                        )
                        .style(|_| widget::container::Style::default())
                    })
                    // 3px split spacing keeps the two facing outlines apart;
                    // the drag highlight lines are made invisible.
                    .spacing(3)
                    .style(|_| widget::pane_grid::Style {
                        hovered_region: widget::pane_grid::Highlight {
                            background: iced::Background::Color(iced::Color::TRANSPARENT),
                            border: iced::Border::default(),
                        },
                        picked_split: widget::pane_grid::Line {
                            color: iced::Color::TRANSPARENT,
                            width: 0.0,
                        },
                        hovered_split: widget::pane_grid::Line {
                            color: iced::Color::TRANSPARENT,
                            width: 0.0,
                        },
                    })
                    .on_resize(5, |t| EditPresetsMessage::PanesResize(t.ratio).into())
                ]
                .spacing(4);

                let drag_overlay = drag_and_drop_hovered.then(|| {
                    widget::center(widget::button(
                        widget::text("Drag and drop mod files to add them").size(20),
                    ))
                });
                // Shown when Export found an existing file at the target path.
                let prompt_overlay = overwrite_prompt.as_deref().map(|path| {
                    widget::center(
                        widget::container(column![
                            widget::text(format!("A file already exists:\n{path}")).size(14),
                            row![
                                overwrite_button("Overwrite", OverwriteAction::Overwrite),
                                overwrite_button("Rename", OverwriteAction::Rename),
                                overwrite_button("Cancel", OverwriteAction::Cancel),
                            ]
                            .spacing(8),
                        ]
                        .spacing(10))
                        .padding(15)
                        .style(|th: &LauncherTheme| {
                            th.style_container_sharp_box(0.0, Color::ExtraDark)
                        }),
                    )
                });

                match (prompt_overlay, drag_overlay) {
                    (Some(p), Some(d)) => widget::stack!(p_main, p, d).into(),
                    (Some(p), None) => widget::stack!(p_main, p).into(),
                    (None, Some(d)) => widget::stack!(p_main, d).into(),
                    (None, None) => p_main.into(),
                }
            }
        }
    }
}

fn entry_list<'a, T>(
    entries: &'a [T],
    matches: impl Fn(&'a T) -> bool + 'a,
    draw: impl Fn(&'a T) -> Element<'a> + 'a,
) -> widget::Responsive<'a, Message, LauncherTheme> {
    widget::responsive(move |size| {
        let chunk_size = (size.width / 225.0).floor().max(1.0) as usize;
        widget::scrollable(
            widget::column(
                entries
                    .iter()
                    .filter(|entry| matches(entry))
                    .collect::<Vec<_>>()
                    .chunks(chunk_size)
                    .map(|chunk| {
                        column![
                            widget::row(chunk.iter().map(|entry| {
                                widget::stack!(row![draw(entry), widget::Space::with_width(5)])
                                    .push_maybe((chunk_size > 1).then(|| {
                                        // Horizontal Separator
                                        row![
                                            widget::horizontal_space(),
                                            widget::vertical_rule(1).style(barthin),
                                            widget::Space::with_width(1),
                                        ]
                                    }))
                                    .into()
                            }))
                            .spacing(10)
                            .width(Length::Fill)
                            .align_y(Alignment::Center),
                            // Vertical Separator
                            widget::horizontal_rule(1).style(barthin)
                        ]
                        .spacing(5)
                        .into()
                    })
            )
            .padding(10)
            .spacing(5),
        )
        .style(|t: &LauncherTheme, s| t.style_scrollable_flat_extra_dark(s))
        .height(Length::Fill)
        .into()
    })
}

/// Case-insensitive substring match used by both panels' search bars.
fn name_matches(name: &str, search: &str) -> bool {
    let search = search.trim();
    search.is_empty() || name.to_lowercase().contains(&search.to_lowercase())
}

fn search_input(dir: bool, value: &str) -> widget::TextInput<'_, Message, LauncherTheme> {
    widget::text_input("Search", value)
        .on_input(move |v| -> Message {
            if dir {
                EditPresetsMessage::DirSearchChanged(v).into()
            } else {
                EditPresetsMessage::SearchChanged(v).into()
            }
        })
        .width(Length::Fill)
}

fn select_all_button(
    selected_state: SelectedState,
    recommended: bool,
) -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(
        widget::text(if let SelectedState::All = selected_state {
            "Unselect All"
        } else if selected_state == SelectedState::None && recommended {
            "Select\nRecommended"
        } else {
            "Select All"
        })
        .size(10),
    )
    .padding([3, 10])
}

fn presets_tabs(active: PresetsTab, selected: &HashSet<String>) -> Element<'static> {
    let tab = |label: &'static str, t: PresetsTab, folder: &'static str| {
        let enabled = selected.contains(folder);

        let display: String = if enabled {
            label.to_owned()
        } else {
            label.chars().flat_map(|c| [c, '\u{0336}']).collect()
        };
        let label_widget = widget::text(display)
            .size(13)
            .style(move |th: &LauncherTheme| {
                th.style_text(if enabled { Color::Light } else { Color::Mid })
            });
        widget::button(label_widget)
            .padding([5, 10])
            .style(move |th: &LauncherTheme, s| {
                if enabled && t == active {
                    th.style_button(s, StyleButton::Round)
                } else {
                    th.style_button(s, StyleButton::RoundDark)
                }
            })
            .on_press(EditPresetsMessage::SetLeftTab(t).into())
    };
    row![
        tab("Mods", PresetsTab::Mods, "mods"),
        tab("Resource Packs", PresetsTab::ResourcePacks, "resourcepacks"),
        tab("Shaders", PresetsTab::Shaders, "shaderpacks"),
        tab("Worlds", PresetsTab::Worlds, "saves"),
    ]
    .spacing(4)
    .padding([4, 10])
    .into()
}

fn get_format_selector(format: ExportFormat) -> Element<'static> {
    let format_radio = |n, v| {
        widget::radio(n, v, Some(format), |v| -> Message {
            EditPresetsMessage::FormatSelected(v).into()
        })
        .size(14)
        .text_size(12)
        .spacing(5)
    };
    row![
        widget::text("Format:").size(14),
        format_radio("QuantumLauncher", ExportFormat::QuantumLauncher),
        format_radio("Modrinth", ExportFormat::Modrinth),
        format_radio("Curseforge", ExportFormat::Curseforge),
        format_radio("MultiMC/PrismLauncher", ExportFormat::MultiMC),
    ]
    .align_y(Alignment::Center)
    .spacing(10)
    .padding([8, 10])
    .wrap()
    .into()
}

fn top_bar() -> widget::Container<'static, Message, LauncherTheme> {
    widget::container(
        column![
            row![
                button_with_icon(icons::back_s(12), "Back", 13)
                    .padding([5, 8])
                    .on_press(ManageModsMessage::Open.into()),
                widget::text("Modpacks/Mod Presets..."),
                tooltip(
                    widget::text("(?)")
                        .size(14)
                        .style(tsubtitle)
                        .font(FONT_MONO),
                    widget::text(
                        "Share your instance and mods setup with others through a single file!"
                    )
                    .size(14),
                    widget::tooltip::Position::Bottom
                ),
                widget::horizontal_space(),
                button_with_icon(icons::checkmark_s(12), "Export", 13)
                    .padding([5, 8])
                    .on_press(EditPresetsMessage::Generate.into()),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(5),
    )
    .style(|n: &LauncherTheme| n.style_container_sharp_box(0.0, Color::ExtraDark))
    .padding([5, 10])
}


fn view_style_toggle(dir: bool, grid: bool) -> Element<'static> {
    tooltip(
        widget::button(if grid {
            icons::lines_s(12)
        } else {
            icons::sort_s(12)
        })
        .padding([3, 8])
        .on_press(if dir {
            EditPresetsMessage::ToggleDirViewStyle.into()
        } else {
            EditPresetsMessage::ToggleViewStyle.into()
        }),
        widget::text("Switch between list and grid view").size(14),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

fn dir_entry_view<'a>(
    node: &'a DirEntryNode,
    selected: &HashSet<String>,
    enabled: bool,
) -> Element<'a> {
    let checked = selected.contains(&node.path);
    let checked_color = if !enabled {
        Color::Mid
    } else if checked {
        Color::Light
    } else {
        Color::SecondLight
    };

    let icon: Element<'a> = if node.is_file {
        icons::file_s(14)
            .style(move |t: &LauncherTheme| t.style_text(checked_color))
            .into()
    } else {
        icons::folder_s(14)
            .style(move |t: &LauncherTheme| t.style_text(checked_color))
            .into()
    };

    let mut checkbox = widget::checkbox(&node.name, checked)
        .size(14)
        .text_size(14)
        .spacing(4)
        .style(move |t: &LauncherTheme, s| t.style_checkbox(s, Some(checked_color)));
    if enabled {
        checkbox = checkbox.on_toggle(move |t: bool| -> Message {
            EditPresetsMessage::EntryToggle(node.path.clone(), t).into()
        });
    }

    row![icon, checkbox]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
}


fn error_red() -> iced::Color {
    iced::Color::from_rgb8(0xe3, 0x44, 0x59)
}


fn input_style(
    highlight: bool,
) -> impl Fn(&LauncherTheme, widget::text_input::Status) -> widget::text_input::Style {
    move |th, status| {
        let mut style = th.style_text_input(status);
        if highlight {
            style.border.color = error_red();
            style.border.width = 2.0;
        }
        style
    }
}

fn field<'a>(
    label: &'static str,
    placeholder: &'static str,
    value: &'a str,
    which: ExportField,
    highlight: bool,
) -> widget::Column<'a, Message, LauncherTheme> {
    column![
        widget::text(label).size(12).style(tsubtitle),
        widget::text_input(placeholder, value)
            .on_input(move |v| -> Message { EditPresetsMessage::FieldChanged(which, v).into() })
            .style(input_style(highlight)),
    ]
    .spacing(2)
}

fn export_path_field(f: &ExportFields, highlight: bool) -> Element<'_> {
    column![
        widget::text("Export path").size(12).style(tsubtitle),
        row![
            widget::text_input("Folder to export the modpack into", &f.export_path)
                .on_input(|v| -> Message {
                    EditPresetsMessage::FieldChanged(ExportField::ExportPath, v).into()
                })
                .style(input_style(highlight))
                .width(Length::Fill),
            button_with_icon(icons::folder_s(12), "Browse", 12)
                .padding([5, 10])
                .on_press(EditPresetsMessage::BrowseExportPath.into()),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(2)
    .into()
}

fn ql_box_style(th: &LauncherTheme) -> widget::container::Style {
    widget::container::Style {
        border: th.get_border(Color::Mid),
        ..Default::default()
    }
}

fn overwrite_button(
    label: &'static str,
    action: OverwriteAction,
) -> widget::Button<'static, Message, LauncherTheme> {
    widget::button(widget::text(label).size(13))
        .padding([5, 10])
        .on_press(EditPresetsMessage::ExportOverwrite(action).into())
}

fn get_export_fields(format: ExportFormat, f: &ExportFields, show_missing: bool) -> Element<'_> {
    let missing = if show_missing {
        f.missing_required(format)
    } else {
        Vec::new()
    };
    let highlight = |which: ExportField| missing.contains(&which);

    let name_field = field(
        "Name",
        "Modpack name",
        &f.name,
        ExportField::Name,
        highlight(ExportField::Name),
    );
    let name_version_row: Element<'_> = match format {
        ExportFormat::Modrinth | ExportFormat::Curseforge => row![
            name_field.width(Length::FillPortion(4)),
            field(
                "Version",
                "1.0.0",
                &f.version,
                ExportField::Version,
                highlight(ExportField::Version),
            )
            .width(Length::FillPortion(1)),
        ]
        .spacing(6)
        .into(),
        _ => name_field.into(),
    };

    let path_field = export_path_field(f, highlight(ExportField::ExportPath));
    let desc_field =
        field("Description", "Short description", &f.description, ExportField::Description, false);

    match format {
        ExportFormat::QuantumLauncher => column![name_version_row, path_field],
        ExportFormat::Modrinth => column![name_version_row, desc_field, path_field],
        ExportFormat::Curseforge => column![
            name_version_row,
            field("Author", "Your name", &f.author, ExportField::Author, false),
            field("Icon URL", "https://...", &f.icon_url, ExportField::IconUrl, false),
            path_field,
        ],
        ExportFormat::MultiMC => column![
            name_version_row,
            desc_field,
            field(
                "JVM arguments",
                "-Xmx2G",
                &f.jvm_args,
                ExportField::JvmArgs,
                false,
            ),
            field(
                "Max memory (MiB)",
                "2048",
                &f.max_mem_alloc,
                ExportField::MaxMemAlloc,
                false,
            ),
            column![
                widget::text("LWJGL version").size(12).style(tsubtitle),
                widget::text_input("3.3.1", &f.lwjgl_version)
                    .on_input(move |v| -> Message {
                        EditPresetsMessage::FieldChanged(ExportField::LwjglVersion, v).into()
                    }),
            ]
            .spacing(2),
            path_field,
        ],
    }
    .spacing(6)
    .padding([4, 10])
    .into()
}

fn get_mod_entry<'a>(
    selected_mods: &HashSet<SelectedMod>,
    images: &'a ImageState,
    entry: &'a ModListEntry,
) -> Element<'a> {
    if !entry.is_manually_installed() {
        return row![
            widget::text("(dependency)").size(12).style(tsubtitle),
            widget::text(entry.name())
                .size(14)
                .shaping(widget::text::Shaping::Advanced)
                .width(Length::Fill)
        ]
        .spacing(5)
        .into();
    }

    let is_checked = selected_mods.contains(&entry.clone().into());

    let checked_color = if is_checked {
        Color::Light
    } else {
        Color::SecondLight
    };

    match entry {
        ModListEntry::Downloaded { id, config } => {
            const ICON_SIZE: f32 = 20.0;

            let toggle =
                |t| EditPresetsMessage::ModToggle((config.name.clone(), id.clone()), t).into();
            widget::mouse_area(
                row![
                    widget::checkbox("", is_checked)
                        .size(14)
                        .on_toggle(toggle)
                        .spacing(0),
                    images.view(config.icon_url.as_deref(), Some(ICON_SIZE), Some(ICON_SIZE)),
                    widget::text(&config.name)
                        .size(14)
                        .style(move |t: &LauncherTheme| t.style_text(checked_color)),
                ]
                .spacing(10)
                .width(Length::Fill)
                .align_y(Alignment::Center),
            )
            .on_press(toggle(!is_checked))
            .into()
        }
        ModListEntry::Local { file_name } => widget::checkbox(file_name, is_checked)
            .font(FONT_MONO)
            .size(14)
            .text_size(14)
            .style(move |t: &LauncherTheme, s| t.style_checkbox(s, Some(checked_color)))
            .on_toggle(|t| EditPresetsMessage::ModToggleLocal(file_name.clone(), t).into())
            .width(Length::Fill)
            .into(),
    }
}

impl MenuRecommendedMods {
    pub fn view(&'_ self) -> Element<'_> {
        let back_button = back_button().on_press(ManageModsMessage::Open.into());

        match self {
            MenuRecommendedMods::Loading { progress, .. } => progress.view().padding(10).into(),
            MenuRecommendedMods::InstallALoader => {
                widget::column![
                    back_button,
                    "Install a mod loader (like Fabric/Forge/NeoForge/Quilt/etc, whichever is compatible)",
                    "You need one before you can install mods"
                ].padding(10).spacing(5).into()
            }
            MenuRecommendedMods::NotSupported => {
                widget::column![
                    back_button,
                    "No recommended mods found :)"
                ].padding(10).spacing(5).into()
            }
            MenuRecommendedMods::Loaded { mods, .. } => {
                let content: Element =
                    widget::column!(
                        back_button,
                        button_with_icon(icons::download(), "Download Recommended Mods", 16)
                            .on_press(crate::state::RecommendedModMessage::Download.into()),
                        widget::column(mods.iter().enumerate().map(|(i, (e, n))| {
                            let elem: Element = widget::checkbox(n.name, *e)
                                .on_toggle(move |n| {
                                    crate::state::RecommendedModMessage::Toggle(i, n).into()
                                })
                                .into();
                            widget::column!(
                                elem,
                                widget::text(n.description)
                                    .shaping(widget::text::Shaping::Advanced)
                                    .size(12)
                            )
                                .spacing(5)
                                .into()
                        }))
                        .spacing(10)
                    )
                    .spacing(10)
                    .into();

                widget::scrollable(widget::column![content].padding(10))
                    .style(|t: &LauncherTheme, status| t.style_scrollable_flat_dark(status))
                    .into()
            }
        }
    }
}
