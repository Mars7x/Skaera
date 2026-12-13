//! Long lists inside a page that scrolls as a whole, such as a game's 547
//! achievements under its art and tabs: only the stretch on screen, and
//! half a screen's height either side, is built each frame. The rest stands
//! in as empty space of the height it measured when last shown, or an
//! estimate until it has been. Skaera's own `list` and `uniform_list` scroll
//! by themselves, so they can't sit in a page that scrolls as one; a
//! [`crate::ListView`] or [`crate::GridView`] given the page's scroll
//! (`in_page`) windows its rows with this.
//!
//! Rows go in chunks, each measured as a whole, so rows of differing
//! heights (a description that wraps) need no height known ahead. A chunk
//! above the screen that turns out taller or shorter than what stood in for
//! it moves the scroll by as much, so what's on screen stays put.
//!
//! A built chunk is laid out on its own, at the width the list had last
//! frame ([`Chunk`]), and stands in the page as one box of the height that
//! gave. Laid out in the page's own tree, a row's text was measured again
//! by every box of a page's thirty-deep flex chain each time a chunk came
//! in: 400 times a name, 60 to 85 ms a frame, so a friends list stuttered
//! every few rows as it scrolled.
//!
//! From Skiff's `lazy.rs`.

use skaera::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, IntoElement,
    LayoutId, ParentElement, Pixels, ScrollHandle, SharedString, Style, Styled, Window, canvas,
    div, px, relative, size,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Rows built or left out together, for rows of any height: a chunk above
/// the screen that measures unlike its stand-in moves the scroll by the
/// difference, and with chunks this size that's rare enough not to show.
/// (At 2, a friends list of headings and rows corrected the scroll so
/// often that it jumped back and forth as it scrolled.)
const CHUNK: usize = 8;

/// What's known of each lazy list on screen, by its key: kept by the view
/// between frames.
#[derive(Clone, Default)]
pub struct LazyRows(Rc<RefCell<HashMap<SharedString, Chunks>>>);

/// How a lazy list is laid out.
#[derive(Clone, Copy)]
pub struct LazyLayout {
    /// A row's height before it has been measured, with any gap.
    pub estimate: f32,
    /// The space between rows.
    pub gap: f32,
    /// Where the list opens: its start (a page), or its end (a chat).
    pub from_end: bool,
}

impl LazyLayout {
    /// Rows of about `estimate` points, touching, opening at the start.
    pub fn rows(estimate: f32) -> LazyLayout {
        LazyLayout {
            estimate,
            gap: 0.,
            from_end: false,
        }
    }
}

#[derive(Default)]
struct Chunks {
    /// The width the heights were measured at: another width wraps text
    /// differently, so they're measured again.
    width: f32,
    /// Each chunk's height, once it has been built and laid out.
    heights: Vec<Option<f32>>,
    /// Where each chunk's top was on screen last frame, and the page's
    /// scroll offset then.
    tops: Vec<Option<(f32, f32)>>,
}

impl LazyRows {
    /// `count` rows (built by `row`) for the list `key`, in a page scrolled
    /// by `scroll`: a chunk of them near the screen built, the others as
    /// space. The list's container puts `layout.gap` between its children,
    /// as each chunk does between its rows.
    pub fn rows(
        &self,
        key: impl Into<SharedString>,
        count: usize,
        layout: LazyLayout,
        scroll: &ScrollHandle,
        row: impl FnMut(usize) -> AnyElement,
    ) -> Vec<AnyElement> {
        self.rows_chunked(key, count, layout, CHUNK, scroll, row)
    }

