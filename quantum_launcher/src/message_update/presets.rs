use iced::Task;
use iced::widget::pane_grid;
use ql_core::{
    Instance, InstanceConfigJson, IntoStringError,
    file_utils::{DirItem, read_filenames_from_dir},
    json::instance_config::PresetExportState,
};
use ql_mod_manager::store::{ModId, ModIndex, SelectedMod};
use std::collections::HashSet;

use crate::state::{
    DirEntryNode, EditPresetsMessage, ExportField, ExportFields, ExportFormat, InfoMessage,
    Launcher, MenuEditPresets, Message, OverwriteAction, PresetsTab, PresetsViewStyle, SelectedState,
    State,
};

/// Minimum width a panel keeps while dragging the splitter, so the header
/// rows (select all, count, search, toggle) don't squish.
const MIN_PANEL_WIDTH: f32 = 500.0;

macro_rules! iflet_manage_preset {
    ($self:ident, $($field:ident),+, { $($code:tt)* }) => {
        if let State::ManagePresets(MenuEditPresets::Selecting {
            $($field,)* ..
        }) = &mut $self.state
        {
            $($code)*
        }
    };
}

impl Launcher {
    pub fn update_edit_presets(&mut self, message: EditPresetsMessage) -> Task<Message> {
        match message {
            EditPresetsMessage::Open => return self.go_to_edit_presets_menu(),
            EditPresetsMessage::ModToggle((name, id), enable) => {
                iflet_manage_preset!(self, mods_entries, mods_selected, mods_selected_state, {
                    if enable {
                        mods_selected.insert(SelectedMod::Downloaded { name, id });
                    } else {
                        mods_selected.remove(&SelectedMod::Downloaded { name, id });
                    }
                    *mods_selected_state =
                        SelectedState::compute(mods_selected.len(), mods_entries.len());
                });
            }
            EditPresetsMessage::ModToggleLocal(file_name, enable) => {
                iflet_manage_preset!(self, mods_entries, mods_selected, mods_selected_state, {
                    if enable {
                        mods_selected.insert(SelectedMod::Local { file_name });
                    } else {
                        mods_selected.remove(&SelectedMod::Local { file_name });
                    }
                    *mods_selected_state =
                        SelectedState::compute(mods_selected.len(), mods_entries.len());
                });
            }
            EditPresetsMessage::EntryToggle(path, enable) => {
                iflet_manage_preset!(self, mc_dir_entries, mc_dir_selected, mc_dir_selected_state, {
                    let Some(node) = find_node(mc_dir_entries, &path) else {
                        return Task::none();
                    };
                    if node.is_folder() {
                        let mut descendants = Vec::new();
                        collect_files(node, &mut descendants);
                        if enable {
                            mc_dir_selected.insert(path.clone());
                        } else {
                            mc_dir_selected.remove(&path);
                        }
                        for d in descendants {
                            mc_dir_selected.remove(&d);
                        }
                    } else if enable {
                        mc_dir_selected.insert(path.clone());
                    } else {
                        mc_dir_selected.remove(&path);
                    }
                    *mc_dir_selected_state =
                        SelectedState::compute(mc_dir_selected.len(), mc_dir_entries.len());
                });
            }
            EditPresetsMessage::DirSelectAll => self.preset_dir_select_all(),
            EditPresetsMessage::ModSelectAll => self.preset_mod_select_all(),

            EditPresetsMessage::FormatSelected(format) => {
                if let State::ManagePresets(MenuEditPresets::Selecting { format: current, .. }) =
                    &mut self.state
                {
                    *current = format;
                }
            }
            EditPresetsMessage::FieldChanged(which, value) => {
                iflet_manage_preset!(self, fields, {
                    match which {
                        // strip characters that are illegal in file names.
                        ExportField::Name => fields.name = sanitize_pack_name(&value),
                        ExportField::ExportPath => {
                            fields.export_path = value.chars().filter(|c| !c.is_control()).collect()
                        }
                        ExportField::Version => fields.version = value,
                        ExportField::Description => fields.description = value,
                        ExportField::Author => fields.author = value,
                        ExportField::IconUrl => fields.icon_url = value,
                        ExportField::JvmArgs => fields.jvm_args = value,
                        ExportField::MaxMemAlloc => fields.max_mem_alloc = value,
                        ExportField::LwjglVersion => fields.lwjgl_version = value,
                    }
                });
            }
            EditPresetsMessage::BrowseExportPath => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Choose export folder")
                            .pick_folder()
                            .await
                            .map(|dir| dir.path().to_string_lossy().into_owned())
                    },
                    |path| match path {
                        Some(p) => {
                            EditPresetsMessage::FieldChanged(ExportField::ExportPath, p).into()
                        }
                        None => Message::Nothing,
                    },
                );
            }
            EditPresetsMessage::PanesResize(ratio) => {
                iflet_manage_preset!(self, panes, panes_split, {
                    if let Some(split) = *panes_split {
                        // Keep both panels at least MIN_PANEL_WIDTH wide; the
                        // header rows (select all, count, search, toggle)
                        // squish below that. When the window is too narrow
                        // for two minimum-width panels, fall back to an even
                        // split instead of an inverted clamp range.
                        let width = self.window_state.size.0;
                        let min = (MIN_PANEL_WIDTH / width).min(0.5);
                        panes.resize(split, ratio.clamp(min, 1.0 - min));
                    }
                });
            }
            EditPresetsMessage::ExportOverwrite(action) => {
                return self.export_overwrite(action);
            }
            EditPresetsMessage::SearchChanged(value) => {
                iflet_manage_preset!(self, search, { *search = value; });
            }
            EditPresetsMessage::DirSearchChanged(value) => {
                iflet_manage_preset!(self, dir_search, { *dir_search = value; });
            }
            EditPresetsMessage::SetLeftTab(tab) => {
                iflet_manage_preset!(self, left_tab, { *left_tab = tab; });
            }
            EditPresetsMessage::ToggleViewStyle => {
                iflet_manage_preset!(self, view_style, {
                    *view_style = match *view_style {
                        PresetsViewStyle::List => PresetsViewStyle::Grid,
                        PresetsViewStyle::Grid => PresetsViewStyle::List,
                    };
                });
            }
            EditPresetsMessage::ToggleDirViewStyle => {
                iflet_manage_preset!(self, dir_view_style, {
                    *dir_view_style = match *dir_view_style {
                        PresetsViewStyle::List => PresetsViewStyle::Grid,
                        PresetsViewStyle::Grid => PresetsViewStyle::List,
                    };
                });
            }
            EditPresetsMessage::TabSelectAll(tab) => match tab {
                PresetsTab::Mods => self.preset_mod_select_all(),
                other => {
                    iflet_manage_preset!(
                        self,
                        mc_dir_entries,
                        mc_dir_selected,
                        mc_dir_selected_state,
                        {
                            let folder = match other {
                                PresetsTab::ResourcePacks => "resourcepacks",
                                PresetsTab::Shaders => "shaderpacks",
                                PresetsTab::Worlds => "saves",
                                _ => unreachable!(),
                            };
                            let children: Vec<String> = mc_dir_entries
                                .iter()
                                .find(|n| n.path == folder)
                                .map(|n| n.children.iter().map(|c| c.path.clone()).collect())
                                .unwrap_or_default();

                            let all_selected =
                                !children.is_empty() && children.iter().all(|p| {
                                    mc_dir_selected.contains(p)
                                });
                            for p in children {
                                if all_selected {
                                    mc_dir_selected.remove(&p);
                                } else {
                                    mc_dir_selected.insert(p);
                                }
                            }
                            *mc_dir_selected_state = SelectedState::compute(
                                mc_dir_selected.len(),
                                mc_dir_entries.len(),
                            );
                        }
                    );
                }
            },

            EditPresetsMessage::LoadedDir(res) => match res {
                Ok((nodes, preset_export)) => {
                    iflet_manage_preset!(
                        self,
                        mc_dir_entries,
                        mc_dir_selected,
                        mc_dir_selected_state,
                        fields,
                        {
                            *mc_dir_entries = nodes;
                            // Default selection: only the folders that usually matter.
                            const DEFAULT_SELECTED: &[&str] =
                                &["mods", "resourcepacks", "shaderpacks", "config"];
                            *mc_dir_selected = mc_dir_entries
                                .iter()
                                .filter(|n| DEFAULT_SELECTED.contains(&n.name.as_str()))
                                .map(|n| n.path.clone())
                                .collect();
                            *mc_dir_selected_state =
                                SelectedState::compute(mc_dir_selected.len(), mc_dir_entries.len());
                            // Preload the last export's fields when present.
                            if let Some(p) = preset_export {
                                if !p.name.trim().is_empty() {
                                    fields.name = sanitize_pack_name(&p.name);
                                }
                                if !p.version.trim().is_empty() {
                                    fields.version = p.version;
                                }
                                if !p.description.trim().is_empty() {
                                    fields.description = p.description;
                                }
                                if !p.export_dir.trim().is_empty() {
                                    fields.export_path = p.export_dir;
                                }
                            }
                        }
                    )
                }
                Err(err) => self.set_error(err),
            },
            EditPresetsMessage::Generate => {
                // The Export button never disables itself; clicking it while
                // required fields are empty flags those fields with a red
                // outline instead of exporting.
                if let State::ManagePresets(MenuEditPresets::Selecting {
                    format,
                    fields,
                    show_missing_required,
                    ..
                }) = &mut self.state
                {
                    if !fields.missing_required(*format).is_empty() {
                        *show_missing_required = true;
                        return Task::none();
                    }
                }
                let Some(ExportContext {
                    format,
                    fields,
                    mods_selected,
                    files,
                    instance,
                }) = self.export_context()
                else {
                    return Task::none();
                };

                // A missing export dir is created by the task itself; an
                // existing target file needs an explicit Overwrite/Rename.
                let out = fields.export_path.trim();
                let target = std::path::Path::new(out)
                    .join(format!("{}.{}", fields.name, export_ext(format)));
                if target.exists() {
                    iflet_manage_preset!(self, overwrite_prompt, {
                        *overwrite_prompt = Some(target.to_string_lossy().into_owned());
                    });
                    return Task::none();
                }
                // Stale prompt from an earlier attempt: the new target is free.
                iflet_manage_preset!(self, overwrite_prompt, {
                    *overwrite_prompt = None;
                });

                self.state =
                    State::ManagePresets(MenuEditPresets::Loading("Building Preset..."));
                return Launcher::modpack_export_task(
                    format, fields, mods_selected, instance, files, None,
                );
            }
            EditPresetsMessage::GenerateEnd(result) => match result {
                Ok(()) => {
                    return self
                        .go_to_edit_mods_menu(Some(InfoMessage::success("Created Preset")));
                }
                Err(err) => self.set_error(err),
            },
            EditPresetsMessage::ModpackGenerateEnd(result) => match result {
                Ok(()) => {
                    return self
                        .go_to_edit_mods_menu(Some(InfoMessage::success("Exported modpack")));
                }
                Err(err) => self.set_error(err),
            },
            EditPresetsMessage::ImportComplete(result) => {
                match result.map(|not_allowed| {
                    if not_allowed.is_empty() {
                        self.go_to_edit_mods_menu(Some(InfoMessage::success("Imported mod preset")))
                    } else {
                        self.state = State::curseforge_manual_download(not_allowed);
                        Task::none()
                    }
                }) {
                    Ok(n) => return n,
                    Err(err) => self.set_error(err),
                }
            }
        }
        Task::none()
    }

    fn preset_mod_select_all(&mut self) {
        if let State::ManagePresets(MenuEditPresets::Selecting {
            mods_selected,
            mods_selected_state,
            mods_entries: mods_sorted_list,
            ..
        }) = &mut self.state
        {
            match mods_selected_state {
                SelectedState::All => {
                    mods_selected.clear();
                    *mods_selected_state = SelectedState::None;
                }
                SelectedState::Some | SelectedState::None => {
                    *mods_selected = mods_sorted_list
                        .iter()
                        .filter_map(|mod_info| {
                            mod_info
                                .is_manually_installed()
                                .then_some(mod_info.clone().into())
                        })
                        .collect();
                    *mods_selected_state = SelectedState::All;
                }
            }
        }
    }

    fn preset_dir_select_all(&mut self) {
        if let State::ManagePresets(MenuEditPresets::Selecting {
            mc_dir_selected,
            mc_dir_entries,
            mc_dir_selected_state,
            ..
        }) = &mut self.state
        {
            match mc_dir_selected_state {
                SelectedState::All => {
                    mc_dir_selected.clear();
                    *mc_dir_selected_state = SelectedState::None;
                }
                SelectedState::Some | SelectedState::None => {
                    // Select everything visible; SOFT_EXCEPTIONS is only a
                    // sort hint (junk sorted last), not a selection filter.
                    *mc_dir_selected = mc_dir_entries.iter().map(|n| n.path.clone()).collect();
                    *mc_dir_selected_state = SelectedState::All;
                }
            }
        }
    }

    pub fn go_to_edit_presets_menu(&mut self) -> Task<Message> {
        let State::EditMods(menu) = &self.state else {
            return Task::none();
        };

        let mods_selected = menu
            .sorted_mods_list
            .iter()
            .filter_map(|n| n.is_manually_installed().then_some(n.clone().into()))
            .collect::<HashSet<_>>();

        let instance = self.selected_instance.clone().unwrap();
        let name = instance.name.to_string();

        // Two side-by-side panels with a draggable splitter (grab margin 5
        // in the view), mirroring the main menu's sidebar split.
        let (mut panes, pane) = pane_grid::State::new(true);
        let panes_split = if let Some((_, split)) =
            panes.split(pane_grid::Axis::Vertical, pane, false)
        {
            Some(split)
        } else {
            None
        };

        let menu = MenuEditPresets::Selecting {
            mods_selected,
            mods_selected_state: SelectedState::All,
            mods_entries: menu.sorted_mods_list.clone(),
            drag_and_drop_hovered: false,
            mc_dir_entries: Vec::new(),
            mc_dir_selected: HashSet::new(),
            mc_dir_selected_state: SelectedState::None,
            format: ExportFormat::QuantumLauncher,
            left_tab: crate::state::PresetsTab::Mods,
            view_style: PresetsViewStyle::default(),
            dir_view_style: PresetsViewStyle::default(),
            show_missing_required: false,
            panes,
            panes_split,
            overwrite_prompt: None,
            search: String::new(),
            dir_search: String::new(),
            fields: ExportFields {
                name: sanitize_pack_name(&name),
                version: "1.0.0".to_owned(),
                description: String::new(),
                author: String::new(),
                icon_url: String::new(),
                jvm_args: String::new(),
                max_mem_alloc: String::new(),
                lwjgl_version: String::new(),
                // Default output dir: the instance's own `.minecraft`.
                export_path: instance.get_dot_minecraft_path().to_string_lossy().into_owned(),
            },
        };

        self.state = State::ManagePresets(menu);

        Task::perform(
            async move {
                let entries = ql_mod_manager::presets::get_mc_dir_contents(&instance)
                    .await
                    .map_err(|e| e.to_string())?;
                // Best-effort preload of the last export's fields.
                let preset_export = ql_core::InstanceConfigJson::read(&instance)
                    .await
                    .ok()
                    .and_then(|c| c.preset_export);
                Ok::<_, String>((build_nodes(&instance, entries).await, preset_export))
            },
            |n| EditPresetsMessage::LoadedDir(n).into(),
        )
    }

    /// Snapshots the current export fields/selection; `None` if the export
    /// menu isn't active or no instance is selected.
    fn export_context(&self) -> Option<ExportContext> {
        let State::ManagePresets(MenuEditPresets::Selecting {
            format,
            fields,
            mods_selected,
            mc_dir_entries,
            mc_dir_selected,
            ..
        }) = &self.state
        else {
            return None;
        };
        Some(ExportContext {
            format: *format,
            fields: fields.clone(),
            mods_selected: mods_selected.clone(),
            files: resolve_selected_files(mc_dir_entries, mc_dir_selected),
            instance: self.selected_instance.clone()?,
        })
    }

    fn export_overwrite(&mut self, action: OverwriteAction) -> Task<Message> {
        if action == OverwriteAction::Cancel {
            iflet_manage_preset!(self, overwrite_prompt, {
                *overwrite_prompt = None;
            });
            return Task::none();
        }

        // The prompt overlays still-editable fields: re-check them in case the
        // name or path was cleared while it was open.
        if let State::ManagePresets(MenuEditPresets::Selecting {
            format,
            fields,
            show_missing_required,
            overwrite_prompt,
            ..
        }) = &mut self.state
        {
            if !fields.missing_required(*format).is_empty() {
                *show_missing_required = true;
                *overwrite_prompt = None;
                return Task::none();
            }
        }

        let Some(ExportContext {
            format,
            fields,
            mods_selected,
            files,
            instance,
        }) = self.export_context()
        else {
            return Task::none();
        };

        // Rename writes under the next free `<name> (N).<ext>`; Overwrite
        // keeps the plain name (the backend's default output file).
        let file_name = (action == OverwriteAction::Rename).then(|| {
            unique_pack_name(fields.export_path.trim(), &fields.name, export_ext(format))
        });

        iflet_manage_preset!(self, overwrite_prompt, {
            *overwrite_prompt = None;
        });
        self.state = State::ManagePresets(MenuEditPresets::Loading("Building Preset..."));
        Launcher::modpack_export_task(format, fields, mods_selected, instance, files, file_name)
    }

    /// Builds the export task shared by `Generate` and the overwrite prompt:
    /// creates the export dir if missing, then writes the pack. `file_name`
    /// overrides the output file name (Rename); `None` uses the modpack name.
    fn modpack_export_task(
        format: ExportFormat,
        fields: ExportFields,
        mods_selected: HashSet<SelectedMod>,
        instance: Instance,
        files: Vec<String>,
        file_name: Option<String>,
    ) -> Task<Message> {
        if format == ExportFormat::QuantumLauncher {
            return Task::perform(
                // TODO: Add metadata for preset generating
                async move {
                    let out = fields.export_path.trim().to_owned();
                    tokio::fs::create_dir_all(&out)
                        .await
                        .map_err(|e| e.to_string())?;
                    let preset = ql_packager::generate(
                        instance.clone(),
                        mods_selected,
                        files,
                        None,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                    let file_name = file_name.unwrap_or_else(|| {
                        if fields.name.is_empty() {
                            "my_preset.qmp".to_owned()
                        } else {
                            format!("{}.qmp", fields.name)
                        }
                    });
                    tokio::fs::write(std::path::Path::new(&out).join(file_name), preset)
                        .await
                        .map_err(|e| e.to_string())?;
                    persist_preset_export(&fields, &instance).await?;
                    Ok(())
                },
                |n: Result<(), String>| EditPresetsMessage::GenerateEnd(n.strerr()).into(),
            );
        }

        Task::perform(
            async move {
                let out = fields.export_path.trim().to_owned();
                tokio::fs::create_dir_all(&out)
                    .await
                    .map_err(|e| e.to_string())?;
                let full = full_paths(&instance, &files);
                let mod_ids: HashSet<ModId> = mods_selected
                    .iter()
                    .filter_map(|m| match m {
                        SelectedMod::Downloaded { id, .. } => Some(id.clone()),
                        SelectedMod::Local { .. } => None,
                    })
                    .collect();

                // fields and instance are moved into the export calls; keep
                // copies for persisting after a successful export.
                let save_fields = fields.clone();
                let save_instance = instance.clone();
                let res = match format {
                    ExportFormat::Modrinth => {
                        ql_packager::export_modrinth_modpack(
                            out,
                            fields.name,
                            fields.version,
                            fields.description,
                            mod_ids,
                            full,
                            instance,
                            file_name,
                        )
                        .await
                    }
                    ExportFormat::Curseforge => {
                        ql_packager::export_curseforge_modpack(
                            fields.author,
                            fields.name,
                            fields.version,
                            mod_ids,
                            out,
                            full,
                            fields.icon_url,
                            instance,
                            file_name,
                        )
                        .await
                    }
                    ExportFormat::MultiMC => {
                        let mut content = full;
                        content.extend(mod_file_paths(&instance, &mod_ids).await?);
                        ql_packager::export_multimc_modpack(
                            out,
                            fields.name,
                            fields.description,
                            content,
                            instance,
                            (!fields.jvm_args.is_empty())
                                .then(|| fields.jvm_args.clone()),
                            (!fields.max_mem_alloc.is_empty())
                                .then(|| fields.max_mem_alloc.clone()),
                            // The backend infers the LWJGL uid from this
                            // version's major digit.
                            (!fields.lwjgl_version.is_empty())
                                .then(|| fields.lwjgl_version.clone()),
                            file_name,
                        )
                        .await
                    }
                    ExportFormat::QuantumLauncher => unreachable!(),
                };
                res.map_err(|e| e.to_string())?;
                persist_preset_export(&save_fields, &save_instance).await?;
                Ok(())
            },
            |n: Result<(), String>| EditPresetsMessage::ModpackGenerateEnd(n).into(),
        )
    }
}

