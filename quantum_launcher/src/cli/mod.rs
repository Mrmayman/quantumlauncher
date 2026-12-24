use std::{
    path::PathBuf,
    sync::{Arc, LazyLock, RwLock},
};

use clap::{Parser, Subcommand, ValueEnum};
use owo_colors::{OwoColorize, Style};
use ql_core::{InstanceKind, LAUNCHER_VERSION_NAME, ListEntryKind, WEBSITE, err, flags};

use crate::{
    cli::helpers::render_row,
    config::LauncherConfig,
    menu_renderer::{DISCORD, GITHUB},
    state::populate_middleware_clients,
};

mod account;
mod command;
mod helpers;

#[derive(Parser)]
#[cfg_attr(target_os = "windows", command(name = ".\\quantum_launcher.exe"))]
#[cfg_attr(not(target_os = "windows"), command(name = "./quantum_launcher"))]
#[command(version = LAUNCHER_VERSION_NAME)]
#[command(long_about = long_about())]
#[command(author = "Mrmayman")]
struct Cli {
    #[clap(subcommand)]
    command: Option<QSubCommand>,
    /// Some systems mistakenly pass this. It's unused though.
    #[arg(long, hide = true)]
    no_sandbox: Option<bool>,
    #[arg(long)]
    no_redact_info: bool,
    #[arg(long)]
    #[arg(help = "Enable experimental server manager (create, delete and host local servers)")]
    enable_server_manager: bool,
    #[arg(long)]
    #[arg(help = "Enable experimental MultiMC import feature (in create instance screen)")]
    enable_mmc_import: bool,
    #[arg(short, long)]
    #[arg(help = "Operate on servers, not instances")]
    #[arg(hide = true)]
    server: bool,
    #[arg(short, long)]
    #[arg(help = "Log more information, useful for debugging")]
    verbose: bool,
    #[arg(long)]
    dir: Option<PathBuf>,
    #[arg(long)]
    #[arg(help = "Opens a tests screen for automated testing of Minecraft versions")]
    test_mode: bool,
}

#[derive(Subcommand)]
enum QSubCommand {
    #[command(aliases = ["new"], about = "Creates a new Minecraft instance")]
    Create {
        #[arg(help = "Version of Minecraft to download")]
        version: String,
        instance_name: String,
        #[arg(short, long)]
        #[arg(help = "Skips downloading game assets (sound/music) to speed up downloads")]
        skip_assets: bool,
    },
    #[command(aliases = ["l"], about = "Launches an instance")]
    Launch {
        instance_name: Arc<str>,
        #[arg(help = "Username to play with")]
        username: String,

        // Used by shortcuts, do not break
        #[arg(short, long, short_alias = 'a')]
        #[arg(help = "Whether to use a logged in account of the given username (if any)")]
        use_account: bool,
        // Used by shortcuts
        #[arg(long)]
        show_progress: bool,
        // Used by shortcuts
        #[arg(long)]
        #[arg(help = "microsoft/elyby/littleskin")]
        account_type: Option<String>,
        #[arg(long)]
        #[arg(help = "Pre-launch prefix command prepended to the Java launch command")]
        #[arg(help = "(e.g. 'prime-run' for NVIDIA GPU usage on Linux)")]
        #[arg(
            help = "The string is shell-split, so quotes/escapes are supported. No prefix if not present."
        )]
        prelaunch_prefix: Option<String>,
    },
    #[command(about = "Cleans temporary files (see `clean --help`)")]
    Clean {
        #[arg(value_enum, value_delimiter = ',')]
        kinds: Vec<CleanType>,
    },
    #[command(aliases = ["list", "list-instances", "ls"], short_flag = 'l')]
    #[command(about = "Lists installed instances")]
    ListInstalled { properties: Option<Vec<String>> },
    #[command(aliases = ["rm"], about = "Deletes the specified instance")]
    Delete {
        instance_name: String,
        #[arg(short, long)]
        #[arg(help = "Forces deletion without confirmation. DANGEROUS")]
        force: bool,
    },
    #[clap(subcommand)]
    #[clap(alias = "loaders")]
    Loader(QLoader),
    #[command(about = "Lists downloadable versions", short_flag = 'a')]
    ListVersions {
        #[arg(short, long, value_enum, value_delimiter = ',')]
        #[arg(help = "Filter by version type (comma-separated)")]
        r#type: Vec<VersionType>,
    },
}

