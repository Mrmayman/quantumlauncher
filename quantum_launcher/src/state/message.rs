use std::{collections::HashSet, path::PathBuf, process::ExitStatus, sync::Arc};

use crate::{
    config::{
        discord_rpc::{PresenceStatusDisplayType, RpcText},
        sidebar::{FolderId, SDragLocation, SidebarSelection},
    },
    message_handler::ForgeKind,
    state::{DirEntryNode, InfoMessage, LaunchModal, MenuEditModsModal, PresetsTab, SidebarScroll},
    stylesheet::styles::{LauncherThemeColor, LauncherThemeLightness},
};
use filthy_rich::PresenceClient;
use iced::widget::{self, scrollable::AbsoluteOffset};
use ql_core::{
    Instance, InstanceKind, LaunchedProcess, ListEntry, Loader,
    file_utils::DirItem,
    jarmod::JarMods,
    json::instance_config::{MainClassMode, PresetExportState, PreLaunchPrefixMode},
    read_log::Diagnostic,
};
use ql_instances::auth::{
    AccountData, AccountType,
    ms::{AuthCodeResponse, AuthTokenResponse},
};
use ql_mod_manager::{
    loaders::{fabric, paper::PaperVersion},
    store::{
        Category, CurseforgeNotAllowed, ModId, ModIndex, ModUpdateOutput, QueryType,
        RecommendedMod, SearchMod, SearchResult, StoreBackendType,
    },
};

use super::{LaunchTab, LauncherSettingsTab, LicenseTab, Res};

#[derive(Debug, Clone)]
pub enum InstallFabricMessage {
    End(Res),
    VersionSelected(String),
    VersionsLoaded(Res<fabric::FabricVersionList>),
    ButtonClicked,
    ScreenOpen { is_quilt: bool },
    ChangeBackend(fabric::BackendType),
}

#[derive(Debug, Clone)]
pub enum InstallPaperMessage {
    End(Res),
    VersionSelected(PaperVersion),
    VersionsLoaded(Res<Vec<PaperVersion>>),
    ButtonClicked,
    ScreenOpen,
}

#[derive(Debug, Clone)]
pub enum CreateInstanceMessage {
    ScreenOpen(InstanceKind),
    SidebarResize(f32),

    VersionsLoaded(Res<(Vec<ListEntry>, Arc<str>)>),
    VersionSelected(ListEntry),
    NameInput(String),
    ChangeAssetToggle(bool),
    ChangeKind(InstanceKind),

    SearchInput(String),
    SearchSubmit,
    ContextMenuToggle,
    CategoryToggle(ql_core::ListEntryKind),

    Start,
    End(Res<Instance>),

    #[allow(unused)]
    Import,
    ImportResult(Res<Option<(Instance, CurseforgeNotAllowed)>>),
}

#[derive(Debug, Clone)]
pub enum EditInstanceMessage {
    ConfigSaved(Res),
    ReinstallLibraries,
    UpdateAssets,
    BrowseJavaOverride,

    JavaOverride(String),
    JavaOverrideVersion(usize),
    MemoryChanged(f32),
    MemoryInputChanged(String),
    LoggingToggle(bool),
    SetMainClass(Option<MainClassMode>, Option<String>),

    JavaArgs(ListMessage),
    JavaArgsModeChanged(bool),
    GameArgs(ListMessage),
    ToggleSplitArg(bool),

    PreLaunchPrefix(ListMessage),
    PreLaunchPrefixModeChanged(PreLaunchPrefixMode),

    RenameEdit(String),
    RenameApply,
    RenameToggle,

    WindowWidthChanged(String),
    WindowHeightChanged(String),

    CustomJarPathChanged(String),
    CustomJarLoaded(Res<Vec<String>>),
}

#[derive(Debug, Clone)]
pub enum ManageModsMessage {
    Open,
    ListScrolled(AbsoluteOffset),
    /// Simple, dumb selection
    SelectEnsure(String, Option<ModId>),
    /// More nuanced selection with ctrl/shift multi-select
    SelectMod(String, Option<ModId>),

    DeleteSelected,
    DeleteOptiforge(String),
    DeleteFinished(Res<Vec<ModId>>),
    LocalDeleteFinished(Res),
    LocalIndexLoaded(HashSet<String>),

