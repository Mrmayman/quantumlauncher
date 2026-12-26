// Unfortunately wayland doesn't have a unified API to query windows,
// so we resort to desktop-specific implementations.
//
// I don't have the time or energy to add backends for other wayland desktops.
// If you do want them and have patches, feel free to submit a PR!

mod kwin;
mod x11;

pub use kwin::cleanup;
pub use x11::search_for_window; // First try x11
