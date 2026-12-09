//! Skaero: what apps depend on.
//!
//! Everything in `skaero-core` is here at the same paths (`skaero::Window`,
//! `skaero::div`, `actions!`, `#[derive(IntoElement)]`, `#[skaero::test]`),
//! so the `skaero::...` paths the macros generate resolve in an app just as
//! they do inside the core. The widget set is at `skaero::widgets`.
//!
//! This crate also wires the core to the platform it runs on: an app starts
//! with [`Application::new`], which runs on `skaero-wayland`'s Wayland
//! platform (drawing with `skaero-render`). The seam between them is
//! [`skaero::platform`](platform).

use std::path::PathBuf;
use std::sync::Arc;

pub use skaero_core::*;
pub use skaero_wayland::{background_executor, guess_compositor};
pub use skaero_widgets as widgets;

/// A Skaero app before it starts: the core's
/// [`Application`](skaero_core::Application) on Skaero's Wayland platform,
/// configured in `main` and started with [`run`](Self::run).
pub struct Application(skaero_core::Application);

impl Application {
    /// An app on Wayland, or headless where there's no compositor (or with
    /// `SKAERO_HEADLESS` set).
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(skaero_core::Application::with_platform(
            skaero_wayland::current_platform(false),
        ))
    }

    /// An app that opens no windows, to run where there's no desktop.
    pub fn headless() -> Self {
        Self(skaero_core::Application::with_platform(
            skaero_wayland::current_platform(true),
        ))
    }

    /// Turns accessibility off: [`skaero_core::Application::inaccessible`].
    pub fn inaccessible(self) -> Self {
        Self(self.0.inaccessible())
    }

    /// Where the app's assets come from:
    /// [`skaero_core::Application::with_assets`].
    pub fn with_assets(self, asset_source: impl AssetSource) -> Self {
        Self(self.0.with_assets(asset_source))
    }

    /// Starts the app, calling `on_finish_launching` once it's running:
    /// [`skaero_core::Application::run`].
    pub fn run<F>(self, on_finish_launching: F)
    where
        F: 'static + FnOnce(&mut App),
    {
        self.0.run(on_finish_launching)
    }

    /// Called with links the app is asked to open:
    /// [`skaero_core::Application::on_open_urls`].
    pub fn on_open_urls<F>(&self, callback: F) -> &Self
    where
        F: 'static + FnMut(Vec<String>),
    {
        self.0.on_open_urls(callback);
        self
    }

    /// Called when the app is started again while it runs:
    /// [`skaero_core::Application::on_reopen`].
    pub fn on_reopen<F>(&self, callback: F) -> &Self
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

    /// An executable shipped beside the app's own.
    pub fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf> {
        self.0.path_for_auxiliary_executable(name)
    }
}