    ToggleSelected,
    ToggleFinished(Res),
    ToggleOne(ModId),

    UpdateCheck,
    UpdateCheckResult(Res<Vec<(ModId, String)>>),
    UpdateCheckToggle(usize, bool),
    UpdatePerform,
    UpdatePerformDone(Res<(ModUpdateOutput, bool)>),
    SetInfoMessage(Option<InfoMessage>),

    /// Add a mod, preset or modpack to the current instance.
    /// The field represents whether to delete the file after importing it.
    AddFile(bool),
    /// Add a mod (only `.jar` files).
    /// The field represents whether to delete the file after importing it.
    AddFileOnlyJar(bool),
    AddFileDone(Res<CurseforgeNotAllowed>),

    SelectAll,
    SetModal(Option<MenuEditModsModal>),
    RightClick(ModId),
    SetSearch(Option<String>),

    ExportMenuOpen,
    CurseforgeManualToggleDelete(bool),
}

#[derive(Debug, Clone, Copy)]
pub enum ExportModsMessage {
    ExportAsPlainText,
    ExportAsMarkdown,
    CopyMarkdownToClipboard,
    CopyPlainTextToClipboard,
}

#[derive(Debug, Clone)]
pub enum ManageJarModsMessage {
    Open,
    ToggleCheckbox(String, bool),
    DeleteSelected,
    AddFile,
    ToggleSelected,
    SelectAll,
    AutosaveFinished((Res, JarMods)),
    MoveUp,
    MoveDown,
}

#[derive(Debug, Clone)]
pub enum InstallModsMessage {
    Open,
    TickDesc(frostmark::UpdateMsg),

    BackToMainScreen,
    Click(usize),
    LoadedDescription(Res<(ModId, String)>),
    LoadedExtendedInfo(Res<(ModId, SearchMod)>),
    IndexUpdated(Res<ModIndex>),
    Scrolled(widget::scrollable::Viewport),

    SearchInput(String),
    SearchResult(Res<SearchResult>),
    Download(usize),
    DownloadComplete(Res<(ModId, CurseforgeNotAllowed)>),
    InstallModpack(ModId),
    Uninstall(usize),
    UninstallComplete(Res<Vec<ModId>>),

    CategoriesLoaded(Res<Vec<Category>>),
    CategoriesToggle(String),
    CategoriesUseAll(bool),

    ForceOpenSource(bool),
    ChangeBackend(StoreBackendType),
    ChangeQueryType(QueryType),
}

#[derive(Debug, Clone)]
pub enum InstallOptifineMessage {
    ScreenOpen,
    SelectInstallerStart,
    DeleteInstallerToggle(bool),
    End(Res),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    QuantumLauncher,
    Modrinth,
    Curseforge,
    MultiMC,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportField {
    Name,
    Version,
    Description,
    Author,
    IconUrl,
    JvmArgs,
    MaxMemAlloc,
    LwjglVersion,
    ExportPath,
}

#[derive(Debug, Clone)]
pub struct ExportFields {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub icon_url: String,
    pub jvm_args: String,
    pub max_mem_alloc: String,
    pub lwjgl_version: String,
    /// Directory the pack is written into; picked up front via Browse or a
    /// persisted value, never at export time.
    pub export_path: String,
}

impl ExportFields {
    /// The fields that must be filled in before a preset can be built.
    ///
    /// The modpack name doubles as the export file name and the export path
    /// is where it lands, so both are always required. Modrinth and
    /// CurseForge also need a version, since it goes into their pack
    /// manifests. Everything else is optional metadata.
    pub fn missing_required(&self, format: ExportFormat) -> Vec<ExportField> {
        let mut missing = Vec::new();

        if self.name.trim().is_empty() {
            missing.push(ExportField::Name);
        }
        if self.export_path.trim().is_empty() {
            missing.push(ExportField::ExportPath);
        }
        if matches!(format, ExportFormat::Modrinth | ExportFormat::Curseforge)
            && self.version.trim().is_empty()
        {
            missing.push(ExportField::Version);
        }

        missing
    }
}

#[derive(Debug, Clone)]
pub enum EditPresetsMessage {
    Open,

    ModToggle((String, ModId), bool),
    ModToggleLocal(String, bool),
    ModSelectAll,

