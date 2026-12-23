//! How lists and grids are chosen in: [`SelectionMode`] (none, single, or
//! multiple), the change a press, a key or a rubber band asks for
//! ([`SelectionChange`]), and [`Selection`], a ready-made set for an app that
//! keeps its own keys.
//!
//! A [`crate::ListView`] or [`crate::GridView`] turns presses and keys into
//! a [`SelectionChange`] and hands it to the app, which applies it to
//! whatever it keeps (a [`Selection`], or its own set, as Jellyfiche keeps file
//! names with their inodes). The widgets keep no selection of their own.
//!
//! A plain press selects only the item; Ctrl+press adds or takes away one;
//! Shift+press selects from the anchor (the last item pressed alone) to it,
//! and Ctrl+Shift adds that range. The arrows, Home, End, Page Up and Page
//! Down move the keyboard's place (the cursor) and select it; with Shift they
//! extend from the anchor; with Ctrl they move the cursor alone, and
//! Ctrl+Space toggles the item there. Ctrl+A selects everything, Escape
//! nothing. Typing an item's first letters goes to it ([`TypeAhead`]).

use skaera::{Keystroke, Modifiers};
use std::collections::HashSet;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// How many items can be selected at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionMode {
    /// None: items are only activated (Skiff's library, where a cover
    /// opens its game). The keyboard still moves through them.
    None,
    /// One at a time.
    #[default]
    Single,
    /// Several, with Ctrl and Shift, and a rubber band.
    Multiple,
}

/// What a press, a key or a rubber band asks of the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionChange {
    /// Only this item, and it becomes the anchor and the cursor.
    Only(usize),
    /// This item added or taken away, the rest kept; it becomes the anchor
    /// and the cursor.
    Toggle(usize),
    /// From the anchor to this item, which becomes the cursor: in place of
    /// what was selected, or added to it (`add`).
    Range { to: usize, add: bool },
    /// The cursor moved here alone: nothing selected changes.
    Cursor(usize),
    /// Everything.
    All,
    /// Nothing.
    Clear,
    /// What a rubber band covers: in place of what was selected when it
    /// began, or added to that (`add`). `first` on the first of a band's
    /// changes, as it's pressed (over nothing yet: a click on empty space
    /// selects nothing, or with Ctrl or Shift keeps what's there). Escape
    /// lets go of a band as one over nothing, added to what was there.
    Band {
        items: Vec<usize>,
        add: bool,
        first: bool,
    },
}

impl SelectionChange {
    /// What a press on item `index` with `modifiers` asks for, in `mode`;
    /// `None` in [`SelectionMode::None`].
    pub fn press(index: usize, modifiers: &Modifiers, mode: SelectionMode) -> Option<Self> {
        match mode {
            SelectionMode::None => None,
            SelectionMode::Single => Some(SelectionChange::Only(index)),
            SelectionMode::Multiple => Some(match (modifiers.control, modifiers.shift) {
                (false, false) => SelectionChange::Only(index),
                (true, false) => SelectionChange::Toggle(index),
                (add, true) => SelectionChange::Range { to: index, add },
            }),
        }
    }

    /// The item the cursor is on after the change, if it moves it.
    pub fn cursor(&self) -> Option<usize> {
        match self {
            SelectionChange::Only(at)
            | SelectionChange::Toggle(at)
            | SelectionChange::Cursor(at)
            | SelectionChange::Range { to: at, .. } => Some(*at),
            _ => None,
        }
    }
}

/// The shape a list or grid has, for moving through it by key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// How many items.
    pub count: usize,
    /// How many to a row: 1 for a list.
    pub columns: usize,
    /// How many rows a page (Page Up, Page Down) moves.
    pub page_rows: usize,
}

impl Shape {
    /// A list of `count` rows, `page_rows` to a page.
    pub fn list(count: usize, page_rows: usize) -> Shape {
        Shape {
            count,
            columns: 1,
            page_rows,
        }
    }

