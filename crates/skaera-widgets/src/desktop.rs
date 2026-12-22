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
use ashpd::desktop::settings::Namespace;
use ashpd::zvariant::{OwnedValue, Value};
use futures_lite::StreamExt;
use skaera::App;
use std::collections::HashMap;
use std::time::Duration;

/// Where the portal keeps the accent and its own contrast setting.
const APPEARANCE: &str = "org.freedesktop.appearance";
const ACCENT: &str = "accent-color";
const CONTRAST: &str = "contrast";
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
        let (send, receive) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("desktop settings".into())
            .spawn(move || {
                let read = futures_lite::future::block_on(async {
                    let settings = ashpd::desktop::settings::Settings::new().await.ok()?;
                    settings.read_all(&NAMESPACES).await.ok()
                });
                let _ = send.send(read);
            })
            .is_ok();
        PendingDesktop {
            receive: started.then_some(receive),
            deadline: std::time::Instant::now() + READ_WAIT,
        }
    }

    /// The settings `all` holds (namespaces of keys, as the portal's
    /// `ReadAll` answers), the [`Default`] for any missing. The portal's
    /// own contrast wins over GNOME's.
    fn from_settings(all: &HashMap<String, Namespace>) -> Desktop {
        let mut desktop = Desktop::default();
        let mut contrast = None;
        for (namespace, keys) in all {
            for (key, value) in keys {
                match Change::of(namespace, key, value) {
                    Some(Change::Accent(accent)) => desktop.accent = accent,
                    Some(Change::Animations(on)) => desktop.animations = on,
                    Some(Change::Contrast(high)) => contrast = Some(high),
                    Some(Change::GnomeHighContrast(high)) => desktop.high_contrast = high,
                    Some(Change::TextScale(scale)) => desktop.text_scale = scale,
                    Some(Change::Buttons(buttons)) => desktop.buttons = buttons,
                    Some(Change::Titlebar(titlebar)) => desktop.titlebar = titlebar,
                    None => {}
                }
            }
        }
        if let Some(high) = contrast {
            desktop.high_contrast = high;
        }
        desktop
    }
}

/// How long [`Desktop::read`] waits for the portal at most: as long as the
/// core waits for the colour scheme before the first window.
pub const READ_WAIT: Duration = Duration::from_millis(250);

/// The namespaces the widgets read from the portal.
const NAMESPACES: [&str; 4] = [APPEARANCE, INTERFACE, A11Y_INTERFACE, WM];

/// The desktop's settings on their way ([`Desktop::request`]).
pub struct PendingDesktop {
    receive: Option<std::sync::mpsc::Receiver<Option<HashMap<String, Namespace>>>>,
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
            .and_then(|receive| receive.recv_timeout(wait).ok().flatten())
            .map_or_else(Desktop::default, |all| Desktop::from_settings(&all))
    }
}

/// A setting the widgets follow, as it changed.
#[derive(Debug, PartialEq)]
enum Change {
    Accent(u32),
    Animations(bool),
    /// The portal's own contrast.
    Contrast(bool),
    /// GNOME's High Contrast, for a portal without its own.
    GnomeHighContrast(bool),
    TextScale(f32),
    Buttons(ButtonLayout),
    Titlebar(TitlebarAction),
}

impl Change {
    /// The setting `key` in `namespace` at `value`, if it's one the widgets
    /// follow and it reads.
    fn of(namespace: &str, key: &str, value: &OwnedValue) -> Option<Change> {
        let value = match value.downcast_ref::<Value>() {
            Ok(inner) => inner.try_to_owned().ok()?,
            Err(_) => value.try_clone().ok()?,
        };
        Some(match (namespace, key) {
            (APPEARANCE, ACCENT) => {
                let (r, g, b) = <(f64, f64, f64)>::try_from(value).ok()?;
                Change::Accent(rgb(&ashpd::desktop::Color::new(r, g, b))?)
            }
            (APPEARANCE, CONTRAST) => Change::Contrast(u32::try_from(value).ok()? == 1),
            (INTERFACE, ANIMATIONS) => Change::Animations(bool::try_from(value).ok()?),
            (INTERFACE, TEXT_SCALE) => Change::TextScale(f64::try_from(value).ok()? as f32),
            (A11Y_INTERFACE, HIGH_CONTRAST) => {
                Change::GnomeHighContrast(bool::try_from(value).ok()?)
            }
            (WM, BUTTON_LAYOUT) => {
                Change::Buttons(ButtonLayout::parse(&String::try_from(value).ok()?))
            }
            (WM, DOUBLE_CLICK) => {
                Change::Titlebar(TitlebarAction::parse(&String::try_from(value).ok()?))
            }
            _ => return None,
        })
    }

