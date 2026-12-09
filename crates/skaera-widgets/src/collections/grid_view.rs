//! A grid, as GTK's `GtkGridView`: items in rows across the view, only the
//! rows in view built, chosen in by press, rubber band and keyboard.
//!
//! The app says where items go ([`GridLayout`]: how many across, how big,
//! how far apart; `spread_gaps` and `spread_lanes` fit them to the room it
//! has) and draws each one ([`Item`]). A selected item fills grey, in
//! place. Items that draw their own look turn the fill off
//! ([`GridView::fill`]`(None)`): Skiff's library covers lift under the
//! pointer instead ([`crate::collections::lift`]) and carry no buttons or
//! marks. Keys and presses are as [`crate::ListView`]'s, the arrows moving
//! by item and row.
//!
//! Screen readers hear a grid of rows of cells (several selectable, in a
//! multiple selection), each cell named by the app with its row and
//! column, saying whether it's selected; its current cell is the one the
//! keyboard is on.

use super::list_view::collection_methods;
use super::selection::{SelectionChange, SelectionMode};
use super::view::{Config, GridLayout, Item, Kind, Windowing, build};
use crate::focus::Ring;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{AnyElement, App, FocusHandle, SharedString, Window};
use std::ops::Range;
use std::rc::Rc;

/// A grid: `GridView::new(id, &scroll, count, layout, |index, window, cx|
/// Item::new(..))`.
#[derive(IntoElement)]
pub struct GridView {
    config: Config,
}

impl GridView {
    /// The grid called `id` (its element id and debug selector), windowed
    /// through `windowing`, of `count` items placed by `layout`, each drawn
    /// by `item`.
    pub fn new(
        id: impl Into<SharedString>,
        windowing: impl Into<Windowing>,
        count: usize,
        layout: GridLayout,
        item: impl Fn(usize, &mut Window, &mut App) -> Item + 'static,
    ) -> Self {
        let mut config = Config::new(
            id.into(),
            Kind::Grid,
            count,
            layout,
            windowing.into(),
            Rc::new(item),
        );
        config.fill_radius = Some(16.);
        GridView { config }
    }

    collection_methods!();

    /// The grid drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> AnyElement {
        build(self.config, None, style, window, cx)
    }
}

impl RenderOnce for GridView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window, cx)
    }
}
