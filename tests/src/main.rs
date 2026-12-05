use std::sync::{Arc, atomic::AtomicUsize};

use clap::Parser;
use ql_core::eeprintln;
use tokio::sync::{Semaphore, mpsc};

mod cli;
mod launch;
mod model;
mod runner;
mod search;
mod selection;
mod utils;

use cli::{Cli, Command, parse_loaders};
use model::{Queue, State};
use runner::{launch_all, prepare_all};
use selection::{build_plans, select_versions};
use utils::{clean, get_test_dir, set_terminal, setup_dir};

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

    let loaders = match parse_loaders(cli.loader.clone()) {
        Ok(n) => n,
        Err(err) => {
            eeprintln!("ERROR: {err}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let selection = match select_versions(&cli, &loaders).await {
        Ok(n) => n,
        Err(err) => {
            eeprintln!("ERROR: {err}");
            return std::process::ExitCode::FAILURE;
        }
    };

    if selection.versions.is_empty() {
        println!("No versions to test");
        return std::process::ExitCode::SUCCESS;
    }

    let plans = build_plans(selection, &loaders);
    println!("Testing {} versions", plans.len());

    let state = Arc::new(State::new(cli.ignore_fails));

    if SIMULATE {
        prepare_all(
            plans,
            cli.redownload,
            None,
            state.clone(),
            state.stop_receiver(),
        )
        .await;
    } else {
        let pending = Arc::new(AtomicUsize::new(plans.len()));
        let (tx, rx) = mpsc::unbounded_channel();
        let queue = Queue { tx, pending };
        let installs = Arc::new(Semaphore::new(BATCH));

        let prepare = tokio::spawn(prepare_all(
            plans,
            cli.redownload,
            Some(queue.clone()),
            state.clone(),
            state.stop_receiver(),
        ));
        let launch = tokio::spawn(launch_all(
            rx,
            queue,
            installs,
            cli.timeout.unwrap_or(60.0),
            cli.verbose,
            state.clone(),
            state.stop_receiver(),
        ));
        let _ = tokio::join!(prepare, launch);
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
