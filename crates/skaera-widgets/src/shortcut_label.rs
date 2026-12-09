//! A keyboard shortcut drawn as key caps, as GTK's `GtkShortcutLabel`: one
//! small rounded cap a key, "Ctrl", "Shift" and "N" side by side.
//!
//! A shortcut is written either as Skaera binds keys (`"ctrl-shift-n"`) or
//! as people read them (`"Ctrl+Shift+N"`); both draw the same caps, and both
//! read the same to screen readers, as the keys joined by "+" ([`spoken`]).
//!
//! Menus draw their items' shortcuts with it, [`ShortcutLabel::compact`];
//! a shortcuts window draws it full size. Given an id it's a label screen
//! readers hear; without one it's drawn only, for a control (a menu item)
//! that carries the shortcut itself.

use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{App, Div, ElementId, FontWeight, SharedString, Window, div, px};

/// How tall a cap is, full size and compact.
const HEIGHT: f32 = 26.;
const COMPACT_HEIGHT: f32 = 20.;
/// The room either side of a cap's text.
const PADDING: f32 = 8.;
const COMPACT_PADDING: f32 = 6.;
/// Between caps.
pub(crate) const GAP: f32 = 4.;

/// The keys of `shortcut`, each as its cap says it: modifiers first
/// ("Ctrl", "Alt", "Shift", "Super"), then the key. A word to do
/// ("click") is as it's written.
pub fn keys(shortcut: &str) -> Vec<SharedString> {
    parts(shortcut)
        .into_iter()
        .map(|part| match part {
            Part::Key(key) | Part::Word(key) => key,
        })
        .collect()
}

/// A piece of a shortcut: a key, drawn as a cap, or a word saying what to
/// do with the pointer or keyboard ("click", "scroll up", "start typing"),
/// drawn as words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Key(SharedString),
    Word(SharedString),
}

/// The pieces of `shortcut`. Written as people read it ("Ctrl+click"), a
/// piece in lower case of more than one letter, or one with a space in it,
/// is a word; written as Skaera binds keys ("ctrl-shift-n") every piece is a
/// key.
pub fn parts(shortcut: &str) -> Vec<Part> {
    let readable = shortcut.len() > 1 && shortcut.contains('+');
    let pieces: Vec<&str> = if readable {
        split_keeping_last(shortcut, '+')
    } else if shortcut.contains(' ') {
        vec![shortcut]
    } else {
        split_keeping_last(shortcut, '-')
    };
    pieces
        .into_iter()
        .map(|piece| {
            let lower = piece.chars().next().is_some_and(char::is_lowercase);
            let word = piece.contains(' ') || (readable && lower && piece.chars().count() > 1);
            if word {
                Part::Word(piece.to_owned().into())
            } else {
                Part::Key(name(piece))
            }
        })
        .collect()
}

/// `shortcut` split at `separator`, where the separator can also be the
/// key itself at its end ("ctrl--", "Ctrl++").
fn split_keeping_last(shortcut: &str, separator: char) -> Vec<&str> {
    let doubled = format!("{separator}{separator}");
    if let Some(head) = shortcut.strip_suffix(doubled.as_str()) {
        let mut parts: Vec<&str> = head.split(separator).filter(|p| !p.is_empty()).collect();
        parts.push(&shortcut[shortcut.len() - 1..]);
        return parts;
    }
    if shortcut.len() == 1 {
        return vec![shortcut];
    }
    shortcut
        .split(separator)
        .filter(|p| !p.is_empty())
        .collect()
}

/// A key's name as its cap says it.
fn name(key: &str) -> SharedString {
    let lower = key.to_lowercase();
    let named = match lower.as_str() {
        "ctrl" | "control" => "Ctrl",
        "alt" => "Alt",
        "shift" => "Shift",
        "super" | "platform" | "cmd" | "meta" | "win" => "Super",
        "enter" | "return" => "Enter",
        "escape" | "esc" => "Esc",
        "space" => "Space",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page Up",
        "pagedown" => "Page Down",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "menu" => "Menu",
        "plus" => "+",
        "minus" => "−",
        _ => {
            let mut chars = key.chars();
            return match (chars.next(), chars.next()) {
                (Some(only), None) => only.to_uppercase().collect::<String>().into(),
                // "f10" and the like.
                (Some('f' | 'F'), Some(_)) if key[1..].chars().all(|c| c.is_ascii_digit()) => {
                    format!("F{}", &key[1..]).into()
                }
                (Some(first), Some(_)) => {
                    format!("{}{}", first.to_uppercase(), &key[first.len_utf8()..]).into()
                }
                (None, _) => SharedString::default(),
            };
        }
    };
    named.into()
}

/// `shortcut` as a screen reader reads it: its keys joined by "+",
/// "Ctrl+Shift+N".
pub fn spoken(shortcut: &str) -> SharedString {
    keys(shortcut)
        .iter()
        .map(|key| key.as_ref())
        .collect::<Vec<&str>>()
        .join("+")
        .into()
}

/// A cap's height and the room either side of its text.
pub(crate) fn metrics(compact: bool) -> (f32, f32) {
    if compact {
        (COMPACT_HEIGHT, COMPACT_PADDING)
    } else {
        (HEIGHT, PADDING)
    }
}

/// How wide the caps of `shortcut` are, given how wide each key's text is
/// laid out (`measure`).
/// A cap's edge, each side.
const EDGE: f32 = 1.;

