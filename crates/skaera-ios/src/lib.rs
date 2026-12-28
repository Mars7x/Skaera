//! Skaera's platform on iOS: one window, over the whole screen, drawn with
//! `skaera-render` in a `CAMetalLayer`, and touches as the pointer input Skaera
//! understands. It implements `skaera-core`'s platform traits
//! (`skaera::platform`), as `skaera-wayland` does on Linux.
//!
//! Apps don't name this crate: `skaera::Application::new` starts it on iOS.
//! `docs/ios.md` says what's here and what's still to come.
#![cfg(target_os = "ios")]

mod dispatcher;
mod platform;
mod typing;
mod uikit;
mod window;

use skaera_core::platform::Platform;
use std::rc::Rc;

/// The platform to run on. Made on the main thread, once.
pub fn current_platform() -> Rc<dyn Platform> {
    platform::IosPlatform::new()
}
