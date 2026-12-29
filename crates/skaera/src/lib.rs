//! Skaera: what apps depend on.
//!
//! Everything in `skaera-core` is here at the same paths (`skaera::Window`,
//! `skaera::div`, `actions!`, `#[derive(IntoElement)]`, `#[skaera::test]`),
//! so the `skaera::...` paths the macros generate resolve in an app just as
//! they do inside the core. The widget set is at `skaera::widgets`.
//!
//! This crate also wires the core to the platform it runs on: an app starts
//! with [`Application::new`], which runs on `skaera-wayland`'s Wayland
//! platform (drawing with `skaera-render`), or on `skaera-ios`'s on iOS. The seam
//! between them is [`skaera::platform`](platform).

use std::sync::Arc;

pub use skaera_core::*;
#[cfg(target_os = "ios")]
pub use skaera_ios as ios;
#[cfg(target_os = "linux")]
pub use skaera_portal as portal;
#[cfg(target_os = "linux")]
pub use skaera_wayland::guess_compositor;
pub use skaera_widgets as widgets;

/// A Skaera app before it starts: the core's
/// [`Application`](skaera_core::Application) on Skaera's platform,
/// configured in `main` and started with [`run`](Self::run).
pub struct Application(skaera_core::Application);

impl Application {
    /// An app on Wayland, or headless where there's no compositor (or with
    /// `SKAERA_HEADLESS` set). On iOS, one on UIKit.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        sandbox::warn_unless_dispatched();
        skaera_core::mark_startup("making the app");
        #[cfg(target_os = "linux")]
        let platform = skaera_wayland::current_platform(false);
        #[cfg(target_os = "ios")]
        let platform = skaera_ios::current_platform();
        skaera_core::mark_startup("platform ready");
        Self(skaera_core::Application::with_platform(platform))
    }

    /// An app that opens no windows, to run where there's no desktop.
    #[cfg(target_os = "linux")]
    pub fn headless() -> Self {
        sandbox::warn_unless_dispatched();
        Self(skaera_core::Application::with_platform(
            skaera_wayland::current_platform(true),
        ))
    }

    /// Turns accessibility off: [`skaera_core::Application::inaccessible`].
    pub fn inaccessible(self) -> Self {
        Self(self.0.inaccessible())
    }

    /// Where the app's assets come from:
    /// [`skaera_core::Application::with_assets`].
    pub fn with_assets(self, asset_source: impl AssetSource) -> Self {
        Self(self.0.with_assets(asset_source))
    }

    /// Has the app's window come forward when another copy of it is opened:
    /// [`skaera_core::Application::with_only_copy`].
    pub fn with_only_copy(self, only: OnlyCopy) -> Self {
        Self(self.0.with_only_copy(only))
    }

    /// Has the app take its turn to save as it quits:
    /// [`skaera_core::Application::with_save_turn`].
    pub fn with_save_turn(self, turn: SaveTurn) -> Self {
        Self(self.0.with_save_turn(turn))
    }

    /// Starts the app, calling `on_finish_launching` once it's running:
    /// [`skaera_core::Application::run`].
    pub fn run<F>(self, on_finish_launching: F)
    where
        F: 'static + FnOnce(&mut App),
    {
        self.0.run(on_finish_launching)
    }

    /// Called with links the app is asked to open:
    /// [`skaera_core::Application::on_open_urls`].
    pub fn on_open_urls<F>(self, callback: F) -> Self
    where
        F: 'static + FnMut(Vec<String>),
    {
        self.0.on_open_urls(callback);
        self
    }

    /// Called when another copy of the app was opened, and this one came
    /// forward:
    /// [`skaera_core::Application::on_reopen`].
    pub fn on_reopen<F>(self, callback: F) -> Self
    where
        F: 'static + FnMut(&mut App),
    {
        self.0.on_reopen(callback);
        self
    }

    /// The executor for work off the main thread.
    pub fn background_executor(&self) -> BackgroundExecutor {
        self.0.background_executor()
    }

    /// The executor for work on the main thread.
    pub fn foreground_executor(&self) -> ForegroundExecutor {
        self.0.foreground_executor()
    }

    /// The app's text system.
    pub fn text_system(&self) -> Arc<TextSystem> {
        self.0.text_system()
    }
}
