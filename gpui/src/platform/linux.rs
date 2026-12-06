mod dispatcher;
mod headless;
mod keyboard;
mod platform;
#[cfg(feature = "wayland")]
mod text_system;
#[cfg(feature = "wayland")]
mod wayland;
#[cfg(feature = "wayland")]
mod touch;
#[cfg(feature = "wayland")]
mod xkb;

#[cfg(feature = "wayland")]
mod xdg_desktop_portal;

pub(crate) use dispatcher::*;
pub(crate) use headless::*;
pub(crate) use keyboard::*;
pub(crate) use platform::*;
#[cfg(feature = "wayland")]
pub(crate) use text_system::*;
#[cfg(feature = "wayland")]
pub(crate) use wayland::*;

pub(crate) type PlatformScreenCaptureFrame = ();
