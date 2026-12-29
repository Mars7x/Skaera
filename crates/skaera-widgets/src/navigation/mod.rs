//! Structure and navigation, the widgets for laying out a window and moving
//! about it: [`ToolbarView`], the split views ([`NavigationSplitView`],
//! [`OverlaySplitView`]), [`NavigationView`], the view switchers
//! ([`ViewSwitcher`], [`ViewSwitcherBar`], [`InlineViewSwitcher`]), [`TabBar`], [`Pager`],
//! [`Sidebar`], [`Clamp`], [`PathBar`] and [`ActionBar`], with [`breakpoints`]
//! for the widths a window changes its layout at.
//!
//! Each works at a phone's width: the sidebar is never a floating card or
//! a panel over a scrim, but a full-screen page there, with what it opens
//! pushed over it.

pub mod action_bar;
pub mod breakpoints;
pub mod button_pill;
pub mod clamp;
pub mod floating;
mod give;
pub mod grow;
pub mod navigation_view;
pub mod pager;
pub mod path_bar;
pub mod sidebar;
pub mod split_view;
pub mod swipe;
pub mod tab_bar;
mod tab_out;
mod tab_spots;
pub mod toolbar_view;
pub mod view_switcher;

#[cfg(test)]
mod tests;

pub use action_bar::ActionBar;
pub use breakpoints::Layout;
pub(crate) use give::{Edges, Give};
pub use button_pill::ButtonPill;
pub(crate) use button_pill::INSET as BUTTON_PILL_INSET;
pub(crate) use floating::shadow;
pub use clamp::Clamp;
pub(crate) use floating::reach;
pub use floating::{FloatingRoom, floating_palette, floating_room};
pub use grow::{GrowEnd, PictureSpot};
pub use navigation_view::{
    NavigationPage, NavigationView, PageTransition, back_button, is_back_key, is_forward_key,
    page_title,
};
pub use pager::{Pager, PagerState};
pub use path_bar::{PathBar, PathSegment};
pub use sidebar::{Sidebar, SidebarItem, SidebarSection};
pub use split_view::{NavigationSplitView, OverlaySplitView, SidebarPosition};
pub use swipe::SwipeState;
pub use tab_bar::{DraggedTab, Tab, TabBar, TabBarState, TabPart};
pub use toolbar_view::{EdgeShadow, ToolbarView};
pub use view_switcher::{InlineViewSwitcher, ViewSwitcher, ViewSwitcherBar, ViewSwitcherItem};

/// Moves the keyboard focus from the item at `from` to the one at `to`,
/// among items that are Tab stops one after another: it steps through the
/// window's tab order, whatever focus handles the app has given them.
pub(crate) fn move_focus(from: usize, to: usize, window: &mut skaera::Window) {
    if to > from {
        (from..to).for_each(|_| window.focus_next());
    } else {
        (to..from).for_each(|_| window.focus_prev());
    }
}
