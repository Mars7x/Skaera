//! The desktop's accent colour, whether it plays animations, its
//! accessibility settings (High Contrast and Large Text), where it puts the
//! window buttons and what a double click on a title bar does, from the XDG
//! Settings portal, followed for as long as the app runs.
//!
//! Skaera follows the colour scheme itself (`Window::appearance`), but none of
//! these, so they're read here, through `ashpd`, the portal crate Skaera
//! already uses:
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

use crate::style::{DEFAULT_ACCENT, Style};
use crate::window::{ButtonLayout, TitlebarAction};
use ashpd::desktop::settings::Contrast;
use futures_lite::StreamExt;
use skaera::App;
use std::time::Duration;

/// Where GNOME (and the portal) keep whether the desktop plays animations.
const INTERFACE: &str = "org.gnome.desktop.interface";
const ANIMATIONS: &str = "enable-animations";
/// Where GNOME keeps how much larger text is drawn (Large Text is 1.25).
const TEXT_SCALE: &str = "text-scaling-factor";
/// Where GNOME keeps High Contrast. The portal's own
/// `org.freedesktop.appearance contrast` is read first; this is for a
/// portal too old to have it, and can go once every supported GNOME's
/// portal does (GNOME 47 and later).
const A11Y_INTERFACE: &str = "org.gnome.desktop.a11y.interface";
const HIGH_CONTRAST: &str = "high-contrast";
/// Where GNOME keeps the window buttons' places and the title bar's double
/// click.
const WM: &str = "org.gnome.desktop.wm.preferences";
const BUTTON_LAYOUT: &str = "button-layout";
const DOUBLE_CLICK: &str = "action-double-click-titlebar";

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
    /// The desktop's settings now, waiting at most half a second for the
    /// portal so a slow or missing one never delays the window: the
    /// [`Default`] otherwise. Read before the first frame, so the window
    /// never repaints in a new colour, or starts moving, as it appears.
    pub fn read() -> Desktop {
        #[derive(Default)]
        struct Read {
            accent: Option<u32>,
            animations: Option<bool>,
            high_contrast: Option<bool>,
            text_scale: Option<f64>,
            buttons: Option<String>,
            titlebar: Option<String>,
        }
        let read = futures_lite::future::block_on(futures_lite::future::or(
            async {
                let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
                    return Read::default();
                };
                Read {
                    accent: settings.accent_color().await.ok().and_then(|c| rgb(&c)),
                    animations: settings.read::<bool>(INTERFACE, ANIMATIONS).await.ok(),
                    high_contrast: high_contrast(&settings).await,
                    text_scale: settings.read::<f64>(INTERFACE, TEXT_SCALE).await.ok(),
                    buttons: settings.read::<String>(WM, BUTTON_LAYOUT).await.ok(),
                    titlebar: settings.read::<String>(WM, DOUBLE_CLICK).await.ok(),
                }
            },
            async {
                async_io::Timer::after(Duration::from_millis(500)).await;
                Read::default()
            },
        ));
        let Read {
            accent,
            animations,
            high_contrast,
            text_scale,
            buttons,
            titlebar,
        } = read;
        let fallback = Desktop::default();
        Desktop {
            accent: accent.unwrap_or(fallback.accent),
            animations: animations.unwrap_or(fallback.animations),
            high_contrast: high_contrast.unwrap_or(fallback.high_contrast),
            text_scale: text_scale.map_or(fallback.text_scale, |scale| scale as f32),
            buttons: buttons.map_or(fallback.buttons, |value| ButtonLayout::parse(&value)),
            titlebar: titlebar.map_or(fallback.titlebar, |value| TitlebarAction::parse(&value)),
        }
    }
}

/// Whether the desktop asks for high contrast: the portal's own setting,
/// or GNOME's where the portal hasn't it. `None` when neither is there.
async fn high_contrast(settings: &ashpd::desktop::settings::Settings<'_>) -> Option<bool> {
    match settings.contrast().await {
        Ok(contrast) => Some(contrast == Contrast::High),
        Err(_) => settings
            .read::<bool>(A11Y_INTERFACE, HIGH_CONTRAST)
            .await
            .ok(),
    }
}

/// Follows changes to the desktop's settings for as long as the app runs:
/// the [`Style`] global takes the new accent and contrast, text takes the
/// new scale, Skaera turns motion on or off, and the [`ButtonLayout`] and
/// [`TitlebarAction`] globals change with GNOME's.
pub fn follow(cx: &mut App) {
    follow_accent(cx);
    follow_animations(cx);
    follow_accessibility(cx);
    follow_window_settings(cx);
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

/// Follows High Contrast and Large Text.
fn follow_accessibility(cx: &mut App) {
    cx.spawn(async move |cx| {
        let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
            return;
        };
        let Ok(changes) = settings.receive_setting_changed().await else {
            return;
        };
        let mut changes = std::pin::pin!(changes);
        while let Some(setting) = changes.next().await {
            let (namespace, key) = (setting.namespace(), setting.key());
            let high_contrast = match (namespace, key) {
                ("org.freedesktop.appearance", "contrast") => {
                    u32::try_from(setting.value()).ok().map(|value| value == 1)
                }
                (A11Y_INTERFACE, HIGH_CONTRAST) => bool::try_from(setting.value()).ok(),
                _ => None,
            };
            let text_scale = match (namespace, key) {
                (INTERFACE, TEXT_SCALE) => f64::try_from(setting.value()).ok(),
                _ => None,
            };
            if high_contrast.is_none() && text_scale.is_none() {
                continue;
            }
            let updated = cx.update(|cx| {
                let contrast = high_contrast.unwrap_or_else(|| {
                    cx.try_global::<Style>()
                        .is_some_and(|style| style.high_contrast)
                });
                let scale = text_scale.map_or_else(crate::style::text::scale, |s| s as f32);
                apply_accessibility(contrast, scale, cx);
            });
            if updated.is_err() {
                return;
            }
        }
    })
    .detach();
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

impl skaera::Global for FollowingWindowSettings {}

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
