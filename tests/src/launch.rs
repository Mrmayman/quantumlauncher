use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use ql_core::IntoStringError;
use ql_core::read_log::Diagnostic;

use crate::search::search_for_window;

pub async fn launch(name: &str, timeout: f32, verbose: bool) -> Result<bool, String> {
    let timeout = timeout.max(0.0);

    let child = ql_instances::launch(
        Arc::from(name),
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
        return Err(format!("{name}: No PID found"));
    };

    let sys = match sysinfo::System::new_all() {
        Ok(n) => Arc::new(n),
        Err(err) => {
            let mut child = child.child.lock().await;
            _ = child.kill().await;
            return Err(format!("sysinfo::System::new_all: {err}"));
        }
    };

    let child_handle = child.child.clone();
    let handle = tokio::task::spawn(async move {
        child
            .read_logs(Vec::new(), (!verbose).then(|| std::sync::mpsc::channel().0))
            .await
    });

    let timeout_duration = Duration::from_secs_f32(timeout);
    let start_time = tokio::time::Instant::now();

    loop {
        if start_time.elapsed() >= timeout_duration {
            kill(&child_handle).await;
            _ = handle.await;
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_secs_f32(timeout / 200.0)).await;

        if handle.is_finished() {
            return handle_process_exit(handle).await;
        }

        let sys = sys.clone();
        if tokio::task::spawn_blocking(move || search_for_window(pid, &sys))
            .await
            .unwrap_or(false)
        {
            kill(&child_handle).await;
            _ = handle.await;
            return Ok(true);
        }
    }
}

async fn kill(child: &tokio::sync::Mutex<tokio::process::Child>) {
    let mut child = child.lock().await;
    _ = child.kill().await;
}

type ProcessExitResult = Option<
    Result<(ExitStatus, ql_core::Instance, Option<Diagnostic>), ql_core::read_log::ReadError>,
>;

async fn handle_process_exit(
    handle: tokio::task::JoinHandle<ProcessExitResult>,
) -> Result<bool, String> {
    let out = handle.await.strerr()?;
    let (code, _, diag) = out
        .expect("stdout/stderr should exist, unless you turned switched off logging")
        .strerr()?;

    if let Some(Diagnostic::MacOSPixelFormat) = diag {
        println!("\nmacOS VM lacks GPU acceleration, test successful");
        return Ok(true);
    }
    if let Some(diag) = diag {
        return Err(format!("process exited (code: {code}): {diag}"));
    }
    if code.success() {
        return Err("process exited somehow!".to_owned());
    }
    Err(format!("process exited (code: {code})"))
}