    EntryToggle(String, bool),
    DirSelectAll,
    TabSelectAll(PresetsTab),
    FormatSelected(ExportFormat),
    FieldChanged(ExportField, String),
    /// Case-insensitive name filter for the mods/folder tabs list.
    SearchChanged(String),
    /// Case-insensitive name filter for the `.minecraft` folder list.
    DirSearchChanged(String),
    /// Opens the system folder picker to choose the export directory.
    BrowseExportPath,
    /// Moves the splitter between the two side panels.
    PanesResize(f32),
    /// Answer to the overwrite prompt shown when the export target exists.
    ExportOverwrite(OverwriteAction),
    SetLeftTab(PresetsTab),
    /// Switch the Mods / Resource Packs / Shaders tabs between list and grid.
    ToggleViewStyle,
    /// Switch the `.minecraft` folder panel between list and grid.
    ToggleDirViewStyle,

    LoadedDir(Res<(Vec<DirEntryNode>, Option<PresetExportState>)>),

    Generate,
    /// `Ok(())` once the `.qmp` file has been written to the export directory.
    GenerateEnd(Res<()>),
    ModpackGenerateEnd(Res<()>),
    ImportComplete(Res<CurseforgeNotAllowed>),
}

/// Answer to the overwrite prompt shown when the chosen export target
/// already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverwriteAction {
    /// Replace the existing file.
    Overwrite,
    /// Write to the next free `<name> (N).<ext>` instead.
    Rename,
    /// Abort the export.
    Cancel,
}

#[derive(Debug, Clone)]
pub enum RecommendedModMessage {
    Open,
    ModCheckResult(Res<Vec<RecommendedMod>>),
    Toggle(usize, bool),
    Download,
    DownloadEnd(Res<CurseforgeNotAllowed>),
}

#[derive(Debug, Clone)]
pub enum WindowMessage {
    Dragged,
    // HOOK: Decorations
    // Resized(iced::window::Direction),
    ClickClose,
    ClickMinimize,
    ClickMaximize,
    // IsMaximized(bool),
}

#[allow(unused)]
#[derive(Debug, Clone)]
pub enum AccountMessage {
    Selected(String),
    Response1 {
        r: Res<AuthCodeResponse>,
        is_from_welcome_screen: bool,
    },
    Response2(Res<AuthTokenResponse>),
    Response3(Res<AccountData>),
    LogoutCheck,
    LogoutConfirm,
    RefreshComplete(Res<AccountData>),

    OpenMenu {
        is_from_welcome_screen: bool,
        kind: AccountType,
    },

    AltUsernameInput(String),
    AltPasswordInput(String),
    AltOtpInput(String),
    AltShowPassword(bool),
    AltLogin,
    AltLoginResponse(Res<ql_instances::auth::yggdrasil::Account>),

    LittleSkinOauthButtonClicked,
    LittleSkinDeviceCodeReady {
        user_code: String,
        verification_uri: String,
        expires_in: u64,
        interval: u64,
        device_code: String,
    },
    LittleSkinDeviceCodeError(String),
}

#[derive(Debug, Clone)]
pub enum LauncherSettingsMessage {
    Open(LauncherSettingsTab),
    LoadedSystemTheme(Res<dark_light::Mode>),
    ThemePicked(LauncherThemeLightness),
    ColorSchemePicked(LauncherThemeColor),
    UiScale(f64),
    UiScaleApply,
    UiOpacity(f32),
    UiIdleFps(f64),
    ClearJavaInstalls,
    ClearJavaInstallsConfirm,
    DefaultMinecraftWidthChanged(String),
    DefaultMinecraftHeightChanged(String),
    Rpc(RpcMessage),

    ToggleAntialiasing(bool),
    ToggleWindowSize(bool),
    ToggleInstanceRemembering(bool),
    ToggleModUpdateChangelog(bool),
    AfterLaunchBehaviorChanged(crate::config::AfterLaunchBehavior),
    #[allow(unused)]
    ToggleWindowDecorations(bool),

    GlobalJavaArgs(ListMessage),
    GlobalPreLaunchPrefix(ListMessage),
}

