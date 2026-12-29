//! [`ShortcutsDialog`]: an app's keyboard shortcuts, in sections of rows, each
//! row what a shortcut does and its keys as caps ([`ShortcutLabel`]). A search
//! field over them filters every section at once.
//!
//! The app fills a model ([`ShortcutsSection`], [`ShortcutsItem`]) from its
//! own key bindings, and opens the dialog from its main menu and with Ctrl+?.

use super::{Dialog, PADDING, content_palette, is_sheet};
use crate::collections::{ScrollBar, ScrolledWindow};
use crate::feedback::StatusPage;
use crate::focus::Ring;
use crate::input::SearchEntry;
use crate::motion::Phase;
use crate::shortcut_label::{ShortcutLabel, spoken};
use crate::style::{Style, radius, size, space, text};
use crate::text_input::TextInput;
use skaera::prelude::*;
use skaera::{
    App, Context, Div, ElementId, Entity, Focusable, FontWeight, ScrollHandle, SharedString,
    Stateful, Window, div, px,
};
use std::rc::Rc;

/// How wide the dialog is where the window has room.
pub const WIDTH: f32 = 640.;
/// How tall it is at most where the window has room.
pub const HEIGHT: f32 = 600.;
/// Narrower than this, its sections are one column, not two.
pub const TWO_COLUMNS: f32 = 560.;
/// A row's height.
const ROW_HEIGHT: f32 = 36.;

/// One shortcut: what it does and its keys. Keys are written as
/// [`ShortcutLabel`] takes them (`"ctrl-shift-n"` or `"Ctrl+Shift+N"`); a word
/// in lower case among them ("Ctrl+click", "start typing") is something to do,
/// drawn as words.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutsItem {
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    /// Each a way to do it; drawn side by side with "or" between.
    pub accelerators: Vec<SharedString>,
}

impl ShortcutsItem {
    pub fn new(title: impl Into<SharedString>, accelerator: impl Into<SharedString>) -> Self {
        ShortcutsItem {
            title: title.into(),
            subtitle: None,
            accelerators: vec![accelerator.into()],
        }
    }

    /// Another way to do it.
    pub fn or(mut self, accelerator: impl Into<SharedString>) -> Self {
        self.accelerators.push(accelerator.into());
        self
    }

    /// More on what it does, under its title.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Its keys as screen readers read them: "Ctrl+Plus or Ctrl+=".
    pub fn spoken_keys(&self) -> SharedString {
        self.accelerators
            .iter()
            .map(|keys| spoken(keys).to_string())
            .collect::<Vec<_>>()
            .join(" or ")
            .into()
    }

    /// Whether it's found by `query` (lower case): in its title, subtitle
    /// or keys.
    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
            || self
                .subtitle
                .as_ref()
                .is_some_and(|subtitle| subtitle.to_lowercase().contains(query))
            || self.spoken_keys().to_lowercase().contains(query)
    }
}

/// A section of shortcuts under a heading: grouped as the app's menus are
/// ("Files", "View").
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutsSection {
    pub title: SharedString,
    pub items: Vec<ShortcutsItem>,
}

impl ShortcutsSection {
    pub fn new(title: impl Into<SharedString>) -> Self {
        ShortcutsSection {
            title: title.into(),
            items: Vec::new(),
        }
    }

    /// Adds a shortcut, after any earlier one.
    pub fn item(mut self, item: ShortcutsItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = ShortcutsItem>) -> Self {
        self.items.extend(items);
        self
    }

    /// What's left of it for `query` (lower case): every item when its
    /// heading matches, otherwise those that do; `None` when none do.
    pub fn filtered(&self, query: &str) -> Option<ShortcutsSection> {
        if query.is_empty() || self.title.to_lowercase().contains(query) {
            return Some(self.clone());
        }
        let items: Vec<_> = self
            .items
            .iter()
            .filter(|item| item.matches(query))
            .cloned()
            .collect();
        (!items.is_empty()).then(|| ShortcutsSection {
            title: self.title.clone(),
            items,
        })
    }
}

/// What the dialog keeps while it's open: its search field and its
/// scroll.
struct Kept {
    search: Entity<TextInput>,
    scroll: ScrollHandle,
    bar: ScrollBar,
}

