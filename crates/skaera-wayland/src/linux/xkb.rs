//! The keyboard in pure Rust. Keymaps, keysyms, modifiers and compose
//! sequences come from kbvm, wrapped in the shape of the libxkbcommon calls
//! the platform code made, so the key handling around them is unchanged.

pub use kbvm::{Keysym, syms};
use kbvm::{
    GroupIndex, ModifierMask,
    lookup::LookupTable,
    xkb::{
        Context,
        compose::{ComposeTable, FeedResult},
        diagnostic::WriteToLog,
    },
};
use skaera_core::Later;

/// A key's code as XKB numbers it: the evdev code plus 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keycode(u32);

impl Keycode {
    /// The XKB code.
    pub fn raw(self) -> u32 {
        self.0
    }
}

impl From<u32> for Keycode {
    fn from(raw: u32) -> Self {
        Self(raw)
    }
}

/// A keymap from the compositor, with the modifiers and layout in effect.
pub struct State {
    /// None if it couldn't be compiled. Later, as that takes milliseconds an
    /// app's start would wait for, and no key is pressed that soon.
    table: Later<Option<LookupTable>>,
    mods: ModifierMask,
    group: u32,
    layouts: Vec<String>,
}

impl State {
    /// Compiles a keymap sent as XKB text (`wl_keyboard.keymap`), on a thread
    /// of its own. A trailing NUL, as Wayland sends, is ignored. The keys of
    /// one that can't be compiled give nothing.
    pub fn from_text(mut text: Vec<u8>) -> Self {
        if text.last() == Some(&0) {
            text.pop();
        }
        Self {
            mods: ModifierMask::default(),
            group: 0,
            layouts: layout_names(&text),
            table: Later::new("skaera keyboard", move || {
                Context::default()
                    .keymap_from_bytes(WriteToLog, None, &text)
                    .inspect_err(|error| log::error!("Couldn't compile the keymap: {error}"))
                    .ok()
                    .map(|keymap| keymap.to_builder().build_lookup_table())
            }),
        }
    }

    /// The modifiers and layout from `wl_keyboard.modifiers`.
    pub fn update_mask(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        self.mods = ModifierMask(depressed | latched | locked);
        self.group = group;
    }

    /// The layout in effect, by its index in the keymap.
    pub fn layout(&self) -> u32 {
        self.group
    }

    /// The layout's name, as the keymap gives it ("English (US)").
    pub fn layout_name(&self, layout: u32) -> &str {
        self.layouts
            .get(layout as usize)
            .map_or("", String::as_str)
    }

    fn first(&self, keycode: Keycode) -> Option<kbvm::lookup::KeysymProps> {
        self.table
            .get()
            .as_ref()?
            .lookup(
                GroupIndex(self.group),
                self.mods,
                kbvm::Keycode::from_x11(keycode.0),
            )
            .into_iter()
            .next()
    }

    /// The keysym the key gives with the modifiers in effect.
    pub fn key_get_one_sym(&self, keycode: Keycode) -> Keysym {
        self.first(keycode).map_or(Keysym(0), |p| p.keysym())
    }

    /// The text the key types with the modifiers in effect, Ctrl's control
    /// characters included; empty for none.
    pub fn key_get_utf8(&self, keycode: Keycode) -> String {
        self.first(keycode)
            .and_then(|p| p.char())
            .map(String::from)
            .unwrap_or_default()
    }

    /// The character the key types, as a number; 0 for none.
    pub fn key_get_utf32(&self, keycode: Keycode) -> u32 {
        self.first(keycode)
            .and_then(|p| p.char())
            .map_or(0, u32::from)
    }

    fn has(&self, mask: ModifierMask) -> bool {
        self.mods.0 & mask.0 != 0
    }
    /// Whether Shift is in effect.
    pub fn shift(&self) -> bool {
        self.has(ModifierMask::SHIFT)
    }
    /// Whether Alt is in effect.
    pub fn alt(&self) -> bool {
        self.has(ModifierMask::MOD1)
    }
    /// Whether Ctrl is in effect.
    pub fn control(&self) -> bool {
        self.has(ModifierMask::CONTROL)
    }
    /// Whether Super is in effect.
    pub fn logo(&self) -> bool {
        self.has(ModifierMask::MOD4)
    }
    /// Whether Caps Lock is on.
    pub fn caps_lock(&self) -> bool {
        self.has(ModifierMask::LOCK)
    }
}