#[derive(ValueEnum, Clone, Debug)]
enum CleanType {
    Assets,
    Libraries,
    Logs,
    Downloads,
    Java,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum VersionType {
    Release,
    Snapshot,
    Preclassic,
    Classic,
    Indev,
    Infdev,
    Alpha,
    Beta,
    AprilFools,
    Special,
}

impl From<VersionType> for ListEntryKind {
    fn from(value: VersionType) -> Self {
        match value {
            VersionType::Release => Self::Release,
            VersionType::Snapshot => Self::Snapshot,
            VersionType::Preclassic => Self::Preclassic,
            VersionType::Classic => Self::Classic,
            VersionType::Indev => Self::Indev,
            VersionType::Infdev => Self::Infdev,
            VersionType::Alpha => Self::Alpha,
            VersionType::Beta => Self::Beta,
            VersionType::AprilFools => Self::AprilFools,
            VersionType::Special => Self::Special,
        }
    }
}

#[derive(Subcommand)]
#[command(
    about = "Manages mod loaders",
    long_about = r"Install, uninstall and look up mod loaders.

Supported loaders: Fabric, Forge, Quilt, NeoForge, Paper, OptiFine
(case-insensitive)"
)]
enum QLoader {
    #[command(about = "Installs the specified loader")]
    #[command(long_about = r"Installs the specified loader

Supported loaders: Fabric, Forge, Quilt, NeoForge, Paper, OptiFine
(case-insensitive)")]
    Install {
        loader: String,
        instance: String,
        more: Option<String>,
        #[arg(long)]
        version: Option<String>,
    },
    Uninstall {
        instance: String,
    },
    #[command(about = "Info about the currently-installed loader")]
    Info {
        instance: String,
    },
}

pub static EXPERIMENTAL_SERVERS: LazyLock<RwLock<bool>> = LazyLock::new(|| RwLock::new(false));
pub static EXPERIMENTAL_MMC_IMPORT: LazyLock<RwLock<bool>> = LazyLock::new(|| RwLock::new(false));
pub static TEST_MODE: LazyLock<RwLock<bool>> = LazyLock::new(|| RwLock::new(false));

pub fn is_test_mode() -> bool {
    *TEST_MODE.read().unwrap()
}

