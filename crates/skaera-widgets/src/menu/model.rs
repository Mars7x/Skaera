//! What a menu holds: items, sections (drawn between separators, under an
//! optional heading) and submenus.

use skaera::{App, ImageSource, SharedString, Window};
use std::rc::Rc;

/// What choosing an item does. Called after the menu has closed, in the
/// window the menu was opened from.
pub type Activate = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether an item is a plain action, or a choice with a state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemKind {
    /// Does something.
    #[default]
    Plain,
    /// Turns something on or off: a tick while it's on.
    Check(bool),
    /// One of several, the one chosen with a dot.
    Radio(bool),
}

impl ItemKind {
    /// Whether it's a check or radio item that's on.
    pub fn is_on(self) -> bool {
        matches!(self, ItemKind::Check(true) | ItemKind::Radio(true))
    }
}

/// One item of a menu.
#[derive(Clone)]
pub struct MenuItem {
    pub(crate) id: SharedString,
    pub(crate) label: SharedString,
    pub(crate) icon: Option<SharedString>,
    pub(crate) picture: Option<ImageSource>,
    pub(crate) shortcut: Option<SharedString>,
    pub(crate) detail: Option<SharedString>,
    pub(crate) subtitle: Option<SharedString>,
    pub(crate) kind: ItemKind,
    pub(crate) disabled: bool,
    pub(crate) destructive: bool,
    pub(crate) default: bool,
    pub(crate) on_activate: Option<Activate>,
}

impl MenuItem {
    /// An item called `id` (unique in its menu: its element id and debug
    /// selector come from it), saying `label`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        MenuItem {
            id: id.into(),
            label: label.into(),
            icon: None,
            picture: None,
            shortcut: None,
            detail: None,
            subtitle: None,
            kind: ItemKind::Plain,
            disabled: false,
            destructive: false,
            default: false,
            on_activate: None,
        }
    }

    /// A check item, ticked while `on`.
    pub fn check(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Self {
        MenuItem::new(id, label).kind(ItemKind::Check(on))
    }

    /// A radio item, one of several, with the dot while `on`.
    pub fn radio(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Self {
        MenuItem::new(id, label).kind(ItemKind::Radio(on))
    }

    pub fn kind(mut self, kind: ItemKind) -> Self {
        self.kind = kind;
        self
    }

    /// The icon before its label.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A small square picture where its icon goes, its corners a little
    /// round: an account's face. As with an icon, the tick or dot of a choice
    /// that's on takes its place.
    pub fn picture(mut self, picture: impl Into<ImageSource>) -> Self {
        self.picture = Some(picture.into());
        self
    }

    /// The keyboard shortcut that does the same, shown as key caps at its
    /// end: `"ctrl-n"` or `"Ctrl+N"`. The menu doesn't bind it; the app's
    /// keys do.
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        let shortcut = shortcut.into();
        self.shortcut = (!shortcut.is_empty()).then_some(shortcut);
        self
    }

    /// A few words after its label, quieter: a branch's description, the
    /// room left on a drive.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A second, quieter line under its label, saying what it does
    /// ("Steam deletes its files"): the item grows to hold it. Unlike
    /// [`MenuItem::detail`], the few words beside a label, it's for an
    /// action whose result isn't plain from its name.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    /// Drawn faded, and can't be chosen.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// An irreversible action, in red.
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    /// What a double click or Enter on the thing the menu is for would do,
    /// in bold, as a context menu's Open.
    pub fn default(mut self, default: bool) -> Self {
        self.default = default;
        self
    }

    /// What choosing it does, once the menu has closed.
    pub fn on_activate(mut self, activate: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(activate));
        self
    }

    /// Its id.
    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// What it says.
    pub fn label(&self) -> &SharedString {
        &self.label
    }

    /// Its state, for a check or radio item.
    pub fn state(&self) -> ItemKind {
        self.kind
    }

    /// Whether it can be chosen.
    pub fn is_enabled(&self) -> bool {
        !self.disabled
    }

    /// Whether it's drawn red, an irreversible action.
    pub fn is_destructive(&self) -> bool {
        self.destructive
    }

    /// Its quieter words after its label.
    pub fn detail_text(&self) -> Option<&SharedString> {
        self.detail.as_ref()
    }

    /// Its line under its label.
    pub fn subtitle_text(&self) -> Option<&SharedString> {
        self.subtitle.as_ref()
    }
}

#[derive(Clone)]
pub(crate) enum Entry {
    Item(MenuItem),
    Section(Option<SharedString>, Menu),
    Submenu(MenuItem, Menu),
}

/// A menu: items, sections and submenus, in order.
///
/// ```ignore
/// Menu::new()
///     .item(MenuItem::new("new-window", "New window").shortcut("ctrl-n"))
///     .section(Some("Sort by"), Menu::new()
///         .item(MenuItem::radio("name", "Name", true))
///         .item(MenuItem::radio("size", "Size", false)))
///     .submenu(MenuItem::new("icon-size", "Icon size"), Menu::new()...)
/// ```
#[derive(Clone, Default)]
pub struct Menu {
    pub(crate) entries: Vec<Entry>,
}