/// Removes characters that are illegal in file names on Windows, macOS or
/// Linux, since the modpack name doubles as the export file name.
///
/// Windows forbids `< > : " / \ | ? *` and control characters; Linux only
/// allows `/` and NUL to be excluded; macOS additionally shows `:` as `/` in
/// Finder. The union of all three is filtered here.
fn sanitize_pack_name(name: &str) -> String {
    name.chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                && !c.is_control()
        })
        .collect()
}

/// Owned snapshot of everything an export needs, cloned out of the Selecting
/// state so the async task can own it without holding the state borrow.
struct ExportContext {
    format: ExportFormat,
    fields: ExportFields,
    mods_selected: HashSet<SelectedMod>,
    files: Vec<String>,
    instance: Instance,
}

fn export_ext(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::QuantumLauncher => "qmp",
        ExportFormat::Modrinth => "mrpack",
        ExportFormat::Curseforge | ExportFormat::MultiMC => "zip",
    }
}

/// Persists the export fields into the instance's config.json so the next
/// export preloads them.
async fn persist_preset_export(
    fields: &ExportFields,
    instance: &Instance,
) -> Result<(), String> {
    let mut config = InstanceConfigJson::read(instance)
        .await
        .map_err(|e| e.to_string())?;
    config.preset_export = Some(PresetExportState {
        name: fields.name.clone(),
        version: fields.version.clone(),
        description: fields.description.clone(),
        export_dir: fields.export_path.clone(),
    });
    config.save(instance).await.map_err(|e| e.to_string())
}

