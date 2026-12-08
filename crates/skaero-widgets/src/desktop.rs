//! The desktop's accent colour, whether it plays animations, where it puts
//! the window buttons and what a double click on a title bar does, from the
//! XDG Settings portal, followed for as long as the app runs.
//!
//! Skaero follows the colour scheme itself (`Window::appearance`), but none of
//! these, so they're read here, from `org.freedesktop.appearance
//! accent-color`, `org.gnome.desktop.interface enable-animations`, and
//! `org.gnome.desktop.wm.preferences button-layout` and
//! `action-double-click-titlebar`, through `ashpd`, the portal crate Skaero
//! already uses.

use crate::style::{DEFAULT_ACCENT, Style};
use crate::window::{ButtonLayout, TitlebarAction};
use futures_lite::StreamExt;
use skaero::App;
use std::time::Duration;

/// Where GNOME (and the portal) keep whether the desktop plays animations.
const INTERFACE: &str = "org.gnome.desktop.interface";
const ANIMATIONS: &str = "enable-animations";
/// Where GNOME keeps the window buttons' places and the title bar's double
/// click.
const WM: &str = "org.gnome.desktop.wm.preferences";
const BUTTON_LAYOUT: &str = "button-layout";
const DOUBLE_CLICK: &str = "action-double-click-titlebar";

/// What the widgets take from the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desktop {
    /// The accent, 0xRRGGBB.
    pub accent: u32,
    /// Whether it plays animations; with them off, motion happens at once
    /// (`motion::animate`).
    pub animations: bool,
    /// Where the window buttons go.
    pub buttons: ButtonLayout,
    /// What a double click on a header does.
    pub titlebar: TitlebarAction,
}

impl Default for Desktop {
    /// GNOME's: blue, with animations on, Close at the end, and a double
    /// click maximizing.
    fn default() -> Self {
        Desktop {
            accent: DEFAULT_ACCENT,
            animations: true,
            buttons: ButtonLayout::default(),
            titlebar: TitlebarAction::default(),
        }
    }
}

impl Desktop {
    /// The desktop's settings now, waiting at most half a second for the
    /// portal so a slow or missing one never delays the window: the
    /// [`Default`] otherwise. Read before the first frame, so the window
    /// never repaints in a new colour, or starts moving, as it appears.
    pub fn read() -> Desktop {
        let (accent, animations, buttons, titlebar) =
            futures_lite::future::block_on(futures_lite::future::or(
                async {
                    let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
                        return (None, None, None, None);
                    };
                    let accent = settings.accent_color().await.ok().and_then(|c| rgb(&c));
                    let animations = settings.read::<bool>(INTERFACE, ANIMATIONS).await.ok();
                    let buttons = settings.read::<String>(WM, BUTTON_LAYOUT).await.ok();
                    let titlebar = settings.read::<String>(WM, DOUBLE_CLICK).await.ok();
                    (accent, animations, buttons, titlebar)
                },
                async {
                    async_io::Timer::after(Duration::from_millis(500)).await;
                    (None, None, None, None)
                },
            ));
        let fallback = Desktop::default();
        Desktop {
            accent: accent.unwrap_or(fallback.accent),
            animations: animations.unwrap_or(fallback.animations),
            buttons: buttons.map_or(fallback.buttons, |value| ButtonLayout::parse(&value)),
            titlebar: titlebar.map_or(fallback.titlebar, |value| TitlebarAction::parse(&value)),
        }
    }
}

/// Follows changes to the desktop's settings for as long as the app runs:
/// the [`Style`] global takes the new accent, Skaero turns motion on or off,
/// and the [`ButtonLayout`] and [`TitlebarAction`] globals change with
/// GNOME's.
pub fn follow(cx: &mut App) {
    follow_accent(cx);
    follow_animations(cx);
    follow_window_settings(cx);
}

/// Reads where GNOME puts the window buttons and what a double click on a
/// title bar does, into the [`ButtonLayout`] and [`TitlebarAction`]
/// globals, and follows them for as long as the app runs, redrawing every
/// window as they change. [`crate::init`] does this; it's here for an app
/// that sets the rest up itself.
pub fn follow_window_settings(cx: &mut App) {
    // Once for the app, however often it's asked (once a window, say).
    if cx.has_global::<FollowingWindowSettings>() {
        return;
    }
    cx.set_global(FollowingWindowSettings);
    follow_wm_setting(cx, BUTTON_LAYOUT, |value, cx| {
        cx.set_global(ButtonLayout::parse(value))
    });
    follow_wm_setting(cx, DOUBLE_CLICK, |value, cx| {
        cx.set_global(TitlebarAction::parse(value))
    });
}

/// Marks the window settings as followed.
struct FollowingWindowSettings;

impl skaero::Global for FollowingWindowSettings {}

/// Applies GNOME's window manager setting `key` now, and again each time it
/// changes, redrawing every window.
fn follow_wm_setting(cx: &mut App, key: &'static str, apply: fn(&str, &mut App)) {
    cx.spawn(async move |cx| {
        let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
            return;
        };
        // Listening before reading, so a change between the two isn't lost.
        let changes = settings
            .receive_setting_changed_with_args::<String>(WM, key)
            .await
            .ok();
        if let Ok(value) = settings.read::<String>(WM, key).await
            && cx
                .update(|cx| {
                    apply(&value, cx);
                    cx.refresh_windows();
                })
                .is_err()
        {
            return;
        }
        let Some(changes) = changes else {
            return;
        };
        let mut changes = std::pin::pin!(changes);
        while let Some(value) = changes.next().await {
            let Ok(value) = value else {
                continue;
            };
            let updated = cx.update(|cx| {
                apply(&value, cx);
                cx.refresh_windows();
            });
            if updated.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Follows the animations setting, turning motion on or off.
fn follow_animations(cx: &mut App) {
    cx.spawn(async move |cx| {
        let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
            return;
        };
        let Ok(changes) = settings
            .receive_setting_changed_with_args::<bool>(INTERFACE, ANIMATIONS)
            .await
        else {
            return;
        };
        let mut changes = std::pin::pin!(changes);
        while let Some(on) = changes.next().await {
            let Ok(on) = on else {
                continue;
            };
            if cx.update(|cx| cx.set_animations_enabled(on)).is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Follows changes to the accent, repainting every window with the new one.
fn follow_accent(cx: &mut App) {
    cx.spawn(async move |cx| {
        let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
            return;
        };
        let Ok(changes) = settings.receive_accent_color_changed().await else {
            return;
        };
        let mut changes = std::pin::pin!(changes);
        while let Some(colour) = changes.next().await {
            let Some(colour) = rgb(&colour) else {
                continue;
            };
            let updated = cx.update(|cx| {
                let style = cx.global::<Style>().with_accent(colour);
                cx.set_global(style);
                cx.refresh_windows();
            });
            if updated.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// A portal colour as 0xRRGGBB. The portal sends channels out of range when
/// the desktop has no accent; that is `None`.
pub fn rgb(colour: &ashpd::desktop::Color) -> Option<u32> {
    [colour.red(), colour.green(), colour.blue()]
        .into_iter()
        .try_fold(0, |out, channel| {
            (0. ..=1.)
                .contains(&channel)
                .then(|| (out << 8) | (channel * 255.).round() as u32)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_colours_become_rgb() {
        let blue = ashpd::desktop::Color::new(0.208, 0.518, 0.894);
        assert_eq!(rgb(&blue), Some(0x3584e4));
        assert_eq!(rgb(&ashpd::desktop::Color::new(-1., -1., -1.)), None);
    }
}
