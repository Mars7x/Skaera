//! Skaero's platform: Wayland windows, input, the clipboard, drag and drop
//! and colour management, the desktop portal (appearance, file choosers,
//! links), the keyring, and a headless fallback where there's no
//! compositor. It implements `skaero-core`'s platform traits
//! (`skaero::platform`), and draws with `skaero-render`.
//!
//! Apps don't name this crate: `skaero::Application::new` starts the
//! platform [`current_platform`] picks.

mod display_colour;
mod headless;
mod linux;
mod wayland;

use std::rc::Rc;

use skaero_core::BackgroundExecutor;
use skaero_core::platform::Platform;

pub(crate) use headless::*;
pub(crate) use linux::*;
pub(crate) use wayland::*;

/// The platform to run on: Wayland where `WAYLAND_DISPLAY` names a
/// compositor (and `SKAERO_HEADLESS` isn't set), otherwise headless, which
/// opens no windows. `headless` asks for headless regardless.
pub fn current_platform(headless: bool) -> Rc<dyn Platform> {
    if headless {
        return Rc::new(LinuxPlatform(HeadlessClient::new()));
    }

    match guess_compositor() {
        "Wayland" => Rc::new(LinuxPlatform(WaylandClient::new())),
        _ => Rc::new(LinuxPlatform(HeadlessClient::new())),
    }
}

/// Return which compositor we're guessing we'll use.
/// Does not attempt to connect to the given compositor
#[inline]
pub fn guess_compositor() -> &'static str {
    if std::env::var_os("SKAERO_HEADLESS").is_some() {
        return "Headless";
    }

    let wayland_display = std::env::var_os("WAYLAND_DISPLAY");
    let use_wayland = wayland_display.is_some_and(|display| !display.is_empty());

    if use_wayland { "Wayland" } else { "Headless" }
}

/// Returns a background executor for the current platform.
pub fn background_executor() -> BackgroundExecutor {
    current_platform(true).background_executor()
}
