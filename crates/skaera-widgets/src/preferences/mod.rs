//! Preferences: headed groups of rows on rounded cards.
//!
//! - [`PreferencesGroup`]: a heading in small semibold muted type, then a
//!   card ([`Style::sidebar`], [`radius::SURFACE`] corners, 20 points of
//!   room at its sides) holding rows with a hairline ([`Style::rule`])
//!   between them.
//! - The rows, each at least 60 points tall: a title in medium weight over
//!   an optional muted subtitle, then what it holds at its end.
//!   [`ActionRow`] (a value, buttons, or the whole row to click),
//!   [`SwitchRow`] (the whole row toggles its switch), [`ComboRow`] (a
//!   chooser opening the app's menu), [`EntryRow`] (a text field across the
//!   row) and [`ButtonRow`] (one button).
//! - [`OrderedRows`]: rows a person drags into the order they want.
//! - [`Footnote`]: a line of muted small print, with a link after it.
//! - [`PreferencesPage`]: groups in a centred, scrolling column no wider
//!   than [`CONTENT_MAX`].
//! - [`PreferencesDialog`]: pages listed down a dialog's side (or as tabs
//!   along a sheet's foot, at phone width), the chosen one beside them.
//!
//! Rows keep no app state: they take plain data and callbacks. An app with
//! its own focus ring or key handling wraps what `build` returns.
//!
//! Screen readers hear a group as a list named by its heading (and the heading
//! as a heading, to jump between groups by), and each row by its title, with
//! its subtitle as its description. A row to click is a button; a
//! [`SwitchRow`] a switch saying whether it's on; a [`ComboRow`] a combo box
//! saying what's chosen and whether its menu is open; an [`EntryRow`] a group
//! round its field; any other row a list item, with its value. Each row that
//! does something is a Tab stop, and Enter and Space do it.

pub mod colour;
pub mod dialog;
mod order;
pub(crate) mod rows;

pub use colour::ColourRow;
pub use dialog::{PageTab, PreferencesDialog, compact, header_height, page_height, sheet_height};
pub use order::{OrderedRows, row_grip};
pub(crate) use rows::{LIT_RADIUS, lit_place, ring_fills};
pub use rows::{
    ActionRow, Anchor, ButtonRow, ComboRow, EntryRow, PasswordEntryRow, SwitchRow, row_fill, row_value,
};

use crate::motion;
use crate::navigation::floating;
use crate::style::{Style, radius, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, FontWeight, ScrollHandle, SharedString, Stateful, Window, div, px,
};

/// The widest a page's column gets: a wide (or ultrawide) window adds
/// margin, not stretched rows.
pub const CONTENT_MAX: f32 = 920.;
/// A page's side padding, and on a narrow page (under [`NARROW`] wide),
/// where every point counts.
pub const PAGE_PADDING: f32 = 32.;
pub const PAGE_PADDING_NARROW: f32 = 20.;
/// Below this width a page is narrow.
pub const NARROW: f32 = 560.;
/// A page's room above its first group and below its last.
pub const PAGE_TOP: f32 = 12.;
pub const PAGE_BOTTOM: f32 = 40.;
/// The space between a page's groups.
pub const GROUP_GAP: f32 = 32.;
/// The room at a group card's sides.
pub const CARD_PADDING: f32 = 20.;
/// An inset group's card ([`PreferencesGroup::inset`]): rounder, with a
/// little room round its rows, which light as rounded pills inside it.
pub const INSET_CARD_PADDING: f32 = 6.;
pub const INSET_CARD_RADIUS: f32 = crate::style::radius::SURFACE;
/// An inset row ([`ActionRow::inset`]): its own room, its height and the
/// corners its highlight takes.
pub const INSET_ROW_PADDING: f32 = 14.;
pub const INSET_ROW_HEIGHT: f32 = 44.;
pub const INSET_ROW_RADIUS: f32 = crate::style::radius::ROW;
/// A row's least height, the room above and below its text, and the space
/// between its parts.
pub const ROW_HEIGHT: f32 = 60.;
pub const ROW_PADDING: f32 = 10.;
pub const ROW_GAP: f32 = 16.;

/// A page's side padding for its `width`.
pub fn page_padding(width: f32) -> f32 {
    if width < NARROW {
        PAGE_PADDING_NARROW
    } else {
        PAGE_PADDING
    }
}