/// The keyboard shortcuts dialog: a header with its title and Close, a
/// search field, and the sections in two columns (one at a phone's width
/// or in a narrow window). Typing filters them at once; "No results found"
/// when nothing matches.
///
/// It opens with the keyboard in the search field, unless that's one on the screen, which
/// would cover half the list. Escape empties the
/// field, then closes the dialog; Tab goes between the field and Close.
///
/// Screen readers hear a modal dialog called by its title; each section a
/// list called by its heading (a level 2 heading too), each row a list item
/// called by what it does, its keys ("Ctrl+F") as its description.
///
/// It keeps its search and scroll under its id while it's drawn, so they're
/// fresh each time it opens. The search field is `{id}-search`, each row
/// `{id}-{section}-{item}` by their places.
#[derive(IntoElement)]
pub struct ShortcutsDialog {
    id: SharedString,
    title: SharedString,
    sections: Vec<ShortcutsSection>,
    phase: Phase,
    sheet: Option<bool>,
    touch: bool,
    palette: Option<Style>,
    ring: Option<Ring>,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl ShortcutsDialog {
    /// The dialog called `id`, titled "Keyboard shortcuts".
    pub fn new(id: impl Into<SharedString>) -> Self {
        ShortcutsDialog {
            id: id.into(),
            title: "Keyboard shortcuts".into(),
            sections: Vec::new(),
            phase: Phase::SHOWN,
            sheet: None,
            touch: false,
            palette: None,
            ring: None,
            on_close: None,
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// Adds a section, after any earlier one.
    pub fn section(mut self, section: ShortcutsSection) -> Self {
        self.sections.push(section);
        self
    }

    pub fn sections(mut self, sections: impl IntoIterator<Item = ShortcutsSection>) -> Self {
        self.sections.extend(sections);
        self
    }

    /// See [`Dialog::phase`].
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// See [`Dialog::sheet`]: a bottom sheet at a phone's width without.
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = Some(sheet);
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The window's focus ring, round the search field and Close.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What Escape (with the search empty), Close and a press on the scrim
    /// do: the app closes it.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

/// A section: its heading, and its rows in a list.
fn section(
    id: &str,
    index: usize,
    section: &ShortcutsSection,
    original: &[ShortcutsSection],
    style: &Style,
) -> Stateful<Div> {
    let list_id = SharedString::from(format!("{id}-section-{index}"));
    let rows = section.items.iter().map(|item| {
        // Ids by the item's place in the whole model, so a row keeps its id as
        // the search narrows what's shown.
        let place = original
            .iter()
            .find(|s| s.title == section.title)
            .and_then(|s| s.items.iter().position(|i| i == item))
            .unwrap_or(0);
        let row_id = SharedString::from(format!("{id}-{index}-{place}"));
        let selector = row_id.clone();
        let mut keys = div().flex_none().flex().items_center().gap(px(space::XS));
        for (n, accelerator) in item.accelerators.iter().enumerate() {
            if n > 0 {
                keys = keys.child(
                    div()
                        .text_size(text::CAPTION.px())
                        .text_color(style.muted)
                        .child("or"),
                );
            }
            keys = keys.child(ShortcutLabel::new(accelerator.clone()).build(style));
        }
        div()
            .id(ElementId::Name(row_id))
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::ListItem)
            .aria_label(item.title.clone())
            .aria_description(item.spoken_keys())
            .min_h(px(ROW_HEIGHT))
            .pl(px(space::M))
            .pr(px(6.))
            .py(px(space::XS))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::M))
            .text_size(text::BODY.px())
            .line_height(text::BODY.line_px())
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(item.title.clone())
                    .children(item.subtitle.clone().map(|subtitle| {
                        div()
                            .text_size(text::CAPTION.px())
                            .line_height(text::CAPTION.line_px())
                            .text_color(style.muted)
                            .child(subtitle)
                    })),
            )
            .child(keys)
    });
    let heading_id = SharedString::from(format!("{id}-heading-{index}"));
    div()
        .id(ElementId::Name(list_id))
        .role(skaera::Role::List)
        .aria_label(section.title.clone())
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .id(ElementId::Name(heading_id))
                .role(skaera::Role::Heading)
                .aria_level(2)
                .aria_label(section.title.clone())
                .px(px(space::M))
                .pb(px(6.))
                .text_size(text::CAPTION.px())
                .line_height(text::CAPTION.line_px())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(style.muted)
                .child(section.title.clone()),
        )
        .children(rows)
}