pub(crate) fn width(shortcut: &str, compact: bool, measure: impl Fn(&str) -> f32) -> f32 {
    let (height, padding) = metrics(compact);
    let caps = keys(shortcut);
    let caps_width: f32 = caps
        .iter()
        // Its edge either side, as drawn (`build`), with its padding.
        .map(|key| (measure(key) + 2. * (padding + EDGE)).ceil().max(height))
        .sum();
    caps_width + GAP * caps.len().saturating_sub(1) as f32
}

/// A shortcut as key caps: `ShortcutLabel::new("ctrl-shift-n")`.
#[derive(IntoElement)]
pub struct ShortcutLabel {
    shortcut: SharedString,
    id: Option<ElementId>,
    compact: bool,
    muted: bool,
}

impl ShortcutLabel {
    /// The caps for `shortcut`, `"ctrl-shift-n"` or `"Ctrl+Shift+N"`.
    pub fn new(shortcut: impl Into<SharedString>) -> Self {
        ShortcutLabel {
            shortcut: shortcut.into(),
            id: None,
            compact: false,
            muted: false,
        }
    }

    /// A label screen readers hear as its keys ("Ctrl+Shift+N"), under
    /// element id `id`. Without one it's drawn only.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Smaller caps, for a menu item's end.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// The caps' text in the muted colour, as beside a menu item's label.
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// The caps drawn in `style`.
    pub fn build(self, style: &Style) -> Div {
        let (height, padding) = metrics(self.compact);
        let caps = parts(&self.shortcut).into_iter().map(|part| {
            let key = match part {
                Part::Key(key) => key,
                // Something to do, not a key: words beside the caps.
                Part::Word(word) => {
                    return div()
                        .flex_none()
                        .text_size(text::CAPTION.px())
                        .line_height(text::CAPTION.line_px())
                        .text_color(style.muted)
                        .whitespace_nowrap()
                        .child(word);
                }
            };
            div()
                .flex_none()
                .min_w(px(height))
                .h(px(height))
                .px(px(padding))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(if self.compact { 6. } else { 8. }))
                .bg(style.fill)
                // An edge all round, deeper along the foot as a key's, so
                // the cap reads on any row: in a menu, a lit row's fill is
                // the cap's own.
                .border_1()
                .border_b_2()
                .border_color(style.control_edge)
                .text_size(text::CAPTION.px())
                .line_height(text::CAPTION.line_px())
                .font_weight(FontWeight::SEMIBOLD)
                // Its key in full strength, muted only a little beside a
                // menu item's label: muted on the cap's fill didn't read.
                .text_color(if self.muted {
                    style.text.opacity(0.8)
                } else {
                    style.text
                })
                .whitespace_nowrap()
                .child(key)
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(GAP))
            .children(caps)
    }
}

impl RenderOnce for ShortcutLabel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let spoken = spoken(&self.shortcut);
        match self.id.clone() {
            Some(id) => self
                .build(&style)
                .id(id)
                .role(skaera::Role::Label)
                .aria_label(spoken)
                .into_any_element(),
            None => self.build(&style).into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(shortcut: &str) -> Vec<String> {
        keys(shortcut).iter().map(|key| key.to_string()).collect()
    }

    #[test]
    fn a_shortcut_is_read_either_way_its_written() {
        assert_eq!(names("ctrl-shift-n"), ["Ctrl", "Shift", "N"]);
        assert_eq!(names("Ctrl+Shift+N"), ["Ctrl", "Shift", "N"]);
        assert_eq!(names("alt-enter"), ["Alt", "Enter"]);
        assert_eq!(names("Delete"), ["Delete"]);
        assert_eq!(names("f2"), ["F2"]);
        assert_eq!(names("Ctrl+\\"), ["Ctrl", "\\"]);
        assert_eq!(names("Ctrl+?"), ["Ctrl", "?"]);
        assert_eq!(names("ctrl--"), ["Ctrl", "-"]);
        assert_eq!(names("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(names("+"), ["+"]);
        assert_eq!(names("super-pageup"), ["Super", "Page Up"]);
        assert_eq!(spoken("ctrl-shift-n"), "Ctrl+Shift+N");
        assert_eq!(names("Ctrl+Plus"), ["Ctrl", "+"]);
        assert_eq!(names("Ctrl+Minus"), ["Ctrl", "−"]);
    }

    #[test]
    fn words_to_do_are_words_not_caps() {
        assert_eq!(
            parts("Ctrl+click"),
            [Part::Key("Ctrl".into()), Part::Word("click".into())]
        );
        assert_eq!(
            parts("Ctrl+scroll up"),
            [Part::Key("Ctrl".into()), Part::Word("scroll up".into())]
        );
        assert_eq!(parts("start typing"), [Part::Word("start typing".into())]);
        // Written as Skaera binds keys, every piece is a key.
        assert_eq!(
            parts("ctrl-shift-n"),
            [
                Part::Key("Ctrl".into()),
                Part::Key("Shift".into()),
                Part::Key("N".into())
            ]
        );
        assert_eq!(spoken("Ctrl+click"), "Ctrl+click");
    }

    #[test]
    fn caps_are_at_least_square() {
        // Each cap's text, room and edge, at least as wide as it's tall,
        // with a gap between.
        let each = |_: &str| 6.;
        assert_eq!(width("n", false, each), HEIGHT);
        assert_eq!(width("ctrl-n", true, each), 2. * COMPACT_HEIGHT + GAP);
        let wide = |key: &str| key.len() as f32 * 7.;
        // Its text, its padding and its edge either side.
        assert_eq!(width("Delete", true, wide), 42. + 2. * (COMPACT_PADDING + EDGE));
    }
}