/// First free output file name in `dir`: `<name>.<ext>`, then
/// `<name> (1).<ext>`, `<name> (2).<ext>`, ...
fn unique_pack_name(dir: &str, name: &str, ext: &str) -> String {
    let mut i = 0;
    loop {
        let candidate = if i == 0 {
            format!("{name}.{ext}")
        } else {
            format!("{name} ({i}).{ext}")
        };
        i += 1;
        if !std::path::Path::new(dir).join(candidate.as_str()).exists() {
            return candidate;
        }
    }
}

fn find_node<'a>(nodes: &'a [DirEntryNode], path: &str) -> Option<&'a DirEntryNode> {
    nodes.iter().find_map(|n| {
        if n.path == path {
            Some(n)
        } else {
            find_node(&n.children, path)
        }
    })
}

fn collect_files(node: &DirEntryNode, out: &mut Vec<String>) {
    if node.is_file {
        out.push(node.path.clone());
    }
    for c in &node.children {
        collect_files(c, out);
    }
}

/// Expands the selection to concrete file paths (folders contribute all descendants).
/// The top-level `mods` folder is skipped: mod files are governed by the Mods
/// tab selection, so including it here would duplicate them in the archive.
fn resolve_selected_files(nodes: &[DirEntryNode], selected: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(node: &DirEntryNode, selected: &HashSet<String>, out: &mut Vec<String>) {
        if node.path == "mods" {
            return;
        }
        if selected.contains(&node.path) {
            if node.is_file {
                out.push(node.path.clone());
            } else {
                for c in &node.children {
                    walk(c, selected, out);
                }
            }
            return;
        }
        for c in &node.children {
            walk(c, selected, out);
        }
    }
    for n in nodes {
        walk(n, selected, &mut out);
    }
    out
}

