use std::{process::ExitStatus, sync::Arc, time::Duration};

use ql_core::{Instance, IntoStringError, read_log::Diagnostic, sanitize_instance_name};
use ql_mod_manager::loaders::uninstall_loader;

use crate::state::TestLoaders;

use super::search;

const LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(300);

pub async fn launch_test_instance(version: String, loader: TestLoaders) -> Result<(), String> {
    let instance_name = sanitize_instance_name(version);
    let instance = Instance::client(&instance_name);

    if loader == TestLoaders::VANILLA {
        uninstall_loader(instance).await?;
    }

    let child = ql_instances::launch(
        Arc::from(instance_name.as_str()),
        "test".to_owned(),
        None,
        None,
        None,
        None,
        Vec::new(),
    )
    .await
    .map_err(|err| err.to_string())?;

    let Some(pid) = child.child.lock().await.id() else {
        return Err("no PID found".to_owned());
    };

    let child_handle = child.child.clone();
    let sender = (!ql_core::flags::log_verbose()).then(|| std::sync::mpsc::channel().0);
    let handle = tokio::task::spawn(async move { child.read_logs(Vec::new(), sender).await });

    let start = tokio::time::Instant::now();
    loop {
        if start.elapsed() >= LAUNCH_TIMEOUT {
            kill(&child_handle).await;
            _ = handle.await;
            return Err("timed out waiting for window".to_owned());
        }
        tokio::time::sleep(POLL_INTERVAL).await;

        if handle.is_finished() {
            return handle_process_exit(handle).await;
        }

        if tokio::task::spawn_blocking(move || search::search_for_window(pid))
            .await
            .unwrap_or(false)
        {
            kill(&child_handle).await;
            _ = handle.await;
            return Ok(());
        }
    }
}

async fn kill(child: &tokio::sync::Mutex<tokio::process::Child>) {
    let mut child = child.lock().await;
    _ = child.kill().await;
}

type ProcessExitResult =
    Option<Result<(ExitStatus, Instance, Option<Diagnostic>), ql_core::read_log::ReadError>>;

async fn handle_process_exit(
    handle: tokio::task::JoinHandle<ProcessExitResult>,
) -> Result<(), String> {
    let out = handle.await.strerr()?;
    let Some(out) = out else {
        return Err("process exited without logs".to_owned());
    };
    let (code, _, diag) = out.strerr()?;

    if let Some(Diagnostic::MacOSPixelFormat) = diag {
        return Ok(());
    }
    if let Some(diag) = diag {
        return Err(format!("process exited (code: {code}): {diag}"));
    }
    if code.success() {
        return Err("process exited somehow!".to_owned());
    }
    Err(format!("process exited (code: {code})"))
}
