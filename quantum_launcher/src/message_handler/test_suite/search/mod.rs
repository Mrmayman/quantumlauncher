#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{cleanup, search_for_window};

#[cfg(all(target_family = "unix", not(target_os = "macos")))]
mod unix;
#[cfg(all(target_family = "unix", not(target_os = "macos")))]
pub use unix::{cleanup, search_for_window};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{cleanup, search_for_window};
