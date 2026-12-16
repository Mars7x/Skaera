//! A list, as GTK's `GtkListView`: rows of the app's, only those in view
//! built, chosen in by press, rubber band and keyboard.
//!
//! Each row is an [`Item`] the app draws: its content, its name for screen
//! readers, and whether it's selected (filled grey, in place: nothing
//! slides between rows), dimmed (cut) or a drop target (an accent ring and
//! tint). A row lights under the pointer. In a multiple selection, a drag
//! on empty space draws a rubber band. The keyboard moves with the arrows,
//! Home, End, Page Up and Page Down, Shift extending and Ctrl moving alone,
//! Ctrl+Space toggling, Ctrl+A choosing all, Escape none, Enter activating,
//! and typing a name's first letters going to it.
//!
//! Screen readers hear a list (several can be selected, in a multiple
//! selection) whose current item is the one the keyboard is on, each row a
//! list item named by the app, saying whether it's selected and its place
//! in the list.
//!
//! Windowed two ways ([`Windowing`]): scrolling itself, rows the same
//! height (put it in a [`crate::ScrolledWindow`] with
//! [`crate::ScrolledWindow::list`]), or in a page that scrolls as a whole,
//! rows of any height built in chunks near the screen.

use super::selection::{SelectionChange, SelectionMode};
use super::view::{Config, GridLayout, Item, Kind, Windowing, build};
use crate::focus::Ring;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{AnyElement, App, FocusHandle, SharedString, Window};
use std::ops::Range;
use std::rc::Rc;

/// The builder methods every collection view shares.
macro_rules! collection_methods {
    () => {
        /// How many items can be selected at once ([`SelectionMode::Single`]
        /// unless said).
        pub fn mode(mut self, mode: SelectionMode) -> Self {
            self.config.mode = mode;
            self
        }

        /// The item the keyboard is on: drawn with the focus ring while the
        /// view has the keyboard, and the one screen readers are on.
        pub fn cursor(mut self, cursor: Option<usize>) -> Self {
            self.config.cursor = cursor;
            self
        }

        /// Whether anything is selected (off unless said): Escape then
        /// clears it; with nothing selected, Escape goes on, to go back,
        /// close a dialog or empty a search.
        pub fn has_selection(mut self, any: bool) -> Self {
            self.config.has_selection = any;
            self
        }

        /// The focus handle the view takes the keyboard with (the app keeps
        /// it): without one the view has no keyboard.
        pub fn focus(mut self, focus: &FocusHandle) -> Self {
            self.config.focus = Some(focus.clone());
            self
        }

        /// The window's focus ring, round the item the keyboard is on.
        pub fn focus_ring(mut self, ring: &Ring) -> Self {
            self.config.ring = Some(ring.clone());
            self
        }

        /// What screen readers call the view: "Files", "Library".
        pub fn label(mut self, label: impl Into<SharedString>) -> Self {
            self.config.label = Some(label.into());
            self
        }

        /// Each item's name, for typing its first letters to go to it.
        pub fn names(mut self, names: impl Fn(usize) -> SharedString + 'static) -> Self {
            self.config.names = Some(Rc::new(names));
            self
        }

        /// What a press, a key or a rubber band asks of the selection, for
        /// the app to apply ([`crate::Selection::apply`], or its own). In
        /// [`SelectionMode::None`] only the cursor moves.
        pub fn on_select(
            mut self,
            on_select: impl Fn(&SelectionChange, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.config.on_select = Some(Rc::new(on_select));
            self
        }

        /// What opening an item does: a double click (or a single one, with
        /// [`Self::single_click_activate`]), or Enter.
        pub fn on_activate(
            mut self,
            on_activate: impl Fn(usize, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.config.on_activate = Some(Rc::new(on_activate));
            self
        }

        /// Told which items are about to be built, before they are: for an
        /// app to keep their pictures, or ask for them. Only for a view
        /// that scrolls itself.
        pub fn on_range(
            mut self,
            on_range: impl Fn(Range<usize>, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.config.on_range = Some(Rc::new(on_range));
            self
        }

        /// Whether a single click opens an item, as GTK's
        /// `single-click-activate` (Skiff's library), rather than a double.
        pub fn single_click_activate(mut self, single: bool) -> Self {
            self.config.single_click = single;
            self
        }

        /// The fill drawn under each item (selected, under the pointer),
        /// rounded `radius`; `None` for items that draw their own (a cover
        /// that lifts).
        pub fn fill(mut self, radius: Option<f32>) -> Self {
            self.config.fill_radius = radius;
            self
        }

        /// Whether a drag on empty space draws a rubber band, in a multiple
        /// selection (on unless said).
        pub fn rubber_band(mut self, band: bool) -> Self {
            self.config.rubber_band = band;
            self
        }

        /// Whether a press on an item is the view's (on unless said): it
        /// selects (through `on_select`), and a double click opens it
        /// (`on_activate`). Off, the app's items answer presses themselves
        /// (Aera's tiles, which tap, hold and drag), while the view still
        /// answers the keyboard, type-ahead and the rubber band (which
        /// starts only on empty space), keeps screen readers on the item the
        /// keyboard is on, and lights and presses each item's fill.
        pub fn item_presses(mut self, presses: bool) -> Self {
            self.config.item_presses = presses;
            self
        }

        /// Whether the view answers the keyboard (on unless said), with
        /// its [`Self::focus`]. Off, the app keeps its own keys (moving
        /// [`Self::cursor`] itself), while the view still holds the focus,
        /// so screen readers hear the item the keyboard is on.
        pub fn keys(mut self, keys: bool) -> Self {
            self.config.keys = keys;
            self
        }

        /// Room either side of the view, outside it, where a rubber band
        /// can start and reach too: the padding of a pane the view sits in
        /// (Aera's, whose band reaches the pane's edges, as Files' does).
        pub fn band_margin(mut self, margin: f32) -> Self {
            self.config.band_margin = margin;
            self
        }

        /// Room round the items, inside the scrolling: above, either side
        /// and below.
        pub fn padding(mut self, top: f32, sides: f32, bottom: f32) -> Self {
            self.config.padding = (top, sides, bottom);
            self
        }
    };
}

pub(crate) use collection_methods;

/// A list: `ListView::new(id, &scroll, count, row_height, |index, window,
/// cx| Item::new(..))`.
#[derive(IntoElement)]
pub struct ListView {
    config: Config,
}

impl ListView {
    /// The list called `id` (its element id and debug selector), windowed
    /// through `windowing` (a `&UniformListScrollHandle` the app keeps, or
    /// [`Windowing::in_page`]), of `count` rows `row_height` tall (an
    /// estimate, in a page), each drawn by `item`.
    pub fn new(
        id: impl Into<SharedString>,
        windowing: impl Into<Windowing>,
        count: usize,
        row_height: f32,
        item: impl Fn(usize, &mut Window, &mut App) -> Item + 'static,
    ) -> Self {
        ListView {
            config: Config::new(
                id.into(),
                Kind::List,
                count,
                GridLayout::list(row_height),
                windowing.into(),
                Rc::new(item),
            ),
        }
    }

    /// The room between rows.
    pub fn gap(mut self, gap: f32) -> Self {
        self.config.layout.row_gap = gap;
        self
    }

    collection_methods!();

    /// The list drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> AnyElement {
        build(self.config, None, style, window, cx)
    }
}

impl RenderOnce for ListView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window, cx)
    }
}
