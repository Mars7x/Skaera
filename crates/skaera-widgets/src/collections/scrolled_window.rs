//! A scrolled area: its content scrolls under an overlay scrollbar
//! ([`ScrollBar`]), with a soft shadow along an edge that content has scrolled
//! past (the top, once it's scrolled down; the foot, while there's more
//! below).
//!
//! The scrolling is Skaera's own: a mouse wheel's notch glides in over a
//! few frames, a touchpad moves at once, and a touchpad's fingers lifting
//! mid-swipe fling the content on, slowing to a stop (kinetic scrolling).
//! [`ScrollHandle::glide_by`] and [`ScrollHandle::glide_to`] ease it
//! there from code, as the keyboard moving through a list does. With
//! animations off, every move is at once and the shadows come and go at
//! once.
//!
//! Screen readers hear only its content; the keyboard scrolls it by
//! moving through what's in it. Content with nothing to move through (a
//! page of text, a picture) is given a focus handle
//! ([`ScrolledWindow::keyboard`]): the area is then a Tab stop that the
//! arrows, Page Up and Page Down, Home and End scroll.
//!
//! The area holds children laid out in a column ([`ScrolledWindow::child`]),
//! or a list that scrolls itself ([`ScrolledWindow::list`]: a
//! [`crate::ListView`] or [`crate::GridView`] scrolling through the same
//! handle).

use super::scrollbar::{ScrollBar, Scrolled};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, ElementId, FocusHandle, ScrollHandle, SharedString, Stateful, Window,
    div, point, px,
};

/// How tall an edge's shadow is.
pub const SHADOW_HEIGHT: f32 = 14.;
/// How far an arrow scrolls an area that has the keyboard.
pub const ARROW_STEP: f32 = 40.;
/// How much of the area Page Up and Page Down scroll it, so a line of what
/// was shown stays in sight.
pub const PAGE_SHARE: f32 = 0.9;

/// Where a key on an area that has the keyboard scrolls it to (0 at the
/// top, negative scrolled down), from `offset`, for an area `viewport`
/// tall that scrolls `range`; `None` for a key it leaves alone, or one that
/// can't scroll it further that way (an arrow there goes on, to the next
/// control that way).
pub fn key_offset(key: &str, offset: f32, viewport: f32, range: f32) -> Option<f32> {
    let page = (viewport * PAGE_SHARE).max(ARROW_STEP);
    let to = match key {
        "up" => offset + ARROW_STEP,
        "down" => offset - ARROW_STEP,
        "pageup" => offset + page,
        "pagedown" | "space" => offset - page,
        "home" => 0.,
        "end" => -range,
        _ => return None,
    }
    .clamp(-range.max(0.), 0.);
    ((to - offset).abs() > 0.5).then_some(to)
}

enum Content {
    /// Children of the area, which scrolls them.
    Children(Vec<AnyElement>),
    /// A list scrolling itself through the area's handle.
    List(AnyElement),
}

/// A scrolled area: `ScrolledWindow::new(id, &scroll, &bar).child(..)`.
#[derive(IntoElement)]
pub struct ScrolledWindow {
    id: SharedString,
    scroll: ScrollHandle,
    bar: ScrollBar,
    content: Content,
    shadows: (bool, bool),
    horizontal: bool,
    still_when_whole: bool,
    palette: Option<Style>,
    focus: Option<FocusHandle>,
}

impl ScrolledWindow {
    /// The area called `id` (its element id and debug selector; the
    /// scrollbar's is `{id}-scrollbar`), scrolled through `scroll`, with
    /// `bar` its scrollbar. The view keeps both, so the area holds its
    /// place and the bar its fade between frames.
    pub fn new(id: impl Into<SharedString>, scroll: &ScrollHandle, bar: &ScrollBar) -> Self {
        ScrolledWindow {
            id: id.into(),
            scroll: scroll.clone(),
            bar: bar.clone(),
            content: Content::Children(Vec::new()),
            shadows: (true, true),
            horizontal: false,
            still_when_whole: false,
            palette: None,
            focus: None,
        }
    }

