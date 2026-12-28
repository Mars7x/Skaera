//! The desktop's settings from the XDG Settings portal.

use super::{Desktop, apply_accessibility};
use crate::style::Style;
use crate::window::{ButtonLayout, TitlebarAction};
use futures_lite::StreamExt;
use skaera::App;
use skaera_portal::OwnedValue;
use skaera_portal::settings::{self, Namespace, plain};
use std::collections::HashMap;
use std::sync::mpsc::Receiver;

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

/// The namespaces the widgets read from the portal.
const NAMESPACES: [&str; 4] = [APPEARANCE, INTERFACE, A11Y_INTERFACE, WM];

/// Asks the portal for them on a thread of its own. It hangs up without an
/// answer if the portal can't be asked.
pub(super) fn request() -> Option<Receiver<Desktop>> {
    let (send, receive) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("desktop settings".into())
        .spawn(move || {
            if let Ok(all) = skaera_portal::wait(settings::read(&NAMESPACES)) {
                let _ = send.send(from_settings(&all));
            }
        })
        .is_ok();
    started.then_some(receive)
}

/// The settings `all` holds (namespaces of keys, as the portal's
/// `ReadAll` answers), the [`Default`](Desktop) for any missing. The portal's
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
        let value = plain(value);
        Some(match (namespace, key) {
            (APPEARANCE, ACCENT) => {
                let (r, g, b) = <(f64, f64, f64)>::try_from(value.try_clone().ok()?).ok()?;
                Change::Accent(rgb((r, g, b))?)
            }
            (APPEARANCE, CONTRAST) => Change::Contrast(u32::try_from(value).ok()? == 1),
            (INTERFACE, ANIMATIONS) => Change::Animations(bool::try_from(value).ok()?),
            (INTERFACE, TEXT_SCALE) => Change::TextScale(f64::try_from(value).ok()? as f32),
            (A11Y_INTERFACE, HIGH_CONTRAST) => {
                Change::GnomeHighContrast(bool::try_from(value).ok()?)
            }
            (WM, BUTTON_LAYOUT) => {
                Change::Buttons(ButtonLayout::parse(<&str>::try_from(value).ok()?))
            }
            (WM, DOUBLE_CLICK) => {
                Change::Titlebar(TitlebarAction::parse(<&str>::try_from(value).ok()?))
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

/// Follows the settings the widgets take (`look`: the accent, motion,
/// contrast and text size) and the window settings (`window`, read now as
/// well), through one stream of the portal's changes.
pub(super) fn follow(cx: &mut App, look: bool, window: bool) {
    cx.spawn(async move |cx| {
        // Listening before reading, so a change between the two isn't lost.
        let Ok(mut changes) = settings::changes().await else {
            return;
        };
        if window && let Ok(all) = settings::read(&[WM]).await {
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
        while let Some(setting) = changes.next().await {
            let Some(change) = Change::of(&setting.namespace, &setting.key, &setting.value)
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

/// A portal colour (its red, green and blue) as 0xRRGGBB. The portal sends
/// channels out of range when the desktop has no accent; that is `None`.
pub fn rgb((red, green, blue): (f64, f64, f64)) -> Option<u32> {
    [red, green, blue]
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
    use skaera_portal::Value;

    #[test]
    fn portal_colours_become_rgb() {
        assert_eq!(rgb((0.208, 0.518, 0.894)), Some(0x3584e4));
        assert_eq!(rgb((-1., -1., -1.)), None);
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
        let desktop = from_settings(&all);
        assert_eq!(desktop.accent, 0x3584e4);
        assert!(!desktop.animations);
        assert!(!desktop.high_contrast);
        assert_eq!(desktop.text_scale, 1.25);
        assert_eq!(desktop.buttons, ButtonLayout::parse("close:"));
        assert_eq!(desktop.titlebar, TitlebarAction::default());
        // Without the portal's own, GNOME's counts.
        all.get_mut(APPEARANCE).unwrap().remove(CONTRAST);
        assert!(from_settings(&all).high_contrast);
        assert_eq!(from_settings(&HashMap::new()), Desktop::default());
        assert_eq!(Change::of(INTERFACE, "clock-format", &owned("24h")), None);
        assert_eq!(
            Change::of(APPEARANCE, CONTRAST, &owned(1u32)),
            Some(Change::Contrast(true))
        );
    }
}
