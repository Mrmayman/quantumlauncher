use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ql_core::err;

use crate::search::kill_proc;

const SEARCH_SCRIPT_TEMPLATE: &str = include_str!("kwin_search.js");

/// How often the KWin script re-checks the window list, in milliseconds.
const POLL_INTERVAL_MS: u32 = 100;

struct Session {
    pid: u32,
    qdbus: &'static str,
    script_name: String,
    script_obj: String,
    temp_path: PathBuf,
    monitor: Child,
    found: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl Session {
    fn start(pid: u32) -> Option<Self> {
        let qdbus = qdbus()?;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let callback_iface = format!("org.ql.KwinSearch_{pid}_{nonce}");
        let script_name = format!("ql_search_{pid}_{nonce}");

        // Render the JS with the target PID, a unique callback interface and
        // the polling interval.
        let js_code = SEARCH_SCRIPT_TEMPLATE
            .replace("__TARGET_PID__", &pid.to_string())
            .replace("__CALLBACK_IFACE__", &callback_iface)
            .replace("__POLL_INTERVAL_MS__", &POLL_INTERVAL_MS.to_string());

        let temp_path = std::env::temp_dir().join(format!("{script_name}.js"));
        if let Err(e) = std::fs::write(&temp_path, js_code) {
            err!("Failed to write temporary KWin script: {e}");
            return None;
        }

        // Everything below can fail; `cleanup` makes sure the temp file and
        // monitor process don't leak on an early return.
        let mut cleanup = Cleanup {
            temp_path: Some(temp_path),
            monitor: None,
        };

        // Start listening for the callDBus callback before running the script.
        let match_rule = format!("type='method_call',interface='{callback_iface}',member='Report'");
        let monitor = match Command::new("dbus-monitor")
            .args(["--session", &match_rule])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                err!("Failed to start dbus-monitor: {e}");
                return None;
            }
        };
        cleanup.monitor = Some(monitor);

        let stdout = cleanup.monitor.as_mut()?.stdout.take()?;

        let path_str = cleanup.temp_path.as_ref()?.to_str()?;
        let script_id = match run_qdbus(
            qdbus,
            &[
                "org.kde.KWin",
                "/Scripting",
                "org.kde.kwin.Scripting.loadScript",
                path_str,
                &script_name,
            ],
        ) {
            Some(id) if !id.is_empty() && id != "-1" => id,
            _ => {
                err!("Failed to load KWin script");
                return None;
            }
        };

        let script_obj = format!("/Scripting/Script{script_id}");

        // Drain the monitor on a background thread so polling never blocks on
        // it; we only care about the most recent report.
        let found = Arc::new(AtomicBool::new(false));
        let reader = {
            let found = Arc::clone(&found);
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    match line.trim() {
                        "boolean true" => found.store(true, Ordering::SeqCst),
                        "boolean false" => found.store(false, Ordering::SeqCst),
                        _ => {}
                    }
                }
            })
        };

        // Execute the script. It keeps polling on its own from here on.
        let _ = Command::new(qdbus)
            .args(["org.kde.KWin", &script_obj, "org.kde.kwin.Script.run"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        Some(Self {
            pid,
            qdbus,
            script_name,
            script_obj,
            temp_path: cleanup.temp_path.take().expect("temp path present"),
            monitor: cleanup.monitor.take().expect("monitor present"),
            found,
            reader: Some(reader),
        })
    }

    fn found(&self) -> bool {
        self.found.load(Ordering::SeqCst)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Stop the monitor first; closing its stdout ends the reader thread.
        let _ = self.monitor.kill();
        let _ = self.monitor.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }

        // Unload the script, then wait for KWin to actually drop it. Script
        // ids are derived from the number of live scripts, so loading the next
        // script before this one is gone could make the two collide on the
        // same D-Bus object path.
        let _ = Command::new(self.qdbus)
            .args(["org.kde.KWin", &self.script_obj, "org.kde.kwin.Script.stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new(self.qdbus)
            .args([
                "org.kde.KWin",
                "/Scripting",
                "org.kde.kwin.Scripting.unloadScript",
                &self.script_name,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        for _ in 0..100 {
            if !is_script_loaded(self.qdbus, &self.script_name) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let _ = std::fs::remove_file(&self.temp_path);
    }
}

/// Cleans up the temporary script file and monitor process on drop, unless
/// they've been taken out (i.e. moved into a `Session`).
struct Cleanup {
    temp_path: Option<PathBuf>,
    monitor: Option<Child>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(mut monitor) = self.monitor.take() {
            let _ = monitor.kill();
            let _ = monitor.wait();
        }
        if let Some(path) = self.temp_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub fn cleanup() {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn search_for_window(pid: u32, sys: &sysinfo::System) -> bool {
    let mut session = SESSION.lock().unwrap_or_else(|e| e.into_inner());

    // Reuse the loaded script while polling the same process; only reload when
    // the target changes (i.e. a new instance was launched).
    if session.as_ref().is_none_or(|s| s.pid != pid) {
        *session = None;
        *session = Session::start(pid);
    }

    session.as_ref().is_some_and(Session::found) && kill_proc(pid, sys)
}

fn qdbus() -> Option<&'static str> {
    if which::which("qdbus6").is_ok() {
        Some("qdbus6")
    } else if which::which("qdbus").is_ok() {
        Some("qdbus")
    } else {
        err!("Neither qdbus6 nor qdbus is installed; cannot query KWin.");
        None
    }
}

fn run_qdbus(qdbus: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(qdbus).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn is_script_loaded(qdbus: &str, name: &str) -> bool {
    run_qdbus(
        qdbus,
        &[
            "org.kde.KWin",
            "/Scripting",
            "org.kde.kwin.Scripting.isScriptLoaded",
            name,
        ],
    )
    .is_some_and(|out| out == "true")
}
