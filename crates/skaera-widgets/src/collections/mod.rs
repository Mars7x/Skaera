//! Collections, the widgets for showing many things: [`ScrolledWindow`] with
//! its overlay [`ScrollBar`], [`ListView`], [`GridView`] and [`ColumnView`]
//! (with [`ColumnViewHeader`]), the [`selection`] they share, [`LazyRows`] for
//! long lists in a page that scrolls as a whole, a [`PictureCard`], a cover's
//! [`press_in()`], and what a drag looks like ([`dnd`]: [`DragIcon`],
//! [`drop_highlight`], [`DropZone`]), and a folder opening while a drag rests on it
//! ([`spring_fill`]).
//!
//! Each works at a phone's width: a grid fits as many items across as the
//! room it's given holds ([`GridLayout::spread_gaps`],
//! [`GridLayout::spread_lanes`]), down to one, and a column view's app
//! hides the columns a narrow window has no room for.

mod cell;
pub mod column_view;
pub mod dnd;
pub mod grid_view;
pub mod lazy;
pub mod list_view;
pub mod picture_card;
pub mod press_in;
pub mod scrollbar;
pub mod scrolled_window;
pub mod selection;
pub mod spring;
mod view;

#[cfg(test)]
mod tests;

pub use column_view::{Column, ColumnView, ColumnViewHeader, SortOrder};
pub use dnd::{
    CardPart, DragCard, DragIcon, DropTarget, DropZone, drop_glow, drop_highlight,
    drop_highlight_at,
};
pub use grid_view::GridView;
pub use lazy::{LazyLayout, LazyRows};
pub use press_in::{PressIn, press_in};
pub use list_view::ListView;
pub use picture_card::{PictureCard, picture_shade};
pub use scrollbar::{ScrollBar, Scrolled, autoscroll_speed};
pub use scrolled_window::{REVEAL_ROOM, ScrolledWindow, reveal, reveal_offset};
pub use selection::{
    KeyAction, Selection, SelectionChange, SelectionMode, Shape, TypeAhead, key_action,
};
pub use spring::{spring_colour, spring_fill};
pub use view::{GridLayout, Item, Windowing};
