use std::process::Command;
use std::sync::OnceLock;

use ql_core::err;

use super::kwin;

pub fn search_for_window(pid: u32) -> bool {
    let is_wl = std::env::var("WAYLAND_DISPLAY").is_ok_and(|n| !n.is_empty());

    if !has_xdotool() {
        return is_wl && kwin::search_for_window(pid);
    }

    if let Ok(n) = Command::new("xdotool")
        .args(["search", "--pid", &pid.to_string()])
        .output()
        && String::from_utf8_lossy(&n.stdout)
            .lines()
            .any(|n| !n.trim().is_empty())
    {
        return true;
    }

    if is_wl {
        return kwin::search_for_window(pid);
    }
    false
}

fn has_xdotool() -> bool {
    static HAS_XDOTOOL: OnceLock<bool> = OnceLock::new();
    *HAS_XDOTOOL.get_or_init(|| {
        let found = Command::new("xdotool").arg("--version").output().is_ok();
        if !found {
            err!("xdotool isn't installed! Please install it first.");
        }
        found
    })
}
