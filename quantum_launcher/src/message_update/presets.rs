use iced::Task;
use ql_core::{
    Instance, IntoStringError,
    file_utils::{DirItem, read_filenames_from_dir},
};
use ql_mod_manager::{
    presets::SOFT_EXCEPTIONS,
    store::{ModId, ModIndex, SelectedMod},
};
use std::collections::HashSet;

use crate::state::{
    DirEntryNode, EditPresetsMessage, ExportField, ExportFields, ExportFormat, InfoMessage,
    Launcher, MenuEditPresets, Message, PresetsTab, PresetsViewStyle, SelectedState, State,
};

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
                        // The modpack name doubles as the export file name, so
                        // strip characters that are illegal in file names.
                        ExportField::Name => fields.name = sanitize_pack_name(&value),
                        ExportField::Version => fields.version = value,
                        ExportField::Summary => fields.summary = value,
                        ExportField::Author => fields.author = value,
                        ExportField::IconUrl => fields.icon_url = value,
                        ExportField::JvmArgs => fields.jvm_args = value,
                        ExportField::MaxMemAlloc => fields.max_mem_alloc = value,
                        ExportField::LwjglVersion => fields.lwjgl_version = value,
                    }
                });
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
                Ok(nodes) => {
                    iflet_manage_preset!(
                        self,
                        mc_dir_entries,
                        mc_dir_selected,
                        mc_dir_selected_state,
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
                        }
                    )
                }
                Err(err) => self.set_error(err),
            },
            EditPresetsMessage::Generate => {
                iflet_manage_preset!(
                    self,
                    format,
                    fields,
                    show_missing_required,
                    mods_selected,
                    mc_dir_entries,
                    mc_dir_selected,
                    {
                        // The Export button never disables itself; clicking it
                        // while required fields are empty flags those fields
                        // with a red outline instead of exporting.
                        if !fields.missing_required(*format).is_empty() {
                            *show_missing_required = true;
                            return Task::none();
                        }

                        let instance = self.selected_instance.clone().unwrap();
                        let format = *format;
                        let fields = fields.clone();
                        let pack_name = fields.name.clone();
                        let mods_selected = mods_selected.clone();
                        let files = resolve_selected_files(mc_dir_entries, &mc_dir_selected);

                        self.state =
                            State::ManagePresets(MenuEditPresets::Loading("Building Preset..."));

                        if format == ExportFormat::QuantumLauncher {
                            return Task::perform(
                                // TODO: Add metadata for preset generating
                                async move {
                                    ql_packager::generate(instance, mods_selected, files, None)
                                        .await
                                        .map(|preset| (pack_name, preset))
                                },
                                |n| EditPresetsMessage::GenerateEnd(n.strerr()).into(),
                            );
                        }

                        return Task::perform(
                            async move {
                                let Some(dir) = rfd::AsyncFileDialog::new()
                                    .set_title("Choose export folder")
                                    .pick_folder()
                                    .await
                                else {
                                    return Ok(());
                                };
                                let out = dir.path().to_string_lossy().into_owned();
                                let full = full_paths(&instance, &files);
                                let mod_ids: HashSet<ModId> = mods_selected
                                    .iter()
                                    .filter_map(|m| match m {
                                        SelectedMod::Downloaded { id, .. } => Some(id.clone()),
                                        SelectedMod::Local { .. } => None,
                                    })
                                    .collect();

                                let res = match format {
                                    ExportFormat::Modrinth => {
                                        ql_packager::export_modrinth_modpack(
                                            out,
                                            fields.name,
                                            fields.version,
                                            fields.summary,
                                            mod_ids,
                                            full,
                                            instance,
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
                                        )
                                        .await
                                    }
                                    ExportFormat::MultiMC => {
                                        let mut content = full;
                                        content
                                            .extend(mod_file_paths(&instance, &mod_ids).await?);
                                        ql_packager::export_multimc_modpack(
                                            out,
                                            fields.name,
                                            fields.summary,
                                            content,
                                            instance,
                                            (!fields.jvm_args.is_empty())
                                                .then(|| fields.jvm_args.clone()),
                                            (!fields.max_mem_alloc.is_empty())
                                                .then(|| fields.max_mem_alloc.clone()),
                                            // The backend infers the LWJGL uid
                                            // from this version's major digit.
                                            (!fields.lwjgl_version.is_empty())
                                                .then(|| fields.lwjgl_version.clone()),
                                        )
                                        .await
                                    }
                                    ExportFormat::QuantumLauncher => unreachable!(),
                                };
                                res.map_err(|e| e.to_string())
                            },
                            |n| EditPresetsMessage::ModpackGenerateEnd(n).into(),
                        );
                    }
                );
            }
            EditPresetsMessage::GenerateEnd(result) => {
                match result.map(|(name, preset)| self.build_end(name, preset)) {
                    Ok(task) => return task,
                    Err(err) => self.set_error(err),
                }
            }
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
                    *mc_dir_selected = mc_dir_entries
                        .iter()
                        .filter(|n| !SOFT_EXCEPTIONS.contains(&n.name.as_str()))
                        .map(|n| n.path.clone())
                        .collect();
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
            show_missing_required: false,
            fields: ExportFields {
                name: sanitize_pack_name(&name),
                version: "1.0.0".to_owned(),
                summary: String::new(),
                author: String::new(),
                icon_url: String::new(),
                jvm_args: String::new(),
                max_mem_alloc: String::new(),
                lwjgl_version: String::new(),
            },
        };

        self.state = State::ManagePresets(menu);

        Task::perform(
            async move {
                let entries = ql_mod_manager::presets::get_mc_dir_contents(&instance)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok::<_, String>(build_nodes(&instance, entries).await)
            },
            |n| EditPresetsMessage::LoadedDir(n).into(),
        )
    }

    fn build_end(&mut self, pack_name: String, preset: Vec<u8>) -> Task<Message> {
        // The modpack name is the file name; fall back to a generic one if it
        // ended up empty (e.g. it consisted only of illegal characters).
        let file_name = if pack_name.is_empty() {
            "my_preset.qmp".to_owned()
        } else {
            format!("{pack_name}.qmp")
        };

        let save = Task::perform(
            async move {
                if let Some(file) = rfd::AsyncFileDialog::new()
                    .add_filter("QuantumLauncher Preset", &["qmp"])
                    .set_file_name(file_name)
                    .set_title("Save your QuantumLauncher Preset")
                    .save_file()
                    .await
                {
                    _ = tokio::fs::write(&file.path(), preset).await;
                }
            },
            |_| Message::Nothing,
        );
        Task::batch([
            self.go_to_edit_mods_menu(Some(InfoMessage::success("Created Preset"))),
            save,
        ])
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