/// How wide a page's column is on a page `width` points wide: what it offers
/// less its padding, and no more than [`CONTENT_MAX`].
pub fn column_width(width: f32) -> f32 {
    (width - 2. * page_padding(width)).clamp(0., CONTENT_MAX)
}

/// Where the centred column starts on a page `width` points wide: a page's
/// title lines up with it.
pub fn column_inset(width: f32) -> f32 {
    (width - column_width(width)) / 2.
}

/// The column for a page's groups, `width` points wide (as [`column_width`]
/// gives it from the page's width), [`GROUP_GAP`] between them. Its width
/// is definite, so its rows lay out against it in every pass, and a row's
/// value cut short with an ellipsis is cut to the room the row has.
pub fn column(width: f32) -> Div {
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .gap(px(GROUP_GAP))
}

/// A row's `index`th place in a group: the row, with the hairline above it
/// that parts it from the one before. For a group whose rows come already
/// parted ([`PreferencesGroup::parted`]), such as a long list built a chunk
/// at a time.
pub fn parted(index: usize, row: impl IntoElement, style: &Style) -> AnyElement {
    div()
        .when(index > 0, |line| line.border_t_1().border_color(style.rule))
        .child(row)
        .into_any_element()
}

/// A group of rows: a heading (with a line of description and something at
/// its end, if given), then the rows on a card, a hairline between each.
///
/// Its card's debug selector is `group-{heading}`.
#[derive(IntoElement)]
pub struct PreferencesGroup {
    heading: Option<SharedString>,
    description: Option<SharedString>,
    suffix: Option<AnyElement>,
    rows: Vec<AnyElement>,
    parted: bool,
    inset: bool,
}

impl Default for PreferencesGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl PreferencesGroup {
    /// A group with no heading and no rows yet.
    pub fn new() -> Self {
        PreferencesGroup {
            heading: None,
            description: None,
            suffix: None,
            rows: Vec::new(),
            parted: false,
            inset: false,
        }
    }

    /// The heading over the card. A page that is one group needs none.
    pub fn heading(mut self, heading: impl Into<SharedString>) -> Self {
        self.heading = Some(heading.into());
        self
    }

    /// A line under the heading saying what the group is for.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Something at the heading's end: a small button, a count.
    pub fn header_suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }

    /// One more row.
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// More rows.
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows
            .extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// Rows already [`parted`], put on the card as they are.
    pub fn parted(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        self.rows.extend(children);
        self.parted = true;
        self
    }

    /// The curvier card for a short list of places to go, as About's: rounder,
    /// with no lines between its rows, which light as rounded pills inside it.
    /// Give it [`ActionRow::inset`] rows.
    pub fn inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }

    /// The group drawn in `style`.
    pub fn build(self, style: &Style) -> Div {
        let PreferencesGroup {
            heading,
            description,
            suffix,
            rows,
            parted: already,
            inset,
        } = self;
        let selector = heading.clone().unwrap_or_default();
        let heading_label = heading.clone();
        let rows: Vec<AnyElement> = if already || inset {
            rows
        } else {
            rows.into_iter()
                .enumerate()
                .map(|(index, row)| parted(index, row, style))
                .collect()
        };
        let head = (heading.is_some() || description.is_some() || suffix.is_some()).then(|| {
            div()
                .mx(px(4.))
                .flex()
                .items_center()
                .gap(px(ROW_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(heading.map(|heading| {
                            div()
                                .id(SharedString::from(format!("heading-{heading}")))
                                // A heading for screen readers too, to jump
                                // between the groups by.
                                .role(skaera::Role::Heading)
                                .aria_level(2)
                                .aria_label(heading.clone())
                                .text_size(text::SECONDARY.px())
                                .line_height(text::SECONDARY.line_px())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(style.muted)
                                .child(heading)
                        }))
                        .children(description.map(|description| {
                            caption(description, style.muted)
                        })),
                )
                .children(suffix)
        });
        let card = div()
            .debug_selector(move || format!("group-{selector}"))
            .map(|card| {
                if inset {
                    card.p(px(INSET_CARD_PADDING))
                        .rounded(px(INSET_CARD_RADIUS))
                } else {
                    card.px(px(CARD_PADDING)).rounded(px(radius::SURFACE))
                }
            })
            .overflow_hidden()
            .relative()
            .child(motion::turns::heading(div().absolute().inset_0().bg(style.sidebar)
                .rounded(px(if inset { INSET_CARD_RADIUS } else { radius::SURFACE }))))
            .flex()
            .flex_col()
            .children(rows.into_iter().map(motion::in_turn));
        // A list for screen readers, named by its heading; without one it
        // has no name to be told by, and its rows stand alone.
        let card = match heading_label {
            Some(heading) => card
                .id(SharedString::from(format!("group-{heading}")))
                .role(skaera::Role::List)
                .aria_label(heading),
            None => card.id("group"),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(head.map(motion::turns::heading))
            .child(card)
    }
}

impl RenderOnce for PreferencesGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// Small print ([`text::CAPTION`]) in `colour`.
pub(crate) fn caption(copy: impl Into<SharedString>, colour: skaera::Hsla) -> Div {
    div()
        .text_size(text::CAPTION.px())
        .line_height(text::CAPTION.line_px())
        .text_color(colour)
        .font_weight(FontWeight::NORMAL)
        .child(copy.into())
}

/// A line of muted small print: under a group, at a page's foot, or under
/// a title. It wraps; a link after it keeps its width.
#[derive(IntoElement)]
pub struct Footnote {
    text: SharedString,
    link: Option<Stateful<Div>>,
}

impl Footnote {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Footnote {
            text: text.into(),
            link: None,
        }
    }

    /// A link after the text: `link` says it and takes its clicks, and is
    /// drawn underlined.
    pub fn link(mut self, link: Stateful<Div>) -> Self {
        self.link = Some(link);
        self
    }

    /// The footnote drawn in `style`.
    pub fn build(self, style: &Style) -> Div {
        let text = caption(self.text, style.muted);
        match self.link {
            None => text,
            Some(link) => div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(text::CAPTION.px())
                .line_height(text::CAPTION.line_px())
                .text_color(style.muted)
                .child(text.flex_shrink().min_w_0())
                .child(link.flex_none().underline()),
        }
    }
}