    /// [`LazyRows::rows`] in chunks of `chunk` rows: smaller for rows whose
    /// height is known ahead (a grid's, at its pitch), which never correct
    /// the scroll, so scrolling into them builds a few at a time. A grid's
    /// row holds several items, and 8 rows of six covers built in one frame
    /// took 10 ms, a dropped frame each time a chunk came in
    /// (`examples/scroll_bench.rs`).
    pub fn rows_chunked(
        &self,
        key: impl Into<SharedString>,
        count: usize,
        layout: LazyLayout,
        chunk_rows: usize,
        scroll: &ScrollHandle,
        mut row: impl FnMut(usize) -> AnyElement,
    ) -> Vec<AnyElement> {
        let chunk_rows = chunk_rows.max(1);
        let LazyLayout {
            estimate,
            gap,
            from_end,
        } = layout;
        let key = key.into();
        let chunks = count.div_ceil(chunk_rows);
        let viewport = scroll.bounds();
        let (top, bottom) = (f32::from(viewport.top()), f32::from(viewport.bottom()));
        // Half a screen's height either side, so a fling shows rows, not
        // space.
        let margin = (bottom - top) / 2.;
        let offset_now = f32::from(scroll.offset().y);
        let (width, shown): (f32, Vec<(bool, f32)>) = {
            let mut lists = self.0.borrow_mut();
            let list = lists.entry(key.clone()).or_default();
            list.heights.resize(chunks, None);
            list.tops.resize(chunks, None);
            let shown = (0..chunks)
                .map(|chunk| {
                    let rows = chunk_rows.min(count - chunk * chunk_rows);
                    let height = list.heights[chunk].unwrap_or(estimate * rows as f32 - gap);
                    let near = match list.tops[chunk] {
                        // Moved since by however far the page scrolled.
                        Some((was, offset_then)) => {
                            let at = was + (offset_now - offset_then);
                            at < bottom + margin && at + height > top - margin
                        }
                        // Not laid out yet (the list just appeared): the
                        // chunks it opens on.
                        None if from_end => chunk + 2 >= chunks,
                        None => chunk < 2,
                    };
                    (near, height)
                })
                .collect();
            (list.width, shown)
        };
        shown
            .into_iter()
            .enumerate()
            .map(|(chunk, (near, height))| {
                let stood = height;
                let first = chunk * chunk_rows;
                let rows = first..(first + chunk_rows).min(count);
                let place = Place {
                    lists: self.0.clone(),
                    key: key.clone(),
                    chunk,
                    stood,
                    scroll: scroll.clone(),
                };
                // Built, once the list's width is known: laid out on its own.
                if near && width > 0. {
                    return Chunk {
                        rows: div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(gap))
                            .children(rows.map(&mut row))
                            .into_any_element(),
                        width,
                        height: 0.,
                        place,
                    }
                    .into_any_element();
                }
                // Otherwise in the page: the space standing in for rows not
                // built, or the list's first frame, its width not known yet.
                let measure = canvas(
                    move |bounds, window, _| {
                        place.record(bounds, near.then_some(bounds.size.height), window)
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full();
                // Never shrunk: in a column of fixed height (a page's,
                // a pane's), flex shrinks its children to fit, which squeezed
                // the space standing in for rows not built to nothing, so the
                // list ended early and jumped as it scrolled.
                let chunk = div().relative().w_full().flex_none().child(measure);
                if near {
                    chunk
                        .flex()
                        .flex_col()
                        .gap(px(gap))
                        .children(rows.map(&mut row))
                        .into_any_element()
                } else {
                    chunk.h(px(height)).into_any_element()
                }
            })
            .collect()
    }

    /// [`LazyRows::rows`] for rows already made, only those near the screen
    /// laid out and drawn: where rows depend on the ones before (a chat's
    /// times and names between its messages).
    pub fn made(
        &self,
        key: impl Into<SharedString>,
        rows: Vec<AnyElement>,
        layout: LazyLayout,
        scroll: &ScrollHandle,
    ) -> Vec<AnyElement> {
        let count = rows.len();
        let mut rows: Vec<Option<AnyElement>> = rows.into_iter().map(Some).collect();
        self.rows(key, count, layout, scroll, |index| {
            rows[index]
                .take()
                .unwrap_or_else(|| div().into_any_element())
        })
    }
}

/// Where a chunk is in its list, to note what it measured.
struct Place {
    lists: Rc<RefCell<HashMap<SharedString, Chunks>>>,
    key: SharedString,
    chunk: usize,
    /// The height that stood in for it this frame.
    stood: f32,
    scroll: ScrollHandle,
}

impl Place {
    /// Notes the chunk at `bounds`, with its rows' own height when they
    /// were built (`measured`), the list's width, and where it was.
    fn record(&self, bounds: Bounds<Pixels>, measured: Option<Pixels>, window: &mut Window) {
        let mut lists = self.lists.borrow_mut();
        let Some(list) = lists.get_mut(&self.key) else {
            return;
        };
        let width = f32::from(bounds.size.width);
        if (width - list.width).abs() > 0.5 {
            list.width = width;
            list.heights.iter_mut().for_each(|height| *height = None);
        }
        let offset = f32::from(self.scroll.offset().y);
        list.tops[self.chunk] = Some((f32::from(bounds.top()), offset));
        // Only a built chunk's height is its own.
        let Some(measured) = measured.map(f32::from) else {
            return;
        };
        let known = list.heights[self.chunk];
        list.heights[self.chunk] = Some(measured);
        // Measured unlike what stood in for it: laid out again with what's
        // now known.
        let moved = measured - known.unwrap_or(self.stood);
        if moved.abs() > 0.5 {
            // Above the screen, it moved what's on screen by as much: the
            // scroll follows.
            if bounds.top() + px(measured) <= self.scroll.bounds().top() {
                let mut at = self.scroll.offset();
                at.y -= px(moved);
                self.scroll.set_offset(at);
            }
            window.refresh();
        }
    }
}

/// A built chunk, laid out on its own at the list's width (its rows' text
/// measured once, not by every box above it), standing in the page as one
/// box of the height that gave.
struct Chunk {
    rows: AnyElement,
    /// The list's width last frame, to lay the rows out at.
    width: f32,
    /// The height they took at it.
    height: f32,
    place: Place,
}

impl IntoElement for Chunk {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Chunk {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let laid = self.rows.layout_as_root(
            size(
                AvailableSpace::Definite(px(self.width)),
                AvailableSpace::MinContent,
            ),
            window,
            cx,
        );
        self.height = f32::from(laid.height);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = laid.height.into();
        // Never shrunk, as the space standing in for rows isn't.
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The list changed width (the window resized): laid out again at
        // the new one, and the page again next frame with what it measured.
        let mut height = px(self.height);
        if (f32::from(bounds.size.width) - self.width).abs() > 0.5 {
            height = self
                .rows
                .layout_as_root(
                    size(
                        AvailableSpace::Definite(bounds.size.width),
                        AvailableSpace::MinContent,
                    ),
                    window,
                    cx,
                )
                .height;
        }
        self.rows.prepaint_at(bounds.origin, window, cx);
        self.place.record(bounds, Some(height), window);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.rows.paint(window, cx);
    }
}
