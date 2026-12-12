use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use clap::Parser;
use ql_core::{
    Instance, ListEntry, eeprintln,
    json::{Manifest, V_1_12_2, manifest::ManifestVersion},
    print::LogConfig,
};
use tokio::sync::{mpsc, watch};

mod launch;
mod search;

/// How many instances to download at the same time.
const BATCH: usize = 8;

#[cfg(any(
    feature = "simulate_linux_arm64",
    feature = "simulate_macos_arm64",
    feature = "simulate_linux_arm32",
))]
const SIMULATE: bool = true;
#[cfg(not(any(
    feature = "simulate_linux_arm64",
    feature = "simulate_macos_arm64",
    feature = "simulate_linux_arm32",
)))]
const SIMULATE: bool = false;

#[derive(clap::Parser)]
#[command(long_about = "A test suite that downloads and launches every version of Minecraft.")]
#[command(author = "Mrmayman")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[arg(long)]
    #[arg(help = "Test a specific version from the manifest")]
    specific: Option<String>,
    #[arg(long, conflicts_with = "only_lwjgl3")]
    #[arg(help = "Only test legacy LWJGL2-based versions (1.12.2 and below)")]
    only_lwjgl2: bool,
    #[arg(long, conflicts_with = "only_lwjgl2")]
    #[arg(help = "Only test LWJGL3-based versions")]
    only_lwjgl3: bool,
    #[arg(long)]
    #[arg(help = "Redownload instances even if they were already downloaded")]
    redownload: bool,
    #[arg(long)]
    #[arg(help = "Only test this many versions (after filtering)")]
    limit: Option<usize>,
    #[arg(long)]
    #[arg(help = "Skip this many versions (after filtering)")]
    offset: Option<usize>,
    #[arg(long)]
    #[arg(help = "How long to wait for a window, per instance, before giving up (default: 60).")]
    timeout: Option<f32>,
    #[arg(short, long)]
    #[arg(help = "See all the logs to diagnose issues")]
    verbose: bool,
    #[arg(long)]
    #[arg(help = "Ignore failures and continue running tests till the end")]
    ignore_fails: bool,
    #[arg(long)]
    #[arg(help = "A pre-launch prefix command prepended to the Java launch command")]
    #[arg(help = "(e.g. 'prime-run' to use a discrete NVIDIA GPU, or 'env VAR=value')")]
    #[arg(
        help = "Uses no prefix if not present. The string is shell-split, so quotes/escapes are supported."
    )]
    prelaunch_prefix: Option<String>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Delete all downloaded test files and print the freed space
    Clean,
}

struct State {
    errors: Mutex<Vec<String>>,
    stop: watch::Sender<bool>,
    ignore_fails: bool,
}

impl State {
    fn new(ignore_fails: bool) -> Self {
        let (stop, _) = watch::channel(false);
        Self {
            errors: Mutex::new(Vec::new()),
            stop,
            ignore_fails,
        }
    }

    fn stop_receiver(&self) -> watch::Receiver<bool> {
        self.stop.subscribe()
    }