    /// Where `key` moves the cursor from `from` (`None` before the keyboard
    /// has been in it: the first item, or the last for End); `None` for a
    /// key that doesn't move it. Up and Down move a row (in a grid, onto
    /// the last item from a short last row's gap); Left and Right an item,
    /// only in a grid; nothing goes past either end.
    pub fn step(self, key: &str, from: Option<usize>) -> Option<usize> {
        let Shape {
            count,
            columns,
            page_rows,
        } = self;
        if count == 0 {
            return None;
        }
        let last = count - 1;
        let columns = columns.max(1);
        let page = columns * page_rows.max(1);
        let Some(at) = from.map(|at| at.min(last)) else {
            return match key {
                "end" => Some(last),
                "up" | "down" | "home" | "pageup" | "pagedown" => Some(0),
                "left" | "right" if columns > 1 => Some(0),
                _ => None,
            };
        };
        Some(match key {
            "up" => at.checked_sub(columns)?,
            "down" if at / columns < last / columns => (at + columns).min(last),
            "down" => return None,
            "left" if columns > 1 => at.checked_sub(1)?,
            "right" if columns > 1 && at < last => at + 1,
            "home" => 0,
            "end" => last,
            "pageup" => at.saturating_sub(page),
            "pagedown" => (at + page).min(last),
            _ => return None,
        })
    }
}

/// What a key does in a list or grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// A change to the selection (or the cursor alone).
    Select(SelectionChange),
    /// Enter on the item at the cursor, or Space where nothing is selected:
    /// open it.
    Activate(usize),
}

/// What `keystroke` does in a list or grid of `shape` in `mode`, the cursor
/// at `cursor`, with something selected or not (`has_selection`); `None`
/// for a key it leaves alone (typed letters go to [`TypeAhead`]). Escape
/// clears a selection, and with nothing selected goes on (back, closing a
/// dialog, emptying a search).
pub fn key_action(
    keystroke: &Keystroke,
    cursor: Option<usize>,
    shape: Shape,
    mode: SelectionMode,
    has_selection: bool,
) -> Option<KeyAction> {
    let modifiers = &keystroke.modifiers;
    if modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let key = keystroke.key.as_str();
    let multiple = mode == SelectionMode::Multiple;
    match key {
        "enter" if !modifiers.control && !modifiers.shift => {
            return cursor
                .filter(|at| *at < shape.count)
                .map(KeyAction::Activate);
        }
        "a" if modifiers.control && !modifiers.shift && multiple => {
            return Some(KeyAction::Select(SelectionChange::All));
        }
        "escape" if !modifiers.modified() && mode != SelectionMode::None && has_selection => {
            return Some(KeyAction::Select(SelectionChange::Clear));
        }
        "escape" => return None,
        "space" if modifiers.control && !modifiers.shift && multiple => {
            return cursor
                .filter(|at| *at < shape.count)
                .map(|at| KeyAction::Select(SelectionChange::Toggle(at)));
        }
        "space" if !modifiers.modified() && mode != SelectionMode::None => {
            return cursor
                .filter(|at| *at < shape.count)
                .map(|at| KeyAction::Select(SelectionChange::Only(at)));
        }
        // With nothing to select, it presses the item, as it does a button.
        "space" if !modifiers.modified() => {
            return cursor
                .filter(|at| *at < shape.count)
                .map(KeyAction::Activate);
        }
        _ => {}
    }
    let to = shape.step(key, cursor)?;
    Some(KeyAction::Select(match mode {
        SelectionMode::None => SelectionChange::Cursor(to),
        _ if modifiers.shift && multiple => SelectionChange::Range {
            to,
            add: modifiers.control,
        },
        _ if modifiers.control && multiple => SelectionChange::Cursor(to),
        _ => SelectionChange::Only(to),
    }))
}

/// How long typed letters are kept to go on with.
pub const TYPE_AHEAD_KEEP: Duration = Duration::from_millis(1000);