/// The layouts' names in a keymap's text, by layout: its `name[GroupN]`
/// entries ("English (US)").
fn layout_names(text: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(text);
    let mut names: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line
            .strip_prefix("name[Group")
            .or_else(|| line.strip_prefix("name[group"))
        else {
            continue;
        };
        let Some((number, rest)) = rest.split_once(']') else {
            continue;
        };
        let Ok(number) = number.parse::<usize>() else {
            continue;
        };
        let Some(start) = rest.find('"') else {
            continue;
        };
        let Some(len) = rest[start + 1..].find('"') else {
            continue;
        };
        names.push((number, rest[start + 1..start + 1 + len].to_owned()));
    }
    names.sort_by_key(|(n, _)| *n);
    names.into_iter().map(|(_, name)| name).collect()
}

/// A keysym's name, as XKB writes it ("Return", "U20AC" for a character
/// without a name of its own).
pub fn keysym_get_name(keysym: Keysym) -> String {
    match keysym.name() {
        Some(name) => name.to_owned(),
        None => match keysym.char() {
            Some(c) => format!("U{:04X}", u32::from(c)),
            None => format!("0x{:08x}", keysym.0),
        },
    }
}

/// Where a compose sequence stands after the last keysym fed to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The keysym started or continued nothing.
    Nothing,
    /// A sequence is under way.
    Composing,
    /// A sequence finished, giving `utf8` and `keysym`.
    Composed,
    /// The keysym broke off a sequence.
    Cancelled,
}

/// The locale characters are in: the first of these that's set, as POSIX has
/// it. Most systems set `LANG` alone.
fn locale(set: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|name| set(name).filter(|locale| !locale.is_empty()))
}

/// Compose sequences (dead keys, the Compose key) for the locale.
pub struct Compose {
    /// None if there's none to read. Later, as the keymap's is.
    table: Later<Option<ComposeTable>>,
    /// None before a first key, and after [`Compose::reset`].
    state: Option<kbvm::xkb::compose::State>,
    status: Status,
    text: Option<String>,
    keysym: Option<Keysym>,
}

impl Compose {
    /// The compose table for the locale, or C's, read on a thread of its own.
    pub fn from_locale() -> Self {
        let locale = locale(|name| std::env::var(name).ok());
        let table = Later::new("skaera keyboard", move || {
            let context = Context::default();
            locale.into_iter().chain(["C".to_owned()]).find_map(|locale| {
                let mut builder = context.compose_table_builder();
                builder.locale(&locale);
                builder.build(WriteToLog)
            })
        });
        Self {
            table,
            state: None,
            status: Status::Nothing,
            text: None,
            keysym: None,
        }
    }

    /// Feeds the next keysym.
    pub fn feed(&mut self, keysym: Keysym) {
        self.text = None;
        self.keysym = None;
        self.status = Status::Nothing;
        let Some(table) = self.table.get().as_ref() else {
            return;
        };
        let state = self.state.get_or_insert_with(|| table.create_state());
        self.status = match table.feed(state, keysym) {
            None => Status::Nothing,
            Some(FeedResult::Pending) => Status::Composing,
            Some(FeedResult::Aborted) => Status::Cancelled,
            Some(FeedResult::Composed { string, keysym }) => {
                self.text = string.map(str::to_owned);
                self.keysym = keysym;
                Status::Composed
            }
        };
    }

    /// Where the sequence stands.
    pub fn status(&self) -> Status {
        self.status
    }

    /// The text a finished sequence gives.
    pub fn utf8(&self) -> Option<String> {
        self.text.clone()
    }

    /// The keysym a finished sequence gives.
    pub fn keysym(&self) -> Option<Keysym> {
        self.keysym
    }

    /// Starts over, forgetting any sequence under way.
    pub fn reset(&mut self) {
        self.state = None;
        self.status = Status::Nothing;
        self.text = None;
        self.keysym = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Compose, Keycode, State, Status, keysym_get_name, locale, syms};

    /// A US and German keymap, as a compositor would send it; None where
    /// the system has no XKB data.
    fn keymap() -> Option<State> {
        if !std::path::Path::new("/usr/share/X11/xkb/symbols/us").exists() {
            return None;
        }
        let groups = [
            kbvm::xkb::rmlvo::Group { layout: "us", variant: "" },
            kbvm::xkb::rmlvo::Group { layout: "de", variant: "" },
        ];
        let keymap = kbvm::xkb::Context::default().keymap_from_names(
            kbvm::xkb::diagnostic::WriteToLog,
            None,
            None,
            Some(&groups),
            None,
        );
        let text = format!("{}\0", keymap.format());
        Some(State::from_text(text.into_bytes()))
    }