    /// Whether it's a window setting ([`follow_window_settings`]).
    fn is_window(&self) -> bool {
        matches!(self, Change::Buttons(_) | Change::Titlebar(_))
    }

    /// Applies it, drawing every window again.
    fn apply(self, cx: &mut App) {
        match self {
            Change::Accent(colour) => {
                let style = cx.global::<Style>().with_accent(colour);
                cx.set_global(style);
            }
            Change::Animations(on) => cx.set_animations_enabled(on),
            Change::Contrast(high) | Change::GnomeHighContrast(high) => {
                apply_accessibility(high, crate::style::text::scale(), cx)
            }
            Change::TextScale(scale) => {
                let high = cx
                    .try_global::<Style>()
                    .is_some_and(|style| style.high_contrast);
                apply_accessibility(high, scale, cx)
            }
            Change::Buttons(buttons) => cx.set_global(buttons),
            Change::Titlebar(titlebar) => cx.set_global(titlebar),
        }
        cx.refresh_windows();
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
    follow_settings(cx, true, window);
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
    follow_settings(cx, false, true);
}

/// Marks the window settings as followed.
struct FollowingWindowSettings;

impl skaera::Global for FollowingWindowSettings {}

/// Follows the settings the widgets take (`look`: the accent, motion,
/// contrast and text size) and the window settings (`window`, read now as
/// well), through one proxy and one stream of the portal's changes.
fn follow_settings(cx: &mut App, look: bool, window: bool) {
    cx.spawn(async move |cx| {
        let Ok(settings) = ashpd::desktop::settings::Settings::new().await else {
            return;
        };
        // Listening before reading, so a change between the two isn't lost.
        let Ok(changes) = settings.receive_setting_changed().await else {
            return;
        };
        if window && let Ok(all) = settings.read_all(&[WM]).await {
            let now: Vec<Change> = all
                .iter()
                .flat_map(|(namespace, keys)| {
                    keys.iter()
                        .filter_map(|(key, value)| Change::of(namespace, key, value))
                })
                .filter(Change::is_window)
                .collect();
            if cx
                .update(|cx| now.into_iter().for_each(|change| change.apply(cx)))
                .is_err()
            {
                return;
            }
        }
        let mut changes = std::pin::pin!(changes);
        while let Some(setting) = changes.next().await {
            let Some(change) = Change::of(setting.namespace(), setting.key(), setting.value())
            else {
                continue;
            };
            let followed = if change.is_window() { window } else { look };
            if !followed {
                continue;
            }
            if cx.update(|cx| change.apply(cx)).is_err() {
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

    fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(value.into()).unwrap()
    }

    /// The portal's settings read as the widgets take them, one answer for
    /// all; others passed over.
    #[test]
    fn settings_read_from_one_answer() {
        let namespace = |pairs: Vec<(&str, OwnedValue)>| -> Namespace {
            pairs
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect()
        };
        let mut all = HashMap::new();
        all.insert(
            APPEARANCE.to_string(),
            namespace(vec![
                (ACCENT, owned((0.208, 0.518, 0.894))),
                (CONTRAST, owned(0u32)),
                ("color-scheme", owned(1u32)),
            ]),
        );
        all.insert(
            INTERFACE.to_string(),
            namespace(vec![
                (ANIMATIONS, owned(false)),
                (TEXT_SCALE, owned(1.25f64)),
                ("clock-format", owned("24h")),
            ]),
        );
        // GNOME's High Contrast is on, but the portal's own says not: the
        // portal's wins.
        all.insert(
            A11Y_INTERFACE.to_string(),
            namespace(vec![(HIGH_CONTRAST, owned(true))]),
        );
        all.insert(
            WM.to_string(),
            namespace(vec![(BUTTON_LAYOUT, owned("close:"))]),
        );
        let desktop = Desktop::from_settings(&all);
        assert_eq!(desktop.accent, 0x3584e4);
        assert!(!desktop.animations);
        assert!(!desktop.high_contrast);
        assert_eq!(desktop.text_scale, 1.25);
        assert_eq!(desktop.buttons, ButtonLayout::parse("close:"));
        assert_eq!(desktop.titlebar, TitlebarAction::default());
        // Without the portal's own, GNOME's counts.
        all.get_mut(APPEARANCE).unwrap().remove(CONTRAST);
        assert!(Desktop::from_settings(&all).high_contrast);
        assert_eq!(Desktop::from_settings(&HashMap::new()), Desktop::default());
        assert_eq!(Change::of(INTERFACE, "clock-format", &owned("24h")), None);
        assert_eq!(
            Change::of(APPEARANCE, CONTRAST, &owned(1u32)),
            Some(Change::Contrast(true))
        );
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
