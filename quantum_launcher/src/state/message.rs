use std::{collections::HashSet, path::PathBuf, process::ExitStatus, sync::Arc};

use crate::{
    config::{
        discord_rpc::{PresenceStatusDisplayType, RpcText},
        sidebar::{FolderId, SDragLocation, SidebarSelection},
    },
    message_handler::ForgeKind,
    state::{
        CreateInstanceFabricVersionsKey, CreateInstanceTab, InfoMessage, LaunchModal,
        MenuEditModsModal, SidebarScroll, TestFail, TestJob, TestLoaders, TestModal, TestSuiteTab,
    },
    stylesheet::styles::{LauncherThemeColor, LauncherThemeLightness},
};
use filthy_rich::PresenceClient;
use iced::widget::{self, scrollable::AbsoluteOffset};
use ql_auth::{
    AccountData, AccountType,
    ms::{AuthCodeResponse, AuthTokenResponse},
};
use ql_core::{
    Instance, InstanceKind, LaunchedProcess, ListEntry, ListEntryKind, Loader,
    file_utils::DirItem,
    jarmod::JarMods,
    json::instance_config::{MainClassMode, PreLaunchPrefixMode},
    read_log::Diagnostic,
};
use ql_mod_manager::{
    loaders::{fabric, paper::PaperVersion},
    store::{
        Category, CurseforgeNotAllowed, LocalMod, ModId, ModIndex, QueryType, RecommendedMod,
        SearchMod, SearchResult, SearchSortBy, StoreBackendType,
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

    VersionsLoaded(Res<(Vec<ListEntry>, String)>),
    VersionSelected(ListEntry),
    NameInput(String),
    ChangeAssetToggle(bool),
    ChangeKind(InstanceKind),
    ChangeLoader(Loader),
    TabChanged(CreateInstanceTab),
    FabricVersionSelected(String),
    FabricBackendChanged(fabric::BackendType),
    FabricVersionsLoaded {
        key: CreateInstanceFabricVersionsKey,
        result: Res<fabric::FabricVersionList>,
    },

    SearchInput(String),
    SearchSubmit,
    CategoryToggle(ql_core::ListEntryKind),

    Start,
    End(Res<Instance>),

    #[allow(unused)]
    Import,
    ImportResult(Res<Option<Instance>>),
}

#[derive(Debug, Clone)]
pub enum EditInstanceMessage {
    ConfigSaved(Res),
    ReinstallLibraries,
    UpdateAssets,
    BrowseJavaOverrideStart,
    BrowseJavaOverrideEnd(PathBuf),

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
    EnvVars(ListMessage),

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
    IndexLoaded(Res<ModIndex>),
    ListScrolled(AbsoluteOffset),
    /// Simple, dumb selection
    SelectEnsure(Arc<str>, Option<ModId>, QueryType),
    /// More nuanced selection with ctrl/shift multi-select
    SelectMod(Arc<str>, Option<ModId>, QueryType),

    DeleteSelected,
    DeleteOptiforge(Arc<str>),
    DeleteFinished(Res<Vec<ModId>>),

    LocalFilesLoaded(HashSet<LocalMod>, QueryType),

    ToggleSelected,
    ToggleOne(ModId),
    ToggleOneLocal(LocalMod),

    UpdateCheck,
    UpdateCheckResult(Res<Vec<(ModId, String)>>),
    UpdateCheckToggle(usize, bool),
    UpdatePerform,
    UpdatePerformDone(Res<(Option<ql_mod_manager::store::ChangelogFile>, bool)>),
    SetInfoMessage(Option<InfoMessage>),

    /// Add a mod, preset or modpack to the current instance.
    /// The field represents whether to delete the file after importing it.
    AddFile(bool, QueryType),
    AddFileAuto(bool),
    AddFileSelected(bool, Vec<PathBuf>, QueryType),
    AddFileSelectedAuto(bool, Vec<PathBuf>),
    AddFileDone(Res<HashSet<CurseforgeNotAllowed>>),

    SelectAll,
    SetModal(Option<MenuEditModsModal>),
    RightClick(ModId),
    SetSearch(Option<String>),
    SetContentFilter(Option<QueryType>),

    CurseforgeManualToggleDelete(bool),
}

#[derive(Debug, Clone, Copy)]
pub enum ExportModsTextMessage {
    Open,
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
    DownloadComplete(Res<(ModId, HashSet<CurseforgeNotAllowed>)>),
    InstallModpack(ModId),
    Uninstall(usize),
    UninstallComplete(Res<Vec<ModId>>),

    CategoriesLoaded(Res<Vec<Category>>, StoreBackendType, QueryType),
    CategoriesToggle(String),
    CategoriesCollapse(String),
    CategoriesUseAll(bool),

    ForceOpenSource(bool),
    ChangeBackend(StoreBackendType),
    ChangeQueryType(QueryType),
    ChangeSortBy(SearchSortBy),
    ChangeSortAscending(bool),
}

#[derive(Debug, Clone)]
pub enum InstallOptifineMessage {
    ScreenOpen,
    SelectInstallerStart,
    SelectInstaller(PathBuf),
    DeleteInstallerToggle(bool),
    End(Res),
}

#[derive(Debug, Clone)]
pub enum EditPresetsMessage {
    Open,
    ToggleCheckbox(Arc<str>, ModId, bool),
    ToggleCheckboxLocal(LocalMod, bool),
    ToggleIncludeConfig(bool),
    SelectAll,
    BuildYourOwn,
    BuildYourOwnEnd(Res<Vec<u8>>),
    LoadComplete(Res<HashSet<CurseforgeNotAllowed>>),
}

#[derive(Debug, Clone)]
pub enum RecommendedModMessage {
    Open,
    ModCheckResult(Res<Vec<RecommendedMod>>),
    Toggle(usize, bool),
    ToggleFilter(ql_mod_manager::store::recommended::Category, bool),
    Download,
    DownloadEnd(Res<HashSet<CurseforgeNotAllowed>>),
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
    AltLoginResponse(Res<ql_auth::yggdrasil::Account>),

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
    Back,
    LoadedSystemTheme(dark_light::Mode),
    ThemePicked(LauncherThemeLightness),
    ColorSchemePicked(LauncherThemeColor),
    UiScale(f64),
    UiScaleApply,
    UiOpacity(f32),
    UiIdleFps(f64),

    ClearJavaInstalls,
    ClearJavaInstallsConfirm,
    ClearDownloadCache,
    ClearDownloadCacheDone(Res<u64>),

    CleanAssets, // Non-destructive
    CleanAssetsFinished(Res<u64>),

    CleanLibraries, // Non-destructive
    CleanLibrariesFinished(Res<u64>),

    DefaultMinecraftWidthChanged(String),
    DefaultMinecraftHeightChanged(String),
    Rpc(RpcMessage),

    ToggleAntialiasing(bool),
    ToggleWindowSize(bool),
    ToggleInstanceRemembering(bool),
    ToggleCaching(bool),
    ToggleModUpdateChangelog(bool),
    AfterLaunchBehaviorChanged(crate::config::AfterLaunchBehavior),
    #[allow(unused)]
    ToggleWindowDecorations(bool),

    GlobalJavaArgs(ListMessage),
    GlobalPreLaunchPrefix(ListMessage),
    GlobalEnvVars(ListMessage),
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
                    for (insert_idx, s) in (idx..).zip(msg.split(' ').filter(|n| !n.is_empty())) {
                        l.insert(insert_idx, s.to_owned());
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
    SearchSubmit,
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
pub enum TestSuiteMessage {
    Open,
    WarningProceedAnyway,
    WarningUseTestsDir,
    WarningCancel,
    LoadedManifest(Res<Vec<ListEntry>>),
    LoadedForge(Res<HashSet<String>>),
    LoadedNeoforge(Res<HashSet<String>>),
    ToggleLoader(TestLoaders, bool),
    ToggleVersion(String),
    ToggleCategory(ListEntryKind),
    ChangeTab(TestSuiteTab),
    ToggleModal(TestModal),
    TimeoutChanged(f32),
    LaunchConcurrencyChanged(f32),
    TimeoutInput(String),
    TimeoutInputSubmit,
    GridScrolled(f32),
    ToggleSelectAll,
    SelectEssential,
    StartSelected,
    RestartFailed,
    StartVersion(String),
    ClearRecords,
    RowHovered(String),
    RowUnhovered(String),
    DeleteVersion(String),
    DeleteSelected,
    ConfirmDelete,
    CancelDelete,
    JobDone {
        job: TestJob,
        result: Result<(), TestFail>,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    Nothing,
    Error(String),
    Done(Res),
    Multiple(Vec<Message>),
    #[allow(dead_code)]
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
    ExportMods(ExportModsTextMessage),
    RecommendedMods(RecommendedModMessage),
    MainMenu(MainMenuMessage),
    Sidebar(SidebarMessage),
    ModDescription(ModDescriptionMessage),
    TestSuite(TestSuiteMessage),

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

    #[allow(unused)]
    ExportInstanceOpen,
    ExportInstanceToggleItem(usize, bool),
    ExportInstanceStart,
    ExportInstanceFinished(Res<Vec<u8>>),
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
    CoreAutoCleanupDone(u64),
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
from_m!(InstallPaper, InstallPaperMessage);
from_m!(EditPresets, EditPresetsMessage);
from_m!(ExportMods, ExportModsTextMessage);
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
from_m!(TestSuite, TestSuiteMessage);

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