    // XKB codes: evdev's plus 8.
    const A: Keycode = Keycode(30 + 8);
    const Y: Keycode = Keycode(21 + 8);
    const ESCAPE: Keycode = Keycode(1 + 8);
    // Wayland's modifier bits in a standard keymap.
    const SHIFT: u32 = 1;
    const CAPS: u32 = 2;
    const CTRL: u32 = 4;

    #[test]
    fn keys_type_their_characters_with_the_modifiers_in_effect() {
        let Some(mut state) = keymap() else { return };
        assert_eq!(state.key_get_one_sym(A), syms::a);
        assert_eq!(state.key_get_utf8(A), "a");
        state.update_mask(SHIFT, 0, 0, 0);
        assert!(state.shift());
        assert_eq!(state.key_get_utf8(A), "A");
        // Caps Lock, locked, is reported and capitalises.
        state.update_mask(0, 0, CAPS, 0);
        assert!(state.caps_lock() && !state.shift());
        assert_eq!(state.key_get_utf8(A), "A");
        // Ctrl gives the control character, as libxkbcommon did.
        state.update_mask(CTRL, 0, 0, 0);
        assert!(state.control());
        assert_eq!(state.key_get_utf32(A), 1);
        state.update_mask(0, 0, 0, 0);
        assert_eq!(state.key_get_one_sym(ESCAPE), syms::Escape);
        assert_eq!(keysym_get_name(syms::Escape), "Escape");
    }

    #[test]
    fn the_second_layout_is_named_and_used() {
        let Some(mut state) = keymap() else { return };
        assert_eq!(state.layout_name(0), "English (US)");
        assert_eq!(state.layout_name(1), "German");
        assert_eq!(state.key_get_utf8(Y), "y");
        // German swaps Y and Z.
        state.update_mask(0, 0, 0, 1);
        assert_eq!(state.layout(), 1);
        assert_eq!(state.key_get_utf8(Y), "z");
    }

    #[test]
    fn a_keymap_that_cannot_be_compiled_types_nothing() {
        let mut state = State::from_text(b"xkb_keymap { nonsense".to_vec());
        state.update_mask(SHIFT, 0, 0, 0);
        assert!(state.shift());
        assert_eq!(state.key_get_one_sym(A).0, 0);
        assert_eq!(state.key_get_utf8(A), "");
    }

    #[test]
    fn the_locale_is_the_first_that_is_set() {
        let with = |set: &'static [(&str, &str)]| {
            locale(|name| Some(set.iter().find(|(key, _)| *key == name)?.1.to_owned()))
        };
        assert_eq!(with(&[("LANG", "fr_CA.UTF-8")]).as_deref(), Some("fr_CA.UTF-8"));
        let both = with(&[("LANG", "fr_CA.UTF-8"), ("LC_CTYPE", "el_GR.UTF-8")]);
        assert_eq!(both.as_deref(), Some("el_GR.UTF-8"));
        let all = with(&[("LANG", "en_CA.UTF-8"), ("LC_CTYPE", ""), ("LC_ALL", "C")]);
        assert_eq!(all.as_deref(), Some("C"));
        assert_eq!(with(&[]), None);
    }

    #[test]
    fn dead_keys_compose() {
        let mut compose = Compose::from_locale();
        if compose.table.get().is_none() {
            // The system has no compose data.
            return;
        }
        compose.feed(syms::dead_acute);
        assert_eq!(compose.status(), Status::Composing);
        compose.feed(syms::e);
        assert_eq!(compose.status(), Status::Composed);
        assert_eq!(compose.utf8().as_deref(), Some("é"));
        // A key outside any sequence does nothing.
        compose.feed(syms::Escape);
        assert_eq!(compose.status(), Status::Nothing);
    }

    #[test]
    fn layout_names_come_from_the_keymap() {
        let text = b"xkb_symbols \"pc+us+de:2\" {\n  name[Group1]=\"English (US)\";\n  name[Group2]=\"German\";\n};\0";
        assert_eq!(super::layout_names(text), ["English (US)", "German"]);
    }
}
