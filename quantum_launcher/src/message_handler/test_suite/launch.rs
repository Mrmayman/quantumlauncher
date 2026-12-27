use std::{process::ExitStatus, sync::Arc, time::Duration};

use ql_core::{
    Instance, IntoStringError, json::GlobalSettings, read_log::Diagnostic, sanitize_instance_name,
};
use ql_mod_manager::loaders::uninstall_loader;

use crate::state::{TestFail, TestLoaders};

use super::search;

const POLL_INTERVAL: Duration = Duration::from_millis(300);

pub async fn launch_test_instance(
    version: String,
    loader: TestLoaders,
    timeout: Duration,
    global_settings: Option<GlobalSettings>,
    extra_java_args: Vec<String>,
) -> Result<(), TestFail> {
    let instance_name = sanitize_instance_name(version);
    let instance = Instance::client(&instance_name);
    let part = format!("{} launch", loader.name());

    if loader == TestLoaders::VANILLA {
        uninstall_loader(instance)
            .await
            .map_err(|err| TestFail::new(part.as_str(), err))?;
    }

    let child = ql_instances::launch(
        Arc::from(instance_name.as_str()),
        "test".to_owned(),
        None,
        None,
        None,
        global_settings,
        extra_java_args,
    )
    .await
    .map_err(|err| TestFail::new(part.as_str(), err.to_string()))?;

    let Some(pid) = child.child.lock().await.id() else {
        return Err(TestFail::new(part, "no PID found"));
    };

    let child_handle = child.child.clone();
    let (sender, receiver) = std::sync::mpsc::channel::<ql_core::read_log::LogLine>();
    let verbose = ql_core::flags::log_verbose();
    let log_handle = tokio::task::spawn_blocking(move || {
        let mut log = String::new();
        while let Ok(line) = receiver.recv() {
            if verbose {
                print!("{line}");
            }
            log.push_str(&line.to_string());
        }
        log
    });
    let handle = tokio::task::spawn(async move { child.read_logs(Vec::new(), Some(sender)).await });

    let start = tokio::time::Instant::now();
    loop {
        if start.elapsed() >= timeout {
            kill(&child_handle).await;
            _ = handle.await;
            let log = log_handle.await.unwrap_or_default();
            return Err(TestFail {
                part,
                message: "timed out waiting for window".to_owned(),
                log,
            });
        }
        tokio::time::sleep(POLL_INTERVAL).await;

        if handle.is_finished() {
            let result = handle_process_exit(handle).await;
            let log = log_handle.await.unwrap_or_default();
            return result.map_err(|message| TestFail { part, message, log });
        }

        if tokio::task::spawn_blocking(move || search::search_for_window(pid))
            .await
            .unwrap_or(false)
        {
            kill(&child_handle).await;
            _ = handle.await;
            _ = log_handle.await;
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
