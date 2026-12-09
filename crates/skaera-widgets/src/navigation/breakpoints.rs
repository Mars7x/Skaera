//! Breakpoints, as libadwaita's `AdwBreakpoint`: the widths at which a
//! window changes its layout, so widgets and apps adapt to a phone's.
//!
//! Skaera lays out in one pass, so a widget can't see its own width before
//! it's drawn. The app reads the room it has from the window
//! ([`available_width`]) and tells each widget how to lay out:
//! [`NavigationSplitView::collapsed`](super::NavigationSplitView::collapsed),
//! [`ViewSwitcherBar::reveal`](super::ViewSwitcherBar::reveal) and so on,
//! usually from [`Layout::of`].

use crate::style::size;
use skaera::Window;

/// Up to this wide, a window is a phone's: 360 to 412 points across in
/// portrait, the widths GNOME's mobile shells give apps.
pub const PHONE: f32 = 412.;
/// Below this, a sidebar and its content can't sit side by side: a split
/// view collapses to one page at a time, as libadwaita's apps do at
/// `max-width: 600sp`.
pub const SPLIT: f32 = 600.;
/// Below this, a header's view switcher gives way to a bar along the
/// window's foot, as libadwaita's `ViewSwitcherBar` does at
/// `max-width: 550sp`.
pub const SWITCHER: f32 = 550.;

/// How a window lays out at a width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layout {
    /// A phone's: one page at a time, switchers along the foot.
    Phone,
    /// Too narrow for a sidebar beside its content, wider than a phone.
    Narrow,
    /// A desktop window: sidebar and content side by side.
    Wide,
}

impl Layout {
    /// The layout for `width` points of room.
    pub fn of(width: f32) -> Layout {
        if width <= PHONE {
            Layout::Phone
        } else if width < SPLIT {
            Layout::Narrow
        } else {
            Layout::Wide
        }
    }

    /// Whether a split view collapses to one page at a time.
    pub fn collapsed(self) -> bool {
        self != Layout::Wide
    }
}

/// Whether `width` is narrow enough for the view switcher to move to the
/// window's foot ([`SWITCHER`]).
pub fn switcher_at_foot(width: f32) -> bool {
    width < SWITCHER
}

/// The room a window's content has across: its width, less a floating
/// window's shadow either side.
pub fn available_width(window: &Window) -> f32 {
    let inset = if crate::window::floating(window) {
        size::RESIZE_INSET * 2.
    } else {
        0.
    };
    f32::from(window.viewport_size().width) - inset
}
