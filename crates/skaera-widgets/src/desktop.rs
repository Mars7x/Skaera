//! The desktop's accent colour, whether it plays animations, its
//! accessibility settings (High Contrast and Large Text), where it puts the
//! window buttons and what a double click on a title bar does, from the XDG
//! Settings portal, followed for as long as the app runs.
//!
//! Skaera follows the colour scheme itself (`Window::appearance`), but none of
//! these, so they're read here, through `skaera-portal`:
//!
//! - the accent, `org.freedesktop.appearance accent-color`;
//! - reduced motion, `org.gnome.desktop.interface enable-animations` (off,
//!   every widget's motion happens at once: [`crate::motion::animate`]);
//! - High Contrast, `org.freedesktop.appearance contrast`, or GNOME's own
//!   `org.gnome.desktop.a11y.interface high-contrast` where the portal
//!   hasn't the first ([`crate::Style::with_high_contrast`]);
//! - Large Text, `org.gnome.desktop.interface text-scaling-factor`
//!   ([`crate::style::text::scale`]);
//! - the window buttons and the title bar's double click,
//!   `org.gnome.desktop.wm.preferences button-layout` and
//!   `action-double-click-titlebar`.
//!
//! iOS has no portal, and gives the [`Default`] for now (`desktop/ios.rs`).

use crate::style::{DEFAULT_ACCENT, Style};
use crate::window::{ButtonLayout, TitlebarAction};
use skaera::App;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
pub use portal::rgb;
#[cfg(target_os = "linux")]
use portal as source;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
use ios as source;

/// What the widgets take from the desktop.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
    /// The accent, 0xRRGGBB.
    pub accent: u32,
    /// Whether it plays animations; with them off, motion happens at once
    /// (`motion::animate`).
    pub animations: bool,
    /// Whether it asks for high contrast.
    pub high_contrast: bool,
    /// How much larger than usual it draws text: 1, or 1.25 with Large
    /// Text on.
    pub text_scale: f32,
    /// Where the window buttons go.
    pub buttons: ButtonLayout,
    /// What a double click on a header does.
    pub titlebar: TitlebarAction,
}

impl Default for Desktop {
    /// GNOME's: blue, with animations on, the usual contrast and text size,
    /// Close at the end, and a double click maximizing.
    fn default() -> Self {
        Desktop {
            accent: DEFAULT_ACCENT,
            animations: true,
            high_contrast: false,
            text_scale: 1.,
            buttons: ButtonLayout::default(),
            titlebar: TitlebarAction::default(),
        }
    }
}

impl Desktop {
    /// The desktop's settings now, waiting at most [`READ_WAIT`] for the
    /// portal so a slow or missing one never delays the window long: the
    /// [`Default`] otherwise. Read before the first frame, so the window
    /// never repaints in a new colour, or starts moving, as it appears.
    /// Every setting comes in one call to the portal (`ReadAll`), not one
    /// each.
    pub fn read() -> Desktop {
        Desktop::request().wait()
    }

    /// Starts reading the desktop's settings on a thread of its own, to be
    /// had with [`PendingDesktop::wait`]: an app that asks before the rest
    /// of its startup (making its `Application`, starting the GPU) waits
    /// for the portal alongside it rather than after.
    ///
    /// Asked for that early, it has the interface's font made ready with
    /// the system's too, which the first frame would otherwise wait for.
    pub fn request() -> PendingDesktop {
        crate::icons::expect_fonts();
        PendingDesktop {
            receive: source::request(),
            deadline: std::time::Instant::now() + READ_WAIT,
        }
    }
}

/// How long [`Desktop::read`] waits for the portal at most: as long as the
/// core waits for the colour scheme before the first window.
pub const READ_WAIT: Duration = Duration::from_millis(250);

/// The desktop's settings on their way ([`Desktop::request`]).
pub struct PendingDesktop {
    /// Hung up on where they couldn't be read.
    receive: Option<std::sync::mpsc::Receiver<Desktop>>,
    deadline: std::time::Instant,
}

impl PendingDesktop {
    /// The settings, waiting for the portal until [`READ_WAIT`] after they
    /// were asked for: the [`Default`] if it hasn't answered by then.
    pub fn wait(self) -> Desktop {
        let wait = self
            .deadline
            .saturating_duration_since(std::time::Instant::now());
        self.receive
            .and_then(|receive| receive.recv_timeout(wait).ok())
            .unwrap_or_default()
    }
}

/// Follows changes to the desktop's settings for as long as the app runs: the
/// [`Style`] global takes the new accent and contrast, text takes the new
/// scale, Skaera turns motion on or off, and the [`ButtonLayout`] and
/// [`TitlebarAction`] globals change with the desktop's. One portal proxy and
/// one stream of its changes, those to other settings passed over.
pub fn follow(cx: &mut App) {
    let window = !cx.has_global::<FollowingWindowSettings>();
    if window {
        cx.set_global(FollowingWindowSettings);
    }
    source::follow(cx, true, window);
}

/// Applies the desktop's accessibility settings: the [`Style`] global in
/// its high-contrast palette or not, and text at its scale. Every window is
/// drawn again.
pub fn apply_accessibility(high_contrast: bool, text_scale: f32, cx: &mut App) {
    crate::style::text::set_scale(text_scale);
    if let Some(style) = cx.try_global::<Style>() {
        let style = style.with_high_contrast(high_contrast);
        cx.set_global(style);
    }
    cx.refresh_windows();
}

/// Reads where the desktop puts the window buttons and what a double click on
/// a title bar does, into the [`ButtonLayout`] and [`TitlebarAction`] globals,
/// and follows them for as long as the app runs, redrawing every window as
/// they change. [`crate::init`] does this; it's here for an app that sets the
/// rest up itself.
pub fn follow_window_settings(cx: &mut App) {
    // Once for the app, however often it's asked (once a window, say).
    if cx.has_global::<FollowingWindowSettings>() {
        return;
    }
    cx.set_global(FollowingWindowSettings);
    source::follow(cx, false, true);
}

/// Marks the window settings as followed.
struct FollowingWindowSettings;

impl skaera::Global for FollowingWindowSettings {}

#[cfg(test)]
mod tests {
    use super::*;

    #[skaera::test]
    fn high_contrast_and_large_text_apply_to_every_window(cx: &mut skaera::TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, DEFAULT_ACCENT));
            apply_accessibility(true, 1.25, cx);
            assert!(cx.global::<Style>().high_contrast);
            assert_eq!(crate::style::text::scale(), 1.25);
            apply_accessibility(false, 1., cx);
            assert!(!cx.global::<Style>().high_contrast);
            assert_eq!(crate::style::text::scale(), 1.);
        });
    }
}