impl Menu {
    pub fn new() -> Self {
        Menu::default()
    }

    /// Adds an item, after any earlier one.
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Adds items, after any earlier ones.
    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.entries.extend(items.into_iter().map(Entry::Item));
        self
    }

    /// Adds a section: `menu`'s items, set apart by separators, under
    /// `label` as a heading if it has one.
    pub fn section(mut self, label: Option<impl Into<SharedString>>, menu: Menu) -> Self {
        if !menu.is_empty() {
            self.entries
                .push(Entry::Section(label.map(Into::into), menu));
        }
        self
    }

    /// Adds a submenu: `item` opens `menu`, which slides in in its place
    /// with a Back row at its top. `item`'s own action isn't used.
    pub fn submenu(mut self, item: MenuItem, menu: Menu) -> Self {
        self.entries.push(Entry::Submenu(item, menu));
        self
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Its items as drawn at its top, sections' items included, submenus'
    /// openers too (not what's in them): for an app's tests.
    pub fn top_items(&self) -> Vec<&MenuItem> {
        self.rows()
            .into_iter()
            .filter_map(|row| match row {
                Row::Item(item, _) => Some(item),
                _ => None,
            })
            .collect()
    }

    /// The rows it's drawn as, top to bottom: its items, with separators
    /// between sections and the rest, and sections' headings.
    pub(crate) fn rows(&self) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        self.push_rows(&mut rows);
        // No separator at either end.
        while matches!(rows.last(), Some(Row::Separator)) {
            rows.pop();
        }
        rows
    }

    fn push_rows<'a>(&'a self, rows: &mut Vec<Row<'a>>) {
        let mut after_section = false;
        for entry in &self.entries {
            match entry {
                Entry::Item(item) => {
                    if after_section {
                        separate(rows);
                    }
                    after_section = false;
                    rows.push(Row::Item(item, None));
                }
                Entry::Submenu(item, menu) => {
                    if after_section {
                        separate(rows);
                    }
                    after_section = false;
                    rows.push(Row::Item(item, Some(menu)));
                }
                Entry::Section(label, menu) => {
                    separate(rows);
                    if let Some(label) = label {
                        rows.push(Row::Heading(label.clone()));
                    }
                    menu.push_rows(rows);
                    after_section = true;
                }
            }
        }
    }

    /// The menu `path` leads to, through the submenus at those rows in
    /// turn; with the item that opened it, for its Back row.
    pub(crate) fn level(&self, path: &[usize]) -> Option<(&Menu, Option<&MenuItem>)> {
        let mut menu = self;
        let mut opener = None;
        for &at in path {
            match menu.rows().get(at) {
                Some(Row::Item(item, Some(sub))) => {
                    opener = Some(*item);
                    menu = sub;
                }
                _ => return None,
            }
        }
        Some((menu, opener))
    }

    /// Every level of it, the menu first and then each submenu, deepest
    /// last, with its path.
    pub(crate) fn levels(&self) -> Vec<(Vec<usize>, &Menu)> {
        let mut levels = vec![(Vec::new(), self)];
        let mut at = 0;
        while at < levels.len() {
            let (path, menu) = levels[at].clone();
            for (index, row) in menu.rows().into_iter().enumerate() {
                if let Row::Item(_, Some(sub)) = row {
                    let mut deeper = path.clone();
                    deeper.push(index);
                    levels.push((deeper, sub));
                }
            }
            at += 1;
        }
        levels
    }
}

/// A separator, unless the rows are empty or already end with one.
fn separate(rows: &mut Vec<Row<'_>>) {
    if !rows.is_empty() && !matches!(rows.last(), Some(Row::Separator)) {
        rows.push(Row::Separator);
    }
}

/// One row of a menu as drawn.
#[derive(Clone)]
pub(crate) enum Row<'a> {
    /// A submenu's way back, saying the item that opened it.
    Back(&'a MenuItem),
    Separator,
    Heading(SharedString),
    /// An item, with the submenu it opens.
    Item(&'a MenuItem, Option<&'a Menu>),
}

impl Row<'_> {
    /// Whether the keyboard and pointer can land on it.
    pub(crate) fn is_active(&self) -> bool {
        match self {
            Row::Back(_) => true,
            Row::Item(item, _) => !item.disabled,
            _ => false,
        }
    }
}

/// The rows of a level as drawn: a Back row and a separator above a
/// submenu's own rows.
pub(crate) fn level_rows<'a>(menu: &'a Menu, opener: Option<&'a MenuItem>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    if let Some(opener) = opener {
        rows.push(Row::Back(opener));
        rows.push(Row::Separator);
    }
    rows.extend(menu.rows());
    rows
}