    /// Adds a child, under any earlier one.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        if let Content::Children(children) = &mut self.content {
            children.push(child.into_any_element());
        }
        self
    }

    /// Adds children, under any earlier ones.
    pub fn children(mut self, more: impl IntoIterator<Item = impl IntoElement>) -> Self {
        if let Content::Children(children) = &mut self.content {
            children.extend(more.into_iter().map(IntoElement::into_any_element));
        }
        self
    }

    /// A list that scrolls itself through the area's handle (a
    /// [`crate::ListView`] or [`crate::GridView`] given the same one), in
    /// place of children.
    pub fn list(mut self, list: impl IntoElement) -> Self {
        self.content = Content::List(list.into_any_element());
        self
    }

    /// Whether the top and the foot cast their shadows (both, unless said):
    /// off where a [`crate::ToolbarView`] given the same scroll casts its own.
    pub fn shadows(mut self, top: bool, bottom: bool) -> Self {
        self.shadows = (top, bottom);
        self
    }

    /// Scrolls sideways too (the bar is only drawn up the side).
    pub fn horizontal(mut self, horizontal: bool) -> Self {
        self.horizontal = horizontal;
        self
    }

    /// Bounces only when it has more than it shows, as what scrolls in a
    /// dialog does.
    pub(crate) fn still_when_whole(mut self) -> Self {
        self.still_when_whole = true;
        self
    }

    /// Takes the keyboard with `focus` (the view keeps it), for content
    /// with nothing of its own the keyboard can move to: the area is a Tab
    /// stop, and the arrows, Page Up and Page Down (and Space), Home and
    /// End scroll it while it has the keyboard itself.
    pub fn keyboard(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Draws it in this palette rather than the window's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The area drawn in `style`: a `relative` box filling what it's given.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let ScrolledWindow {
            id,
            scroll,
            bar,
            content,
            shadows: (top, bottom),
            horizontal,
            still_when_whole,
            palette,
            focus,
        } = self;
        let style = palette.as_ref().unwrap_or(style);
        let part = |name: &str| SharedString::from(format!("{id}-{name}"));
        let shadow = crate::window::shadow_colour(style);
        let body = match content {
            Content::Children(children) => div()
                .id(ElementId::Name(part("content")))
                .size_full()
                .overflow_y_scroll()
                .when(horizontal, |area| area.overflow_x_scroll())
                .when(still_when_whole, |area| area.still_when_whole())
                .track_scroll(&scroll)
                .children(children)
                .into_any_element(),
            Content::List(list) => list,
        };
        let edge = |name: &str, edge: skaera::ShadowEdge| {
            skaera::scroll_shadow(part(name), scroll.clone(), edge, shadow)
                .absolute()
                .left_0()
                .right_0()
                .h(px(SHADOW_HEIGHT))
        };
        let selector = id.clone();
        div()
            .id(ElementId::Name(id.clone()))
            .debug_selector(move || selector.to_string())
            .relative()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(body)
            .when(top, |area| {
                area.child(edge("top-shadow", skaera::ShadowEdge::Top).top_0())
            })
            .when(bottom, |area| {
                area.child(edge("bottom-shadow", skaera::ShadowEdge::Bottom).bottom_0())
            })
            .children(bar.overlay(scroll.clone(), part("scrollbar"), style))
            .when_some(focus, |area, focus| {
                let own = focus.clone();
                area.track_focus(&focus.tab_stop(true))
                    .on_key_down(move |event, window, cx| {
                        let keys = &event.keystroke;
                        if !own.is_focused(window) || keys.modifiers.modified() {
                            return;
                        }
                        let (offset, viewport, range) = (
                            Scrolled::offset(&scroll),
                            scroll.viewport(),
                            Scrolled::range(&scroll),
                        );
                        if let Some(to) = key_offset(&keys.key, offset, viewport, range) {
                            cx.stop_propagation();
                            let at = scroll.offset();
                            scroll.glide_to(point(at.x, px(to)));
                            window.refresh();
                        }
                    })
            })
    }
}

impl RenderOnce for ScrolledWindow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}

/// The room [`reveal`] leaves between an item and the area's edge, for the
/// focus ring round it: flush, the ring fell past the window's own edge.
pub const REVEAL_ROOM: f32 = crate::style::space::S;

/// Scrolls `scrolled` by as little as brings `top..bottom` (in the area's
/// own coordinates: 0 its content's top) into view, with [`REVEAL_ROOM`]
/// either side, eased as the keyboard moving through a list is. Nothing when
/// it's already in view; something taller than the area shows its top.
pub fn reveal(scroll: &ScrollHandle, top: f32, bottom: f32) {
    if let Some(to) = reveal_offset(scroll, top, bottom) {
        let at = scroll.offset();
        scroll.glide_to(skaera::point(at.x, px(to)));
    }
}

/// The offset [`reveal`] glides `scroll` to (0 at the top, negative
/// scrolled down), or `None` when `top..bottom` is already in view: for an
/// app that moves there itself, such as at once while its own motion
/// setting is off.
pub fn reveal_offset(scroll: &ScrollHandle, top: f32, bottom: f32) -> Option<f32> {
    let viewport = scroll.viewport();
    let shown = -Scrolled::offset(scroll);
    let (top, bottom) = (top - REVEAL_ROOM, bottom + REVEAL_ROOM);
    let to = if top < shown || bottom - top > viewport {
        top
    } else if bottom > shown + viewport {
        bottom - viewport
    } else {
        return None;
    };
    // Before the area's first layout its range is unknown (0): not held
    // to it then.
    let range = Scrolled::range(scroll);
    let to = if range > 0. { to.min(range) } else { to }.max(0.);
    Some(-to)
}