#[derive(Debug, Clone)]
pub enum RpcMessage {
    RunStarted(Option<PresenceClient>),
    Toggle(bool),
    DefaultChanged(RpcInnerMessage),
    TogglePresenceOnGameEvent(bool),
    StatusDisplayTypePicked(PresenceStatusDisplayType),
    SetName(String),
    ToggleCompeting(bool),
    GameOpen(RpcInnerMessage),
    GameExit(RpcInnerMessage),
    SetPresenceNow,
    ResetPresence,
}

#[derive(Debug, Clone)]
pub enum RpcInnerMessage {
    TopText(String),
    TopTextURL(String),
    BottomText(String),
    BottomTextURL(String),
}

impl RpcText {
    pub fn apply(&mut self, msg: RpcInnerMessage) {
        match msg {
            RpcInnerMessage::TopText(text) => {
                self.top_text = (!text.is_empty()).then_some(text);
            }
            RpcInnerMessage::TopTextURL(text) => {
                self.top_text_url = (!text.is_empty()).then_some(text);
            }
            RpcInnerMessage::BottomText(text) => {
                self.bottom_text = (!text.is_empty()).then_some(text);
            }
            RpcInnerMessage::BottomTextURL(text) => {
                self.bottom_text_url = (!text.is_empty()).then_some(text);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum ListMessage {
    Add,
    Edit(String, usize),
    Delete(usize),
    ShiftUp(usize),
    ShiftDown(usize),
}

impl ListMessage {
    pub fn apply(self, l: &mut Vec<String>, split: bool) {
        match self {
            ListMessage::Add => {
                l.push(String::new());
            }
            ListMessage::Edit(msg, idx) => {
                if split && msg.contains(' ') {
                    l.remove(idx);
                    let mut insert_idx = idx;
                    for s in msg.split(' ').filter(|n| !n.is_empty()) {
                        l.insert(insert_idx, s.to_owned());
                        insert_idx += 1;
                    }
                } else if let Some(entry) = l.get_mut(idx) {
                    *entry = msg;
                }
            }
            ListMessage::Delete(i) => {
                if i < l.len() {
                    l.remove(i);
                }
            }
            ListMessage::ShiftUp(idx) => {
                if idx > 0 {
                    l.swap(idx, idx - 1);
                }
            }
            ListMessage::ShiftDown(idx) => {
                if idx + 1 < l.len() {
                    l.swap(idx, idx + 1);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum NotesMessage {
    Loaded(Res<String>),
    OpenEdit,
    Edit(widget::text_editor::Action),
    SaveEdit,
    CancelEdit,
}

#[derive(Debug, Clone)]
pub enum GameLogMessage {
    Action(widget::text_editor::Action),
    Copy,
    Upload,
    Uploaded(Res<String>),
}

#[derive(Debug, Clone)]
pub enum SidebarMessage {
    Resize(f32),
    Scroll(SidebarScroll),
    FolderRenameConfirm,

    NewFolder(Option<SidebarSelection>),
    DeleteFolder(FolderId),
    ToggleFolderVisibility(FolderId),
    DragDrop(Option<SDragLocation>),
    DragHover {
        location: SDragLocation,
        entered: bool,
    },
}

#[derive(Debug, Clone)]
pub enum MainMenuMessage {
    ChangeTab(LaunchTab),
    Modal(Option<LaunchModal>),
    InstanceSelected(Instance),
    UsernameSet(String),
    SetInfoMessage(Option<InfoMessage>),
}

#[derive(Debug, Clone)]
pub enum ShortcutMessage {
    Open,
    OpenFolder,
    ToggleAddToMenu(bool),
    ToggleAddToDesktop(bool),
    EditName(String),
    EditDescription(String),

    AccountSelected(String),
    AccountOffline(String),

    SaveCustom,
    SaveCustomPicked(PathBuf),
    SaveMenu,
    Done(Res),
}

#[derive(Debug, Clone)]
pub enum ModDescriptionMessage {
    Open(ModId),
    LoadedDetails(Res<SearchMod>),
    LoadedDescription(Res<String>),
}

#[derive(Debug, Clone)]
pub enum LaunchMessage {
    Start,
    End(Res<LaunchedProcess>),
    Kill,
    GameExited(Res<(ExitStatus, Instance, Option<Diagnostic>)>),
}

#[derive(Debug, Clone)]
pub enum Message {
    Nothing,
    Error(String),
    Multiple(Vec<Message>),
    ShowScreen(String),

    WelcomeContinueToTheme,
    WelcomeContinueToAuth,

    Launch(LaunchMessage),
    Account(AccountMessage),
    CreateInstance(CreateInstanceMessage),
    EditInstance(EditInstanceMessage),
    LauncherSettings(LauncherSettingsMessage),
    Notes(NotesMessage),
    GameLog(GameLogMessage),
    Window(WindowMessage),
    Shortcut(ShortcutMessage),
    ManageMods(ManageModsMessage),
    ManageJarMods(ManageJarModsMessage),
    InstallMods(InstallModsMessage),
    InstallOptifine(InstallOptifineMessage),
    InstallFabric(InstallFabricMessage),
    EditPresets(EditPresetsMessage),
    ExportMods(ExportModsMessage),
    RecommendedMods(RecommendedModMessage),
    MainMenu(MainMenuMessage),
    Sidebar(SidebarMessage),
    ModDescription(ModDescriptionMessage),

    MScreenOpen {
        message: Option<InfoMessage>,
        clear_selection: bool,
    },

    DeleteInstanceMenu,
    DeleteInstance,

    InstallForge(ForgeKind),
    InstallForgeEnd(Res),
    InstallPaper(InstallPaperMessage),

    UninstallLoaderConfirm(Box<Message>, Loader),
    UninstallLoaderStart,
    UninstallLoaderEnd(Res),

    // Not removing this because void98's PR uses this
    #[allow(unused)]
    ExportInstanceOpen,
    ExportInstanceToggleItem(usize, bool),
    ExportInstanceLoaded(Res<Vec<DirItem>>),

    CoreCopyError,
    CoreCopyLog,
    CoreOpenLink(String),
    CoreOpenPath(PathBuf),
    CoreCopyText(String),
    CoreTick,
    CoreListLoaded(Res<(Vec<String>, InstanceKind)>),
    CoreOpenChangeLog,
    CoreOpenIntro,
    CoreEvent(iced::Event, iced::event::Status),
    CoreCleanComplete(Res),
    CoreFocusNext,
    CoreTryQuit,
    CoreHideModal,

    CoreImageDownloaded(Res<ql_mod_manager::store::image::Output>),

    CoreLogToggle,
    CoreLogScroll(isize),
    CoreLogScrollAbsolute(isize),

    #[cfg(feature = "auto_update")]
    UpdateCheckResult(Res<crate::launcher_update::UpdateCheckInfo>),
    #[cfg(feature = "auto_update")]
    UpdateDownloadStart,
    #[cfg(feature = "auto_update")]
    UpdateDownloadEnd(Res),

    ServerCommandEdit(String),
    ServerCommandSubmit,

    LicenseOpen,
    LicenseChangeTab(LicenseTab),
    LicenseAction(widget::text_editor::Action),
}

macro_rules! from_m {
    ($field:ident, $t:ty) => {
        impl From<$t> for Message {
            fn from(value: $t) -> Self {
                Message::$field(value)
            }
        }
    };
}

from_m!(Launch, LaunchMessage);
from_m!(MainMenu, MainMenuMessage);
from_m!(Sidebar, SidebarMessage);
from_m!(ManageMods, ManageModsMessage);
from_m!(ManageJarMods, ManageJarModsMessage);
from_m!(InstallMods, InstallModsMessage);
from_m!(InstallOptifine, InstallOptifineMessage);
from_m!(InstallFabric, InstallFabricMessage);
from_m!(EditPresets, EditPresetsMessage);
from_m!(ExportMods, ExportModsMessage);
from_m!(RecommendedMods, RecommendedModMessage);
from_m!(Account, AccountMessage);
from_m!(CreateInstance, CreateInstanceMessage);
from_m!(EditInstance, EditInstanceMessage);
from_m!(LauncherSettings, LauncherSettingsMessage);
from_m!(Notes, NotesMessage);
from_m!(GameLog, GameLogMessage);
from_m!(Window, WindowMessage);
from_m!(Shortcut, ShortcutMessage);
from_m!(ModDescription, ModDescriptionMessage);

impl From<RpcMessage> for LauncherSettingsMessage {
    fn from(value: RpcMessage) -> Self {
        Self::Rpc(value)
    }
}

impl From<RpcMessage> for Message {
    fn from(value: RpcMessage) -> Self {
        Self::LauncherSettings(value.into())
    }
}
