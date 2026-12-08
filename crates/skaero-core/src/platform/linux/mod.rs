mod keyboard;
mod platform;
#[cfg(feature = "wayland")]
pub(crate) mod xdg_desktop_portal;
#[cfg(feature = "wayland")]
pub(crate) mod xkb;

pub(crate) use keyboard::*;
pub(crate) use platform::*;

pub(crate) type PlatformScreenCaptureFrame = ();