/// Going to an item by typing its first letters: letters typed within
/// [`TYPE_AHEAD_KEEP`] of each other go on with the word; one letter typed
/// again steps on to the next item it starts.
#[derive(Clone, Debug, Default)]
pub struct TypeAhead {
    typed: String,
    at: Option<Instant>,
}

impl TypeAhead {
    /// Takes `text` typed at `now`; what's been typed so far.
    pub fn push(&mut self, text: &str, now: Instant) -> &str {
        if self
            .at
            .is_none_or(|at| now.saturating_duration_since(at) > TYPE_AHEAD_KEEP)
        {
            self.typed.clear();
        }
        self.at = Some(now);
        self.typed.push_str(text);
        &self.typed
    }

    /// Forgets what's been typed.
    pub fn clear(&mut self) {
        self.typed.clear();
        self.at = None;
    }

    /// Whether letters typed at `now` go on from what's been typed.
    pub fn typing(&self, now: Instant) -> bool {
        self.at
            .is_some_and(|at| now.saturating_duration_since(at) <= TYPE_AHEAD_KEEP)
    }

    /// What's been typed so far.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Where what's been typed goes among `count` items named by `label`,
    /// the cursor at `from`: the item there while it still matches a
    /// longer word, else the next whose name starts with it (ignoring
    /// case), going round. A single letter, however often typed, steps on
    /// from the cursor.
    pub fn find<S: AsRef<str>>(
        &self,
        from: Option<usize>,
        count: usize,
        label: impl Fn(usize) -> S,
    ) -> Option<usize> {
        find_typed(&self.typed, from, count, label)
    }
}

/// [`TypeAhead::find`] for `typed`.
pub fn find_typed<S: AsRef<str>>(
    typed: &str,
    from: Option<usize>,
    count: usize,
    label: impl Fn(usize) -> S,
) -> Option<usize> {
    let typed = typed.to_lowercase();
    let mut letters = typed.chars();
    let first = letters.next()?;
    // "sss" steps on as "s" does.
    let repeat = letters.all(|letter| letter == first);
    let word = if repeat { first.to_string() } else { typed };
    let matches = |at: usize| label(at).as_ref().to_lowercase().starts_with(&word);
    if count == 0 {
        return None;
    }
    if let Some(at) = from.filter(|at| *at < count)
        && !repeat
        && matches(at)
    {
        return Some(at);
    }
    let start = from.map_or(0, |at| at + 1);
    (0..count)
        .map(|k| (start + k) % count)
        .find(|&at| matches(at))
}

/// A selection an app keeps, by its items' keys (stable across sorting and
/// filtering), with the anchor ranges start from and the keyboard's place.
#[derive(Clone, Debug)]
pub struct Selection<K> {
    mode: SelectionMode,
    selected: HashSet<K>,
    anchor: Option<K>,
    cursor: Option<K>,
    /// What was selected when a rubber band began, which it adds to.
    band_base: Option<HashSet<K>>,
}

impl<K> Default for Selection<K> {
    fn default() -> Self {
        Selection {
            mode: SelectionMode::Single,
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            band_base: None,
        }
    }
}

impl<K: Clone + Eq + Hash> Selection<K> {
    /// An empty selection in `mode`.
    pub fn new(mode: SelectionMode) -> Self {
        Selection {
            mode,
            ..Selection::default()
        }
    }

    /// How many can be selected at once.
    pub fn mode(&self) -> SelectionMode {
        self.mode
    }

    /// Whether `key` is selected.
    pub fn is_selected(&self, key: &K) -> bool {
        self.selected.contains(key)
    }

    /// What's selected, in no order.
    pub fn selected(&self) -> impl Iterator<Item = &K> {
        self.selected.iter()
    }

    /// How many are selected.
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether nothing is.
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// The item the keyboard is on.
    pub fn cursor(&self) -> Option<&K> {
        self.cursor.as_ref()
    }