    fn add_error(&self, err: String) {
        let mut errors = self.errors.lock().unwrap();
        errors.push(err);
        if !self.ignore_fails && errors.len() > BATCH {
            let _ = self.stop.send(true);
        }
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let test_dir = get_test_dir();

    if let Some(Command::Clean) = cli.command {
        clean(&test_dir.join("instances")).await;
        return std::process::ExitCode::SUCCESS;
    }

    setup_dir(&test_dir);
    set_terminal(cli.verbose);

    let versions = match get_versions(&cli).await {
        Ok(n) => n,
        Err(err) => {
            eeprintln!("ERROR: {err}");
            return std::process::ExitCode::FAILURE;
        }
    };

    if versions.is_empty() {
        println!("No versions to test");
        return std::process::ExitCode::SUCCESS;
    }

    println!("Testing {} versions", versions.len());

    let state = Arc::new(State::new(cli.ignore_fails));

    if SIMULATE {
        download_all(
            versions,
            cli.redownload,
            None,
            state.clone(),
            state.stop_receiver(),
        )
        .await;
    } else {
        let (tx, rx) = mpsc::unbounded_channel();
        let download = tokio::spawn(download_all(
            versions,
            cli.redownload,
            Some(tx),
            state.clone(),
            state.stop_receiver(),
        ));
        let launch = tokio::spawn(launch_all(
            rx,
            cli.timeout.unwrap_or(60.0),
            cli.verbose,
            cli.prelaunch_prefix.clone(),
            state.clone(),
            state.stop_receiver(),
        ));
        let _ = tokio::join!(download, launch);
    }

    search::cleanup();

    let errors = state.errors.lock().unwrap();
    if !errors.is_empty() {
        println!("\nERRORS:");
        for err in errors.iter() {
            println!("{err}");
        }
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}

async fn get_versions(cli: &Cli) -> Result<Vec<ManifestVersion>, String> {
    let manifest = Manifest::download().await.map_err(|err| err.to_string())?;

    if let Some(specific) = &cli.specific {
        let version = manifest
            .find_name(specific)
            .cloned()
            .ok_or_else(|| format!("version not found in manifest: {specific}"))?;
        return Ok(vec![version]);
    }

    let last_lwjgl2 =
        chrono::DateTime::parse_from_rfc3339(V_1_12_2).expect("statically known to be valid");

    Ok(manifest
        .versions
        .into_iter()
        .filter(|version| !version.id.ends_with("-lwjgl3"))
        .filter(|version| {
            let is_lwjgl3 = version.releaseTime > last_lwjgl2;
            if cli.only_lwjgl2 {
                !is_lwjgl3
            } else if cli.only_lwjgl3 {
                is_lwjgl3
            } else {
                true
            }
        })
        .skip(cli.offset.unwrap_or(0))
        .take(cli.limit.unwrap_or(usize::MAX))
        .collect())
}

async fn download_all(
    versions: Vec<ManifestVersion>,
    redownload: bool,
    tx: Option<mpsc::UnboundedSender<String>>,
    state: Arc<State>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut versions = versions.into_iter();
    let mut tasks = tokio::task::JoinSet::new();

    loop {
        if *stop_rx.borrow() {
            tasks.abort_all();
            break;
        }

        while tasks.len() < BATCH && !*stop_rx.borrow() {
            let Some(version) = versions.next() else {
                break;
            };
            let tx = tx.clone();
            let state = state.clone();
            tasks.spawn(async move {
                let raw_name = version.id;
                let name = ql_core::sanitize_instance_name(raw_name.clone());
                if name.is_empty() {
                    state.add_error(format!("{raw_name}: invalid instance name"));
                    return;
                }

                let instance = Instance::client(&name);

                if !redownload && ql_instances::is_instance_downloaded(&instance).await {
                    println!("Using existing {name}");
                } else {
                    let path = instance.get_instance_path();
                    _ = tokio::fs::remove_dir_all(&path).await;

                    if let Err(err) = ql_instances::create_instance(
                        name.clone(),
                        ListEntry::new(name.clone()),
                        None,
                        false,
                    )
                    .await
                    {
                        state.add_error(format!("{name}: {err}"));
                        return;
                    }

                    println!("Downloaded {name}");
                }

                if let Some(tx) = tx {
                    _ = tx.send(name);
                }
            });
        }

        if tasks.is_empty() {
            break;
        }

        tokio::select! {
            _ = tasks.join_next() => {}
            res = stop_rx.changed() => {
                if res.is_err() || *stop_rx.borrow() {
                    tasks.abort_all();
                    break;
                }
            }
        }
    }
}

async fn launch_all(
    mut rx: mpsc::UnboundedReceiver<String>,
    timeout: f32,
    verbose: bool,
    prelaunch_prefix: Option<String>,
    state: Arc<State>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut i = 1;
    loop {
        if *stop_rx.borrow() {
            break;
        }

        let name = tokio::select! {
            name = rx.recv() => match name {
                Some(name) => name,
                None => break,
            },
            res = stop_rx.changed() => {
                if res.is_err() || *stop_rx.borrow() {
                    break;
                }
                continue;
            }
        };

        if *stop_rx.borrow() {
            break;
        }

        println!("Launching {name}");
        match launch::launch(&name, timeout, verbose, prelaunch_prefix.as_deref()).await {
            Ok(true) => println!("{name} succeeded ({i})"),
            Ok(false) => {
                println!("{name} failed ({i})");
                state.add_error(format!("{name}: no window found"));
            }
            Err(err) => {
                println!("{name} failed ({i})");
                state.add_error(format!("{name}: {err}"));
            }
        }
        i += 1;
    }
}

fn get_test_dir() -> PathBuf {
    PathBuf::from(file!())
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("QuantumLauncher")
}

fn setup_dir(dir: &Path) {
    let logs_dir = dir.join("logs");
    _ = std::fs::remove_dir_all(&logs_dir);
    unsafe {
        std::env::set_var("QL_DIR", dir);
    }
}

async fn clean(dir: &Path) {
    if !dir.exists() {
        println!("Nothing to clean");
        return;
    }

    let size = ql_core::clean::size_of_path(dir).await.unwrap_or(0);
    match tokio::fs::remove_dir_all(dir).await {
        Ok(()) => println!("Deleted {}", format_size(size)),
        Err(err) => eeprintln!("Failed to clean: {err}"),
    }
}

#[allow(clippy::cast_precision_loss)]
fn format_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    let bytes = bytes as f64;
    if bytes >= GB {
        format!("{:.2} GB", bytes / GB)
    } else {
        format!("{:.1} MB", bytes / MB)
    }
}

fn set_terminal(terminal: bool) {
    ql_core::print::set_config(LogConfig {
        terminal,
        file: false,
    });
}