fn full_paths(instance: &Instance, files: &[String]) -> Vec<String> {
    let dotmc = instance.get_dot_minecraft_path();
    files
        .iter()
        .map(|f| dotmc.join(f).to_string_lossy().into_owned())
        .collect()
}

async fn mod_file_paths(instance: &Instance, ids: &HashSet<ModId>) -> Result<Vec<String>, String> {
    let index = ModIndex::load(instance).await.map_err(|e| e.to_string())?;
    let mods = instance.get_dot_minecraft_path().join("mods");
    Ok(ids
        .iter()
        .filter_map(|id| index.mods.get(id))
        .filter_map(|c| c.files.iter().find(|f| f.primary).or_else(|| c.files.first()))
        .map(|f| mods.join(&f.filename).to_string_lossy().into_owned())
        .collect())
}

/// Builds the selection tree: top-level entries from `get_mc_dir_contents`, with
/// per-file children only for `resourcepacks` and `shaderpacks`.
async fn build_nodes(instance: &Instance, entries: Vec<DirItem>) -> Vec<DirEntryNode> {
    let dotmc = instance.get_dot_minecraft_path();
    let mut out = Vec::with_capacity(entries.len());

    for e in entries {
        // Folders whose contents are selectable individually. `saves` lists
        // world folders; the others list files.
        let children = if !e.is_file
            && matches!(e.name.as_str(), "resourcepacks" | "shaderpacks" | "saves")
        {
            let files_only = e.name != "saves";
            read_filenames_from_dir(dotmc.join(&e.name))
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|f| f.is_file == files_only)
                .map(|f| DirEntryNode {
                    path: format!("{}/{}", e.name, f.name),
                    name: f.name,
                    is_file: f.is_file,
                    children: Vec::new(),
                })
                .collect()
        } else {
            Vec::new()
        };

        out.push(DirEntryNode {
            path: e.name.clone(),
            name: e.name,
            is_file: e.is_file,
            children,
        });
    }

    out
}