    /// The item ranges start from.
    pub fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }

    /// The cursor's place among `keys`, the items in order.
    pub fn cursor_index(&self, keys: &[K]) -> Option<usize> {
        let cursor = self.cursor.as_ref()?;
        keys.iter().position(|key| key == cursor)
    }

    /// Selects only `key` (or nothing), making it the anchor and cursor.
    pub fn select_only(&mut self, key: Option<K>) {
        self.selected.clear();
        self.selected.extend(key.clone());
        self.anchor = key.clone();
        self.cursor = key;
    }

    /// Keeps only what's still among `keys` (after the list changed).
    pub fn retain(&mut self, keys: &[K]) {
        let listed: HashSet<&K> = keys.iter().collect();
        self.selected.retain(|key| listed.contains(key));
        if self
            .anchor
            .as_ref()
            .is_some_and(|key| !listed.contains(key))
        {
            self.anchor = None;
        }
        if self
            .cursor
            .as_ref()
            .is_some_and(|key| !listed.contains(key))
        {
            self.cursor = None;
        }
    }

    /// Applies `change` to the items `keys`, in order. A change out of
    /// `keys`' range is ignored. In [`SelectionMode::None`] only the cursor
    /// moves; in [`SelectionMode::Single`] a range or band selects its end.
    pub fn apply(&mut self, change: &SelectionChange, keys: &[K]) {
        let key = |at: usize| keys.get(at).cloned();
        if self.mode == SelectionMode::None {
            if let Some(at) = change.cursor().and_then(key) {
                self.cursor = Some(at);
            }
            return;
        }
        let single = self.mode == SelectionMode::Single;
        match change {
            SelectionChange::Only(at) => {
                if let Some(at) = key(*at) {
                    self.select_only(Some(at));
                }
            }
            SelectionChange::Toggle(at) if single => {
                if let Some(at) = key(*at) {
                    self.select_only(Some(at));
                }
            }
            SelectionChange::Toggle(at) => {
                if let Some(at) = key(*at) {
                    if !self.selected.remove(&at) {
                        self.selected.insert(at.clone());
                    }
                    self.anchor = Some(at.clone());
                    self.cursor = Some(at);
                }
            }
            SelectionChange::Range { to, .. } if single => {
                if let Some(to) = key(*to) {
                    self.select_only(Some(to));
                }
            }
            SelectionChange::Range { to, add } => {
                let Some(target) = key(*to) else {
                    return;
                };
                let from = self
                    .anchor
                    .as_ref()
                    .and_then(|anchor| keys.iter().position(|key| key == anchor))
                    .unwrap_or(*to);
                let (low, high) = (from.min(*to), from.max(*to));
                if !add {
                    self.selected.clear();
                }
                self.selected.extend(keys[low..=high].iter().cloned());
                if self.anchor.is_none() {
                    self.anchor = Some(target.clone());
                }
                self.cursor = Some(target);
            }
            SelectionChange::Cursor(at) => {
                if let Some(at) = key(*at) {
                    self.cursor = Some(at);
                }
            }
            SelectionChange::All if single => {}
            SelectionChange::All => {
                self.selected = keys.iter().cloned().collect();
            }
            SelectionChange::Clear => {
                self.selected.clear();
                self.band_base = None;
            }
            SelectionChange::Band { items, .. } if single => {
                if let Some(last) = items.iter().max().and_then(|at| key(*at)) {
                    self.select_only(Some(last));
                }
            }
            SelectionChange::Band { items, add, first } => {
                if *first {
                    self.band_base = None;
                }
                let base = self
                    .band_base
                    .get_or_insert_with(|| self.selected.clone())
                    .clone();
                self.selected = if *add { base } else { HashSet::new() };
                self.selected
                    .extend(items.iter().filter_map(|at| keys.get(*at).cloned()));
            }
        }
        if !matches!(change, SelectionChange::Band { .. }) {
            self.band_base = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<&'static str> {
        vec!["a", "b", "c", "d", "e", "f", "g"]
    }

    fn chosen(selection: &Selection<&'static str>) -> Vec<&'static str> {
        let mut chosen: Vec<_> = selection.selected().copied().collect();
        chosen.sort();
        chosen
    }

    #[test]
    fn space_presses_an_item_where_nothing_is_selected() {
        let space = Keystroke::parse("space").unwrap();
        let does = |mode| key_action(&space, Some(1), Shape::list(3, 2), mode, false);
        assert_eq!(does(SelectionMode::None), Some(KeyAction::Activate(1)));
        let only = KeyAction::Select(SelectionChange::Only(1));
        assert_eq!(does(SelectionMode::Single), Some(only));
    }

    #[test]
    fn a_name_being_typed_is_let_go_of() {
        let (now, mut typed) = (Instant::now(), TypeAhead::default());
        assert!(!typed.typing(now));
        typed.push("dusk", now);
        assert!(typed.typing(now));
        assert!(!typed.typing(now + TYPE_AHEAD_KEEP * 2));
    }

    #[test]
    fn presses_select_toggle_and_extend_as_files_does() {
        let keys = keys();
        let mut s = Selection::new(SelectionMode::Multiple);
        let none = Modifiers::default();
        let ctrl = Modifiers::control();
        let shift = Modifiers::shift();
        let both = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        };
        let mode = SelectionMode::Multiple;
        let press = |s: &mut Selection<_>, at, m: &Modifiers| {
            s.apply(&SelectionChange::press(at, m, mode).unwrap(), &keys)
        };
        press(&mut s, 1, &none);
        assert_eq!(chosen(&s), ["b"]);
        press(&mut s, 3, &shift);
        assert_eq!(chosen(&s), ["b", "c", "d"]);
        // The anchor stays: Shift again from b.
        press(&mut s, 0, &shift);
        assert_eq!(chosen(&s), ["a", "b"]);
        press(&mut s, 5, &ctrl);
        assert_eq!(chosen(&s), ["a", "b", "f"]);
        // Ctrl+Shift adds the range from the new anchor (f).
        press(&mut s, 6, &both);
        assert_eq!(chosen(&s), ["a", "b", "f", "g"]);
        press(&mut s, 5, &ctrl);
        assert_eq!(chosen(&s), ["a", "b", "g"]);
        assert_eq!(s.cursor(), Some(&"f"));
        assert_eq!(SelectionChange::press(2, &ctrl, SelectionMode::None), None);
    }

    #[test]
    fn a_single_selection_never_holds_two() {
        let keys = keys();
        let mut s = Selection::new(SelectionMode::Single);
        s.apply(&SelectionChange::Only(2), &keys);
        s.apply(&SelectionChange::Toggle(4), &keys);
        s.apply(&SelectionChange::Range { to: 6, add: true }, &keys);
        s.apply(&SelectionChange::All, &keys);
        assert_eq!(chosen(&s), ["g"]);
    }

    #[test]
    fn a_rubber_band_replaces_or_adds_to_what_was_there() {
        let keys = keys();
        let mut s = Selection::new(SelectionMode::Multiple);
        s.apply(&SelectionChange::Only(0), &keys);
        // Growing, then shrinking: always over what was there at the start.
        let band = |items: Vec<usize>, add, first| SelectionChange::Band { items, add, first };
        s.apply(&band(vec![2, 3, 4], true, true), &keys);
        assert_eq!(chosen(&s), ["a", "c", "d", "e"]);
        s.apply(&band(vec![2], true, false), &keys);
        assert_eq!(chosen(&s), ["a", "c"]);
        // A second band adds to what the first left.
        s.apply(&band(vec![6], true, true), &keys);
        assert_eq!(chosen(&s), ["a", "c", "g"]);
        s.apply(&band(vec![5], false, true), &keys);
        assert_eq!(chosen(&s), ["f"]);
    }

    #[test]
    fn the_arrows_move_by_item_row_and_page_never_past_the_ends() {
        let grid = Shape {
            count: 10,
            columns: 4,
            page_rows: 2,
        };
        assert_eq!(grid.step("right", Some(3)), Some(4));
        assert_eq!(grid.step("left", Some(0)), None);
        assert_eq!(grid.step("down", Some(1)), Some(5));
        // From the second row onto the short last row's gap: its last item.
        assert_eq!(grid.step("down", Some(7)), Some(9));
        assert_eq!(grid.step("down", Some(9)), None);
        assert_eq!(grid.step("up", Some(2)), None);
        assert_eq!(grid.step("up", Some(9)), Some(5));
        assert_eq!(grid.step("pagedown", Some(0)), Some(8));
        assert_eq!(grid.step("pageup", Some(9)), Some(1));
        assert_eq!(grid.step("end", Some(0)), Some(9));
        assert_eq!(grid.step("home", Some(7)), Some(0));
        assert_eq!(grid.step("down", None), Some(0));
        assert_eq!(grid.step("end", None), Some(9));
        let list = Shape::list(3, 10);
        assert_eq!(list.step("right", Some(0)), None);
        assert_eq!(list.step("down", Some(2)), None);
        assert_eq!(list.step("pagedown", Some(0)), Some(2));
    }

    #[test]
    fn keys_select_extend_and_move_the_cursor_alone() {
        let shape = Shape::list(5, 2);
        let key = |text: &str| Keystroke::parse(text).unwrap();
        let multiple = SelectionMode::Multiple;
        assert_eq!(
            key_action(&key("down"), Some(1), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::Only(2)))
        );
        assert_eq!(
            key_action(&key("shift-down"), Some(1), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::Range {
                to: 2,
                add: false
            }))
        );
        assert_eq!(
            key_action(&key("ctrl-down"), Some(1), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::Cursor(2)))
        );
        assert_eq!(
            key_action(&key("ctrl-space"), Some(1), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::Toggle(1)))
        );
        assert_eq!(
            key_action(&key("ctrl-a"), Some(1), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::All))
        );
        assert_eq!(
            key_action(&key("enter"), Some(3), shape, multiple, true),
            Some(KeyAction::Activate(3))
        );
        assert_eq!(
            key_action(&key("escape"), Some(3), shape, multiple, true),
            Some(KeyAction::Select(SelectionChange::Clear))
        );
        // With nothing selected, Escape goes on.
        assert_eq!(key_action(&key("escape"), Some(3), shape, multiple, false), None);
        // Without a selection the keyboard only moves.
        assert_eq!(
            key_action(&key("shift-down"), Some(1), shape, SelectionMode::None, true),
            Some(KeyAction::Select(SelectionChange::Cursor(2)))
        );
        assert_eq!(key_action(&key("x"), Some(1), shape, multiple, true), None);
    }

    #[test]
    fn typing_goes_to_an_item_and_a_letter_again_steps_on() {
        let names = ["Apple", "banana", "Blueberry", "cherry", "Bramble"];
        let label = |at: usize| names[at];
        let start = Instant::now();
        let mut typing = TypeAhead::default();
        typing.push("b", start);
        assert_eq!(typing.find(None, 5, label), Some(1));
        assert_eq!(typing.find(Some(1), 5, label), Some(2));
        // Twice: still a single letter, stepping on (and round).
        typing.push("b", start);
        assert_eq!(typing.find(Some(4), 5, label), Some(1));
        // A word stays on the item that still matches.
        let mut word = TypeAhead::default();
        word.push("b", start);
        word.push("l", start);
        assert_eq!(word.find(Some(2), 5, label), Some(2));
        assert_eq!(word.find(Some(0), 5, label), Some(2));
        // After a pause it starts again.
        word.push("c", start + Duration::from_secs(2));
        assert_eq!(word.typed(), "c");
        assert_eq!(word.find(None, 5, label), Some(3));
        assert_eq!(find_typed("z", None, 5, label), None);
    }
}