impl RenderOnce for ShortcutsDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = match self.palette.clone() {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        let style = content_palette(&palette);
        let id = self.id.clone();
        let kept = window.use_keyed_state(
            SharedString::from(format!("{id}-shortcuts")),
            cx,
            |_, cx: &mut Context<Kept>| {
                // Escape goes on past the field to the dialog, which closes.
                let search =
                    cx.new(|cx| TextInput::new("", "Search shortcuts", cx).pass_enter_and_escape());
                // Each change to what's typed filters the rows: the state
                // tells the view it's drawn in.
                cx.observe(&search, |_, _, cx| cx.notify()).detach();
                Kept {
                    search,
                    scroll: ScrollHandle::new(),
                    bar: ScrollBar::default(),
                }
            },
        );
        let (search, scroll, bar) = {
            let kept = kept.read(cx);
            (kept.search.clone(), kept.scroll.clone(), kept.bar.clone())
        };
        let query = search.read(cx).text().trim().to_lowercase();
        let search_focus = search.read(cx).focus_handle(cx);

        let sheet = self.sheet.unwrap_or_else(|| is_sheet(window));
        let viewport = window.viewport_size();
        let across = f32::from(viewport.width) - 2. * super::MARGIN;
        let tall = f32::from(viewport.height) - 2. * super::MARGIN;
        let width = WIDTH.min(across);
        let two_columns = !sheet && width >= TWO_COLUMNS;

        let shown: Vec<(usize, ShortcutsSection)> = self
            .sections
            .iter()
            .enumerate()
            .filter_map(|(index, s)| s.filtered(&query).map(|s| (index, s)))
            .collect();
        let sections: Vec<_> = shown
            .iter()
            .map(|(index, s)| section(&id, *index, s, &self.sections, &style))
            .collect();
        let content = if sections.is_empty() {
            div().pt(px(space::XL)).child(
                StatusPage::new(format!("{id}-empty"), "No results found")
                    .icon("system-search")
                    .description("Try a different search")
                    .compact(true),
            )
        } else if two_columns {
            // Sections in reading order across, then down: the first in
            // the left column, the second in the right, and so on.
            let (mut left, mut right) = (Vec::new(), Vec::new());
            for (n, section) in sections.into_iter().enumerate() {
                if n % 2 == 0 {
                    left.push(section);
                } else {
                    right.push(section);
                }
            }
            let column = |sections: Vec<Stateful<Div>>| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .children(sections)
            };
            div()
                .flex()
                .items_start()
                .gap(px(space::XL))
                .child(column(left))
                .child(column(right))
        } else {
            div().flex().flex_col().gap(px(space::L)).children(sections)
        };

        let field = search.clone();
        let entry =
            SearchEntry::new(SharedString::from(format!("{id}-search")), search).touch(self.touch);
        let entry = div()
            .flex_none()
            .px(px(PADDING))
            .pb(px(space::S))
            // Escape empties the search first; empty, it goes on to close
            // the dialog.
            .capture_action(move |_: &crate::text_input::Cancel, _, cx| {
                if !field.read(cx).text().is_empty() {
                    cx.stop_propagation();
                    field.update(cx, |field, cx| field.clear(cx));
                }
            })
            .child(entry.build(&style, cx));

        // The rows run to the card's edges, and so do the shadows over them.
        let foot = match sheet {
            true if crate::window::floating(window) => f32::from(size::WINDOW_RADIUS),
            true => 0.,
            false => radius::SURFACE,
        };
        let mut dialog = Dialog::new(id.clone())
            .title(self.title.clone())
            .close_button(true)
            .palette(&palette)
            .phase(self.phase)
            .sheet(sheet)
            .touch(self.touch)
            .content_width(WIDTH)
            .content_height(HEIGHT.min(tall))
            .flush(true)
            .child(entry)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded_b(px(foot))
                    .overflow_hidden()
                    .child(
                        ScrolledWindow::new(format!("{id}-scroll"), &scroll, &bar)
                            .child(
                                div()
                                    .px(px(PADDING))
                                    .pt(px(space::S))
                                    .pb(px(PADDING))
                                    .child(content),
                            )
                            .build(&style),
                    ),
            );
        if !window.types_on_screen() {
            dialog = dialog.initial_focus(&search_focus);
        }
        if let Some(ring) = &self.ring {
            dialog = dialog.focus_ring(ring);
        }
        if let Some(close) = self.on_close {
            dialog = dialog.on_close(move |window, cx| close(window, cx));
        }
        dialog
    }
}
