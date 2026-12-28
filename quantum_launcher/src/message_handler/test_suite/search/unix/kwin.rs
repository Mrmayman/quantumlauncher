use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ql_core::err;

const SEARCH_SCRIPT_TEMPLATE: &str = include_str!("kwin_search.js");

/// How often the KWin script re-checks the window list, in milliseconds.
const POLL_INTERVAL_MS: u32 = 100;

struct Session {
    qdbus: &'static str,
    script_name: String,
    script_obj: String,
    temp_path: PathBuf,
    monitor: Child,
    found: Arc<Mutex<HashSet<u32>>>,
    reader: Option<JoinHandle<()>>,
}

impl Session {
    fn start() -> Option<Self> {
        let qdbus = qdbus()?;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let callback_iface = format!("org.ql.KwinSearch_{nonce}");
        let script_name = format!("ql_search_{nonce}");

        // Render the JS with a unique callback interface and the polling interval.
        let js_code = SEARCH_SCRIPT_TEMPLATE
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
        // it; we only care about the most recent list of window PIDs.
        let found = Arc::new(Mutex::new(HashSet::new()));
        let reader = {
            let found = Arc::clone(&found);
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let line = line.trim();
                    if let Some(rest) = line.strip_prefix("string \"")
                        && let Some(rest) = rest.strip_suffix('"')
                    {
                        let pids: HashSet<u32> = rest
                            .split(',')
                            .filter_map(|n| n.trim().parse().ok())
                            .collect();
                        *found.lock().unwrap_or_else(|e| e.into_inner()) = pids;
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
            qdbus,
            script_name,
            script_obj,
            temp_path: cleanup.temp_path.take().expect("temp path present"),
            monitor: cleanup.monitor.take().expect("monitor present"),
            found,
            reader: Some(reader),
        })
    }

    fn found(&self, pid: u32) -> bool {
        self.found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&pid)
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

        // Unload the script, then wait for KWin to actually drop it.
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

static ENABLE_KWIN_SEARCH: LazyLock<bool> =
    LazyLock::new(|| is_kde_wayland(|name| std::env::var(name).ok()));

fn is_kde_wayland(env: impl Fn(&str) -> Option<String>) -> bool {
    let get = |name: &str| env(name).filter(|value| !value.trim().is_empty());
    let desktop_vars = [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ];

    let wayland = get("WAYLAND_DISPLAY").is_some_and(|n| !n.is_empty())
        || get("XDG_SESSION_TYPE")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("wayland"));
    let definitely_not_wayland = !wayland && get("XDG_SESSION_TYPE").is_some();

    let is_kde = desktop_vars
        .into_iter()
        .filter_map(|name| get(name))
        .any(|value| is_kde_desktop_name(&value))
        || get("KDE_FULL_SESSION").is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
        || get("KDE_SESSION_VERSION").is_some();

    if is_kde {
        return !definitely_not_wayland;
    }

    if desktop_vars.into_iter().any(|name| get(name).is_some()) {
        return false;
    }

    let other_compositors = [
        "HYPRLAND_INSTANCE_SIGNATURE",
        "SWAYSOCK",
        "NIRI_SOCKET",
        "RIVER_SOCKET",
        "MIR_SOCKET",
        "GNOME_DESKTOP_SESSION_ID",
        "I3SOCK",
    ];
    !other_compositors
        .into_iter()
        .any(|name| get(name).is_some())
}

fn is_kde_desktop_name(value: &str) -> bool {
    value.split(':').any(|part| {
        let name = part.trim().to_ascii_lowercase();
        name.starts_with("kde") || name.starts_with("plasma")
    })
}

pub fn cleanup() {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn search_for_window(pid: u32) -> bool {
    if !*ENABLE_KWIN_SEARCH {
        return false;
    }

    let mut session = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if session.is_none() {
        *session = Session::start();
    }
    session.as_ref().is_some_and(|s| s.found(pid))
}

fn qdbus() -> Option<&'static str> {
    if which("qdbus6") {
        Some("qdbus6")
    } else if which("qdbus") {
        Some("qdbus")
    } else {
        err!("Neither qdbus6 nor qdbus is installed; cannot query KWin.");
        None
    }
}

fn which(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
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