fn long_about() -> String {
    format!(
        r"
QuantumLauncher: A simple, powerful Minecraft launcher

Website: {WEBSITE}
Github : {GITHUB}
Discord: {DISCORD}"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PrintCmd {
    Name,
    Version,
    Loader,
}

/// Prints the "intro" to the screen
/// consisting of the **ASCII art logo**, as well as
/// **stylized text saying `QuantumLauncher`**
///
/// The actual data is `include_str!()`ed from
/// - `assets/ascii/icon.txt` for the ASCII art
/// - `assets/ascii/text.txt` for the text logo
///
/// The other files in `assets/ascii` are unused.
fn print_intro() {
    const LOGO: &str = include_str!("../../../assets/ascii/icon.txt");
    const LOGO_WIDTH: u16 = 30;

    let text = get_right_text();

    let Some((terminal_size::Width(width), _)) = terminal_size::terminal_size() else {
        return;
    };

    let draw_contents = &[
        (LOGO.to_owned(), Some(Style::new().purple().bold())),
        (text.clone(), None),
    ];

    // If we got enough space for both side-by-side
    if let Some(res) = render_row(width, draw_contents, false) {
        println!("{res}");
    } else {
        if width >= LOGO_WIDTH {
            // Screen only large enough for Logo, not text
            println!("{}", LOGO.purple().bold());
        }
        println!(
            " {} {}\n",
            "Quantum Launcher".purple().bold(),
            LAUNCHER_VERSION_NAME.purple()
        );
    }
}

fn get_right_text() -> String {
    const TEXT: &str = include_str!("../../../assets/ascii/text.txt");

    let message = format!(
        r"{TEXT}
 {}
 {}
 {}

 For a list of commands type
 {help}",
        "A simple, powerful Minecraft launcher".green().bold(),
        "This window shows debug info;".bright_black(),
        "feel free to ignore it".bright_black(),
        help = "./quantum_launcher --help".yellow()
    );

    message
}

pub fn start_cli(is_dir_err: bool, launcher_dir: &mut Option<PathBuf>) {
    let cli = Cli::parse();
    flags::redact_sensitive_info_set(|| !cli.no_redact_info);
    flags::log_verbose_set(|| cli.verbose);

    *EXPERIMENTAL_SERVERS.write().unwrap() = cli.enable_server_manager;
    *EXPERIMENTAL_MMC_IMPORT.write().unwrap() = cli.enable_mmc_import;
    *TEST_MODE.write().unwrap() = cli.test_mode;

    if let Some(p) = &cli.dir {
        *launcher_dir = Some(p.clone());
        // Safety: Other threads will not write to this right now
        unsafe { std::env::set_var("QLDIR", p) };
    }

    if cli.test_mode
        && let Some(dir) = launcher_dir.as_ref()
        && !dir.ends_with("tests")
    {
        let dir = dir.join("tests");
        *launcher_dir = Some(dir.clone());
        // Safety: Other threads will not write to this right now
        unsafe { std::env::set_var("QLDIR", dir) };
    }

    let kind = if cli.server {
        InstanceKind::Server
    } else {
        InstanceKind::Client
    };

    if let Some(subcommand) = cli.command {
        if is_dir_err && cli.dir.is_none() {
            std::process::exit(1);
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();

        let config = LauncherConfig::load_s().unwrap_or_default();
        populate_middleware_clients(config.do_cache);

        match subcommand {
            QSubCommand::Create {
                instance_name,
                version,
                skip_assets,
            } => {
                quit(runtime.block_on(command::create_instance(
                    instance_name,
                    version,
                    skip_assets,
                    kind,
                )));
            }
            QSubCommand::Launch {
                instance_name,
                username,
                use_account,
                show_progress,
                account_type,
                prelaunch_prefix,
            } => {
                let res = runtime.block_on(command::launch_instance(
                    &instance_name,
                    username,
                    use_account,
                    kind,
                    show_progress,
                    account_type.as_deref(),
                    prelaunch_prefix,
                ));
                std::process::exit(if let Err(err) = res {
                    err!("{err}");
                    if show_progress {
                        let err = err.to_string();
                        show_notification(
                            "Error launching game",
                            err.strip_prefix("while launching game:\n").unwrap_or(&err),
                        );
                    }
                    1
                } else {
                    0
                });
            }

            QSubCommand::ListVersions { r#type } => {
                let filter: Vec<ListEntryKind> = r#type.into_iter().map(Into::into).collect();
                command::list_available_versions(kind, &filter);
                std::process::exit(0);
            }
            QSubCommand::Delete {
                instance_name,
                force,
            } => quit(command::delete_instance(&instance_name, force, kind)),
            QSubCommand::Clean { kinds } => quit(runtime.block_on(command::clean_cache(kinds))),
            QSubCommand::ListInstalled { properties } => {
                quit(command::list_instances(properties.as_deref(), kind));
            }
            QSubCommand::Loader(cmd) => {
                quit(runtime.block_on(command::loader(cmd, kind)));
            }
        }
    } else {
        print_intro();
    }
}

fn show_notification(title: &str, body: &str) {
    #[cfg(not(target_os = "macos"))]
    {
        _ = notify_rust::Notification::new()
            .summary(title)
            .body(body)
            .show();
    }
    #[cfg(target_os = "macos")]
    {
        _ = std::process::Command::new("osascript")
            .args([
                "-e",
                &format!("display notification {body:?} with title {title:?}"),
                "-e",
                "delay 5",
            ])
            .spawn();
    }
}

fn quit(res: Result<(), Box<dyn std::error::Error + 'static>>) {
    std::process::exit(if let Err(err) = res {
        err!("{err}");
        1
    } else {
        0
    });
}