/// Where the keyboard goes from row `from` (or nowhere yet) among `rows`:
/// the next or previous row it can land on (`step` of 1 or -1), going
/// round, or the first or last (`step` of 0, `last`).
pub(crate) fn step(rows: &[Row<'_>], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = rows.len();
    if count == 0 {
        return None;
    }
    let start = match (from, forward) {
        (Some(at), true) => at + 1,
        (Some(at), false) => at + count - 1,
        (None, true) => 0,
        (None, false) => count - 1,
    };
    (0..count)
        .map(|k| {
            if forward {
                (start + k) % count
            } else {
                (start + count - k) % count
            }
        })
        .find(|&at| rows[at].is_active())
}

/// The first or last row the keyboard can land on.
pub(crate) fn end(rows: &[Row<'_>], last: bool) -> Option<usize> {
    step(rows, None, !last)
}

/// Where typing `typed` goes: the next item after `from` whose label starts
/// with it, ignoring case, going round. Typing one letter again steps on to
/// the next item it starts.
pub(crate) fn type_ahead(rows: &[Row<'_>], from: Option<usize>, typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    if typed.is_empty() {
        return None;
    }
    let count = rows.len();
    // A menu rebuilt with fewer rows while open may have been lit past its end.
    let from = from.filter(|&at| at < count);
    let matches = |at: usize| match &rows[at] {
        Row::Item(item, _) if !item.disabled => item.label.to_lowercase().starts_with(&typed),
        _ => false,
    };
    // The item already on still matches a longer prefix: stay.
    let repeat = typed.chars().count() == 1;
    if let Some(at) = from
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

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Menu {
        Menu::new()
            .item(MenuItem::new("new", "New Window"))
            .item(MenuItem::new("tab", "New Tab"))
            .section(
                None::<SharedString>,
                Menu::new()
                    .item(MenuItem::check("hidden", "Show Hidden Files", true))
                    .item(MenuItem::check("folders", "Sort Folders First", false)),
            )
            .section(
                Some("Sort by"),
                Menu::new()
                    .item(MenuItem::radio("name", "Name", true))
                    .item(MenuItem::radio("modified", "Modified", false)),
            )
            .submenu(
                MenuItem::new("size", "Icon Size"),
                Menu::new()
                    .item(MenuItem::radio("small", "Small", false))
                    .item(MenuItem::radio("medium", "Medium", true)),
            )
            .item(MenuItem::new("undo", "Undo Move").disabled(true))
    }

    fn shape(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Back(item) => format!("< {}", item.label),
                Row::Separator => "--".into(),
                Row::Heading(label) => format!("# {label}"),
                Row::Item(item, Some(_)) => format!("{} >", item.label),
                Row::Item(item, None) => item.label.to_string(),
            })
            .collect()
    }

    #[test]
    fn sections_are_set_apart_by_separators_under_their_headings() {
        let menu = menu();
        assert_eq!(
            shape(&menu.rows()),
            [
                "New Window",
                "New Tab",
                "--",
                "Show Hidden Files",
                "Sort Folders First",
                "--",
                "# Sort by",
                "Name",
                "Modified",
                "--",
                "Icon Size >",
                "Undo Move",
            ]
        );
        // A menu that's all one section has no separator at its ends.
        let one = Menu::new().section(
            Some("Install to"),
            Menu::new().item(MenuItem::new("a", "A")),
        );
        assert_eq!(shape(&one.rows()), ["# Install to", "A"]);
    }

    #[test]
    fn a_submenu_has_a_back_row_above_its_items() {
        let menu = menu();
        let (sub, opener) = menu.level(&[10]).expect("the submenu");
        assert_eq!(
            shape(&level_rows(sub, opener)),
            ["< Icon Size", "--", "Small", "Medium"]
        );
        assert!(menu.level(&[0]).is_none(), "an item isn't a submenu");
        assert_eq!(menu.levels().len(), 2);
    }

    #[test]
    fn arrows_skip_separators_headings_and_disabled_items_and_go_round() {
        let menu = menu();
        let rows = menu.rows();
        assert_eq!(end(&rows, false), Some(0));
        assert_eq!(end(&rows, true), Some(10), "Undo Move is disabled");
        assert_eq!(step(&rows, Some(1), true), Some(3));
        assert_eq!(step(&rows, Some(4), true), Some(7));
        assert_eq!(step(&rows, Some(10), true), Some(0));
        assert_eq!(step(&rows, Some(0), false), Some(10));
        assert_eq!(step(&rows, None, true), Some(0));
    }

    #[test]
    fn typing_goes_to_the_item_it_starts() {
        let menu = menu();
        let rows = menu.rows();
        assert_eq!(type_ahead(&rows, None, "s"), Some(3));
        // The same letter again, the next.
        assert_eq!(type_ahead(&rows, Some(3), "s"), Some(4));
        assert_eq!(type_ahead(&rows, Some(4), "s"), Some(3));
        // More letters keep to the one that still matches.
        assert_eq!(type_ahead(&rows, Some(3), "sh"), Some(3));
        assert_eq!(type_ahead(&rows, Some(0), "ICON"), Some(10));
        assert_eq!(type_ahead(&rows, None, "undo"), None, "disabled");
        assert_eq!(type_ahead(&rows, None, "x"), None);
        // Lit past the end of a menu that shrank: it starts from the top.
        assert_eq!(type_ahead(&rows, Some(rows.len() + 3), "sh"), Some(3));
    }
}