impl RenderOnce for Footnote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// A page of groups: a column no wider than [`CONTENT_MAX`], centred in the
/// page, scrolling, with a [`Footnote`] at its foot if given.
///
/// It needs the page's `width`, for its column's definite width (see
/// [`column`]). Its element id and debug selector are `id`.
#[derive(IntoElement)]
pub struct PreferencesPage {
    id: SharedString,
    width: f32,
    children: Vec<Child>,
    footnote: Option<Footnote>,
    scroll: Option<ScrollHandle>,
}

/// What's in a page's column. A group is drawn with its page, in its page's
/// style: left to draw itself it took the app's, black on a dialog's grey.
enum Child {
    Group(PreferencesGroup),
    Other(AnyElement),
}

impl PreferencesPage {
    pub fn new(id: impl Into<SharedString>, width: f32) -> Self {
        PreferencesPage {
            id: id.into(),
            width,
            children: Vec::new(),
            footnote: None,
            scroll: None,
        }
    }

    /// One more group.
    pub fn group(mut self, group: PreferencesGroup) -> Self {
        self.children.push(Child::Group(group));
        self
    }

    /// Something else in the column: a status card, a grid.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(Child::Other(child.into_any_element()));
        self
    }

    /// The small print at the page's foot.
    pub fn footnote(mut self, footnote: Footnote) -> Self {
        self.footnote = Some(footnote);
        self
    }

    /// Scrolls with `handle`, for an app that keeps or sets where it's
    /// scrolled to.
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    /// The page drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let id = self.id.clone();
        let footnote = self
            .footnote
            .map(|footnote| motion::in_turn(div().px(px(4.)).child(footnote.build(style))));
        // As its tab brings it, they come one after another.
        let children = self.children.into_iter().map(|child| {
            match child {
                Child::Group(group) => motion::turns::group(group.build(style)),
                Child::Other(child) => motion::in_turn(floating::clear(child)),
            }
        });
        div()
            .id(self.id)
            .debug_selector(move || id.to_string())
            .size_full()
            .overflow_y_scroll()
            .when_some(self.scroll, |page, handle| page.track_scroll(&handle))
            .flex()
            .flex_col()
            .items_center()
            .child(
                column(column_width(self.width))
                    .pt(px(PAGE_TOP))
                    .pb(px(PAGE_BOTTOM))
                    .children(children)
                    .children(footnote),
            )
            .child(floating::FloatingRoom)
    }
}

impl RenderOnce for PreferencesPage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests;
