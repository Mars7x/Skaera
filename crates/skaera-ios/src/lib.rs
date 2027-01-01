//! Skaera's platform on iOS: one window, over the whole screen, drawn with
//! `skaera-render` in a `CAMetalLayer`, and touches as the pointer input Skaera
//! understands. It implements `skaera-core`'s platform traits
//! (`skaera::platform`), as `skaera-wayland` does on Linux.
//!
//! Apps don't name this crate: `skaera::Application::new` starts it on iOS, and what else
//! an app may ask of iOS is at `skaera::ios`.
//! `docs/ios.md` says what's here and what's still to come.
#![cfg(target_os = "ios")]

mod dispatcher;
mod edit;
pub mod files;
pub mod media;
mod haptics;
pub mod keychain;
pub mod notices;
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

/// The time zone the phone is in, such as "America/Toronto". It may change as the app runs.
pub fn time_zone() -> String {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;
    // SAFETY: the methods' own types.
    let name: Retained<NSString> = unsafe {
        let class = class!(NSTimeZone);
        // Otherwise it's the one there was at first.
        let _: () = msg_send![class, resetSystemTimeZone];
        let zone: Retained<AnyObject> = msg_send![class, systemTimeZone];
        msg_send![&*zone, name]
    };
    name.to_string()
}
