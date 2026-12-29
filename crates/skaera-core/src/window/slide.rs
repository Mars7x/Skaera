//! Scrolling without drawing the window again.
//!
//! While a page is scrolled it comes out as it was, further on: laying the
//! window out again only finds out where that is. So what's in a scroll area
//! is painted into a picture of its own while it's scrolled, a screen more of
//! it each way than can be seen, and that slides by itself, as what's in
//! motion does (`super::moving`): each frame puts it where its glide has got
//! to, over the last frame's scene.
//!
//! What else follows it, as its scroll bar does, is painted by
//! [`Window::follow_scroll`]. Where something doesn't, the window is drawn as
//! ever: when what was drawn asked where the area is scrolled to
//! ([`ScrollHandle::offset`]; [`ScrollHandle::offset_as`] says when that
//! matters), or when what was painted runs out.
//!
//! A list that builds only the rows in view ([`crate::uniform_list`]) builds
//! some more the way it's going, and slides until those run out.
//!
//! What the pointer had lit goes on with the page, and what's under it by then
//! lights once it stops. Each thing lit for the moment it took to go by, the
//! window was drawn for every one, and flickered. While it's pulled past its
//! end, what lights is what's under the pointer once it's back.
//!
//! As with [`crate::kept`], once it stops, or a button or key is pressed, or
//! the pointer moves, the window is drawn itself again.

use super::moving::{Moving, What};
use crate::element::scrolling::Scrolling;
use crate::{
    App, Bounds, ContentMask, EntityId, Pixels, Point, ScaledPixels, ScrollHandle, Shapes, Window,
    px,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

thread_local! {
    /// Which drawing of a window is under way, if one is, and how many there
    /// have been.
    static DRAWING: Cell<Option<u64>> = const { Cell::new(None) };
    static DRAWN: Cell<u64> = const { Cell::new(0) };
}

/// A window begins to be drawn: which drawing it is.
pub(super) fn begin_drawing() -> u64 {
    let drawing = DRAWN.get() + 1;
    DRAWN.set(drawing);
    DRAWING.set(Some(drawing));
    drawing
}

pub(super) fn end_drawing() {
    DRAWING.set(None);
}

/// What the last drawing made of where an area is scrolled to.
#[derive(Default)]
pub(crate) struct Followed {
    /// The drawing that asked for exactly where.
    exactly: Cell<Option<u64>>,
    /// Whether what one made of it is still the same.
    same: RefCell<(u64, Vec<Box<dyn Fn(Point<Pixels>) -> bool>>)>,
}

impl std::fmt::Debug for Followed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Followed")
            .field("exactly", &self.exactly)
            .finish_non_exhaustive()
    }
}

impl Followed {
    pub(crate) fn asked(&self) {
        if let Some(drawing) = DRAWING.get() {
            self.exactly.set(Some(drawing));
        }
    }

    pub(crate) fn asked_as(&self, same: impl Fn(Point<Pixels>) -> bool + 'static) {
        if let Some(drawing) = DRAWING.get() {
            let mut all = self.same.borrow_mut();
            if all.0 != drawing {
                *all = (drawing, Vec::new());
            }
            all.1.push(Box::new(same));
        }
    }

    /// Whether what `drawing` drew is so at `offset` too.
    fn allows(&self, drawing: u64, offset: Point<Pixels>) -> bool {
        let same = self.same.borrow();
        self.exactly.get() != Some(drawing)
            && (same.0 != drawing || same.1.iter().all(|same| same(offset)))
    }
}

/// A scroll area that may slide by itself.
pub(crate) struct Slide {
    scrolling: Scrolling,
    view: EntityId,
    /// Where it was drawn scrolled to, and where it is by now, on whole
    /// pixels.
    drawn: Point<ScaledPixels>,
    at: Point<ScaledPixels>,
    pub(super) clip: ContentMask<Pixels>,
    /// What answers the pointer in it, of the frame's: where each is, wherever
    /// that can be seen.
    hitboxes: Range<usize>,
    spots: Vec<Bounds<Pixels>>,
    /// The scene's `unseen` as its laying out began, and whether all of it is
    /// painted.
    unseen: usize,
    whole: bool,
    /// How far up and down it may be scrolled with what a list built of its
    /// rows ([`Window::built_for`]).
    built: Option<(Pixels, Pixels)>,
    /// Whether nothing drawn elsewhere goes by where something in it is.
    ready: bool,
    /// Whether the focus ring is round something in it, drawn over the window
    /// ([`Window::ring_here`]).
    ringed: bool,
    /// Whether it's to go on with the next frame.
    asked: bool,
}

impl Window {
    /// Paints shapes that go by where `scroll` is scrolled to
    /// ([`ScrollHandle::offset_now`]), such as its scroll bar. As with
    /// [`Self::paint_moving`], nothing else is drawn again meanwhile. It's
    /// for what's painted after the area itself.
    pub fn follow_scroll(
        &mut self,
        scroll: &ScrollHandle,
        paint: impl Fn(&mut Shapes) -> bool + 'static,
    ) -> bool {
        self.invalidator.debug_assert_paint();
        self.paint_moving_thing(What::Follows(scroll.shared_offset(), Rc::new(paint)))
    }

    /// Whether what follows `offset` goes on with it by itself.
    pub(super) fn slides(&self, offset: &Rc<RefCell<Point<Pixels>>>) -> bool {
        let mut slides = self.next_frame.slides.iter();
        slides.any(|slide| slide.ready && Rc::ptr_eq(&slide.scrolling.offset, offset))
    }

    /// A focus ring drawn over the window goes round what's being laid out or
    /// painted here: what that's clipped to. A scroll area it's in is drawn
    /// each frame it's scrolled while the focus shows, as the ring wouldn't
    /// slide with it.
    pub fn ring_here(&mut self) -> Bounds<Pixels> {
        let clip = self.content_mask().bounds;
        let Some(ix) = self.sliding else {
            return clip;
        };
        let slide = &mut self.next_frame.slides[ix];
        slide.ringed |= self.focus_visible;
        // More of it is laid out than can be seen.
        clip.intersect(&slide.clip.bounds)
    }

    /// Where the scroll area being painted, the innermost, is scrolled to, now
    /// and as it goes on: for a focus ring leaving something in it.
    pub fn scrolled_here(&self) -> Option<Rc<RefCell<Point<Pixels>>>> {
        Some(self.scroll_areas.last()?.scroll.offset.clone())
    }

    /// What cuts off a focus ring round what's being painted, in the scroll
    /// areas that's in: their edges, and [`RING_ROOM`](crate::RING_ROOM) past
    /// one there's no more to scroll to. None outside any.
    pub fn ring_edge(&self) -> Option<Bounds<Pixels>> {
        let room = px(crate::RING_ROOM);
        let edges = self.scroll_areas.iter().map(|area| area.ring_edge(room));
        edges.reduce(|edge, inner| edge.intersect(&inner))
    }

    /// Something isn't painted, as it can't be seen where it is.
    pub(crate) fn note_unseen(&mut self) {
        self.next_frame.scene.unseen += 1;
    }

    /// Lays out what's in a scroll area by `f`, with `at` where it's scrolled
    /// to. If it's what's being scrolled, that's ready to slide.
    pub(crate) fn lay_sliding<R>(
        &mut self,
        scrolling: Scrolling,
        at: Point<Pixels>,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let scrolled = self.scrolled_last == Rc::as_ptr(&scrolling.offset) as usize;
        // What asked where it is last time will again.
        let handle = scrolling.handle.as_ref();
        let asks = handle.is_some_and(|handle| {
            handle.followed(|followed| followed.exactly.get() == Some(self.drawn_as))
        });
        if !scrolled || asks || self.sliding.is_some() || !self.draws_recordings(cx) {
            return f(self, cx);
        }
        let at = self.whole_pixels(at);
        let slide = Slide {
            view: self.current_view(),
            drawn: at,
            at,
            clip: self.content_mask(),
            hitboxes: 0..0,
            spots: Vec::new(),
            unseen: self.next_frame.scene.unseen,
            whole: false,
            built: None,
            ready: false,
            ringed: false,
            asked: false,
            scrolling,
        };
        let ix = self.next_frame.slides.len();
        let start = self.next_frame.hitboxes.len();
        let over = self.next_frame.deferred_draws.len();
        self.content_mask_stack.push(slide.painted());
        self.next_frame.slides.push(slide);
        self.sliding = Some(ix);
        let result = f(self, cx);
        self.sliding = None;
        self.content_mask_stack.pop();
        let slide = &mut self.next_frame.slides[ix];
        slide.hitboxes = start..self.next_frame.hitboxes.len();
        for hitbox in &mut self.next_frame.hitboxes[start..] {
            let seen = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
            slide.spots.push(seen);
            hitbox.content_mask = hitbox.content_mask.intersect(&slide.clip);
        }
        slide.ready = self.next_frame.deferred_draws.len() == over;
        result
    }

    /// The area at `offset`, if it's the one being laid out to slide: how far
    /// it has gone since it was last drawn, 0 where that isn't known.
    pub(crate) fn sliding_on(&self, offset: &Rc<RefCell<Point<Pixels>>>) -> Option<Pixels> {
        let slide = &self.next_frame.slides[self.sliding?];
        if !Rc::ptr_eq(&slide.scrolling.offset, offset) {
            return None;
        }
        let mut before = self.rendered_frame.slides.iter();
        let before = before.find(|before| Rc::ptr_eq(&before.scrolling.offset, offset));
        Some(before.map_or(px(0.), |before| {
            Pixels((slide.drawn.y - before.drawn.y).0 / self.scale_factor)
        }))
    }

    /// The list being laid out to slide has built the rows seen while it's
    /// scrolled from `from` to `to`, and no others.
    pub(crate) fn built_for(&mut self, from: Pixels, to: Pixels) {
        if let Some(ix) = self.sliding {
            self.next_frame.slides[ix].built = Some((from, to));
        }
    }

    /// Paints what's in the scroll area at `offset` by `f`: aside, if it was
    /// laid out to slide.
    pub(crate) fn paint_sliding(
        &mut self,
        offset: &Rc<RefCell<Point<Pixels>>>,
        f: impl FnOnce(&mut Window),
    ) {
        let mut slides = self.next_frame.slides.iter();
        let found = slides.position(|slide| Rc::ptr_eq(&slide.scrolling.offset, offset));
        let aside = self.pictures_open > 0 || self.scenes_aside > 0 || self.element_zoom.is_some();
        let Some(ix) = found else {
            return f(self);
        };
        if aside {
            // The enclosing picture owns these pixels. There will be no
            // separate picture for slide_one to move with the hitboxes.
            self.next_frame.slides[ix].ready = false;
            return f(self);
        }
        self.content_mask_stack
            .push(self.next_frame.slides[ix].painted());
        self.sliding = Some(ix);
        let picture = self.painted_aside(f);
        self.sliding = None;
        self.content_mask_stack.pop();
        let slide = &mut self.next_frame.slides[ix];
        slide.ready &= !slide.ringed;
        let unseen = picture.scene.unseen + self.next_frame.scene.unseen;
        // What moves by itself doesn't say what of it was cut off.
        slide.whole = unseen == slide.unseen && picture.moving.is_empty();
        let slide = slide.ready.then_some(ix);
        self.painted_recording();
        self.paint_kept(&picture, Point::default(), slide);
    }

    /// The area at `offset` is what's being scrolled.
    pub(crate) fn note_sliding(&mut self, offset: &Rc<RefCell<Point<Pixels>>>) {
        self.scrolled_last = Rc::as_ptr(offset) as usize;
    }

    /// Has the area at `offset`, being drawn, go on scrolling with the next
    /// frame.
    pub(crate) fn go_on_sliding(&mut self, offset: &Rc<RefCell<Point<Pixels>>>) {
        let mut slides = self.next_frame.slides.iter_mut();
        match slides.find(|slide| Rc::ptr_eq(&slide.scrolling.offset, offset)) {
            Some(slide) => {
                slide.asked = true;
                self.ask_to_move();
            }
            None => self.request_moving_frame(),
        }
    }

    /// The area at `offset`, in `view`, was scrolled: it slides, or is drawn
    /// again.
    pub(crate) fn slide_or_draw(
        &mut self,
        offset: &Rc<RefCell<Point<Pixels>>>,
        view: EntityId,
        cx: &mut App,
    ) {
        self.note_sliding(offset);
        let mut slides = self.rendered_frame.slides.iter_mut();
        let slide = slides.find(|slide| slide.ready && Rc::ptr_eq(&slide.scrolling.offset, offset));
        if let Some(slide) = slide {
            slide.asked = true;
            self.ask_to_move();
        } else {
            self.set_moving();
            cx.notify(view);
        }
    }

    fn whole_pixels(&self, at: Point<Pixels>) -> Point<ScaledPixels> {
        at.map(|at| ScaledPixels((at.0 * self.scale_factor).round()))
    }

    /// Whether anything is to slide with this frame.
    pub(super) fn asked_to_slide(&self) -> bool {
        self.rendered_frame.slides.iter().any(|slide| slide.asked)
    }

    /// What was to slide is drawn with the window instead.
    pub(super) fn draw_slides(&mut self, cx: &mut App) {
        self.set_moving();
        for slide in &mut self.rendered_frame.slides {
            if std::mem::take(&mut slide.asked) {
                cx.notify(slide.view);
            }
        }
    }

    /// Takes what slides a frame further on. Whether it could: if not, the
    /// window has to be drawn.
    pub(super) fn slide_on(&mut self, things: &mut [Moving], cx: &App) -> bool {
        if self.a11y.is_active() || cx.has_active_drag() {
            return false;
        }
        let mut slides = std::mem::take(&mut self.rendered_frame.slides);
        let slid = slides.iter_mut().enumerate().all(|(ix, slide)| {
            !slide.asked || slide.ready && self.slide_one(ix, slide, things, cx)
        });
        self.rendered_frame.slides = slides;
        if slid {
            // Those waiting for the motion to end go on waiting.
            self.recordings.motions += 1;
            self.mouse_hit_test = self.pointer_hit_test(&self.rendered_frame);
        }
        slid
    }

    fn slide_one(&mut self, ix: usize, slide: &mut Slide, things: &mut [Moving], cx: &App) -> bool {
        let scale = self.scale_factor;
        let (to, _, more) = slide.scrolling.place(false, scale, cx);
        let offset = *slide.scrolling.offset.borrow();
        let handle = slide.scrolling.handle.as_ref();
        let drawing = self.drawn_as;
        if handle.is_some_and(|handle| !handle.followed(|seen| seen.allows(drawing, offset))) {
            return false;
        }
        if slide.built.is_some_and(|(from, last)| to.y < from || to.y > last) {
            return false;
        }
        let to = self.whole_pixels(to);
        let (gone, room) = (to - slide.drawn, slide.clip.bounds.size.scale(scale));
        if !slide.whole && (gone.x.0.abs() > room.width.0 || gone.y.0.abs() > room.height.0) {
            return false;
        }
        let by = (to - slide.at).map(|by| Pixels(by.0 / scale));
        for spot in &mut slide.spots {
            spot.origin = spot.origin + by;
        }
        let hitboxes = &mut self.rendered_frame.hitboxes[slide.hitboxes.clone()];
        for (hitbox, spot) in hitboxes.iter_mut().zip(&slide.spots) {
            hitbox.bounds.origin = hitbox.bounds.origin + by;
            hitbox.content_mask = ContentMask::new(*spot).intersect(&slide.clip);
        }
        for thing in things.iter_mut().filter(|thing| thing.slide == Some(ix)) {
            if let What::Kept(_, by) = &mut thing.what {
                *by = gone;
            }
        }
        slide.at = to;
        slide.asked = more;
        true
    }
}

impl Slide {
    /// As much of it as is painted: a screen more each way than can be seen.
    fn painted(&self) -> ContentMask<Pixels> {
        let mut bounds = self.clip.bounds;
        bounds.origin.x -= bounds.size.width;
        bounds.origin.y -= bounds.size.height;
        bounds.size = bounds.size.map(|side| side * 3.);
        ContentMask::new(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        self as skaera, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
        Render, ScrollDelta, ScrollWheelEvent, StatefulInteractiveElement as _, Styled as _,
        TestAppContext, VisualTestContext, canvas, div, fill, kept, point, rgb, size,
    };

    /// Rows in a scrolled area, a bar that follows it, and what of the
    /// scrolling it goes by itself.
    #[derive(Default)]
    struct Page {
        scroll: ScrollHandle,
        drawn: usize,
        asks: bool,
        asks_half: bool,
        plain: bool,
        lights: bool,
        within: bool,
        turns: bool,
        still: bool,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let mut half = 0;
            if self.asks {
                self.scroll.offset();
            }
            if self.asks_half {
                half = self
                    .scroll
                    .offset_as(|at| (f32::from(at.y) / 100.).round() as i32);
            }
            let (scroll, lights) = (self.scroll.clone(), self.lights);
            let turns = self.turns;
            let rows = kept("rows", half, move |_, _| {
                let row = move |ix: u32| {
                    let row = div().id(ix as usize).h(px(20.)).w_full().bg(rgb(ix));
                    if lights {
                        row.hover(|row| row.bg(rgb(0xffffff)))
                    } else {
                        row
                    }
                };
                let spinner = turns.then(|| {
                    let turn = |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                        window.paint_moving(move |shapes| {
                            shapes.paint_quad(fill(bounds, rgb(0x0000ff)));
                            true
                        });
                    };
                    canvas(|_, _, _| {}, turn).absolute().size(px(5.))
                });
                div()
                    .children(spinner)
                    .children((0..50).map(row))
                    .into_any_element()
            });
            let plain = self
                .plain
                .then(|| div().h(px(10.)).w_full().bg(rgb(0xff0000)));
            let bar = move |bounds: Bounds<Pixels>, window: &mut Window| {
                let follows = scroll.clone();
                window.follow_scroll(&follows, move |shapes| {
                    let top = bounds.top() - scroll.offset_now().y / 10.;
                    let thumb = Bounds::new(point(bounds.left(), top), size(px(5.), px(10.)));
                    shapes.paint_quad(fill(thumb, rgb(0x00ff00)));
                    false
                });
            };
            let content = div()
                .id("content")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(plain)
                .child(rows.fits().w_full().flex_none());
            let page = div().relative().size(px(100.)).child(content).child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| bar(bounds, window),
                )
                .absolute()
                .right_0()
                .top_0()
                .w(px(5.))
                .h_full(),
            );
            if self.still {
                let still = kept("still", (), move |_, _| page.into_any_element());
                return div().size(px(100.)).child(still.live_under_pointer().size_full()).into_any_element();
            }
            match self.within {
                true => div()
                    .id("round")
                    .size(px(100.))
                    .overflow_y_scroll()
                    .child(page)
                    .into_any_element(),
                false => page.into_any_element(),
            }
        }
    }

    fn wheel(cx: &mut VisualTestContext, by: f32) {
        cx.simulate_event(ScrollWheelEvent {
            position: point(px(50.), px(50.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
        cx.update(|window, cx| window.run_next_frame(cx));
        cx.run_until_parked();
    }

    /// What's shown, and how often the page was drawn for it.
    fn scrolled(
        cx: &mut TestAppContext,
        page: Page,
        steps: usize,
    ) -> (Vec<(Bounds<ScaledPixels>, Hsla)>, usize) {
        cx.disable_accessibility();
        let (page, cx) = cx.add_window_view(|_, _| page);
        wheel(cx, -7.);
        wheel(cx, -7.);
        let before = page.read_with(cx, |page, _| page.drawn);
        for _ in 0..steps {
            wheel(cx, -7.);
        }
        let drawn = page.read_with(cx, |page, _| page.drawn) - before;
        let mut shown = cx.update(|window, _| {
            let all = window.rendered_frame.scene.quads.iter();
            let seen = all.map(|quad| {
                (
                    quad.bounds.intersect(&quad.content_mask.bounds),
                    quad.background.solid,
                )
            });
            seen.filter(|(bounds, _)| !bounds.is_empty())
                .collect::<Vec<_>>()
        });
        shown.sort_by(|a, b| a.0.origin.y.0.total_cmp(&b.0.origin.y.0));
        (shown, drawn)
    }

    #[skaera::test]
    fn a_page_slides_as_it_would_be_drawn(cx: &mut TestAppContext) {
        let (slid, drawn) = scrolled(cx, Page::default(), 12);
        assert_eq!(drawn, 0);
        let (shown, drawn) = scrolled(
            cx,
            Page {
                asks: true,
                ..Page::default()
            },
            12,
        );
        assert_eq!(drawn, 12, "it asks where it is");
        assert_eq!(slid, shown);
        assert!(slid.len() >= 6, "{slid:?}");
    }

    #[skaera::test]
    fn it_is_drawn_when_something_depends_on_it(cx: &mut TestAppContext) {
        // 14 to 98 of the way: one half passed.
        let (_, drawn) = scrolled(
            cx,
            Page {
                asks_half: true,
                ..Page::default()
            },
            12,
        );
        assert_eq!(drawn, 1);
        // A screen further than was painted, once.
        let (slid, drawn) = scrolled(cx, Page::default(), 20);
        assert_eq!(drawn, 1);
        let asks = Page {
            asks: true,
            ..Page::default()
        };
        assert_eq!(slid, scrolled(cx, asks, 20).0);
    }

    /// A spinner in a list, say: what's past the edge comes all the same.
    #[skaera::test]
    fn one_with_something_moving_in_it_has_no_end_before_its_own(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let page = Page {
            turns: true,
            ..Page::default()
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        for step in 1..120 {
            wheel(cx, if step < 60 { -7. } else { 7. });
            let mut rows = cx.update(|window, _| {
                let scale = window.scale_factor();
                let quads = window.rendered_frame.scene.quads.iter();
                let shown = quads.map(|quad| quad.bounds.intersect(&quad.content_mask.bounds));
                shown
                    .filter(|quad| quad.size.height.0 > 0.)
                    .map(|quad| (quad.top().0 / scale, quad.bottom().0 / scale))
                    .collect::<Vec<_>>()
            });
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            // From the top to the foot, with no gap between.
            let foot = rows.iter().fold(0., |foot: f32, (top, bottom)| {
                assert!(*top <= foot + 0.01, "a gap from {foot} to {top} after {step}");
                foot.max(*bottom)
            });
            assert_eq!(foot, 100., "after {step}");
        }
        assert!(page.read_with(cx, |page, _| page.drawn) < 24);
    }

    /// As a list in a dialog is, which scrolls itself when it's too tall.
    #[skaera::test]
    fn one_in_another_that_all_shows_slides(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let mut now = crate::clock::now();
        crate::clock::freeze_clock(Some(now));
        let (page, cx) = cx.add_window_view(|_, _| Page {
            within: true,
            ..Page::default()
        });
        let mut before = 0;
        for notch in 0..2 {
            cx.simulate_event(ScrollWheelEvent {
                position: point(px(50.), px(50.)),
                delta: ScrollDelta::Lines(point(0., -1.)),
                ..Default::default()
            });
            for _ in 0..40 {
                now += std::time::Duration::from_millis(8);
                crate::clock::freeze_clock(Some(now));
                cx.update(|window, cx| window.run_next_frame(cx));
                cx.run_until_parked();
            }
            if notch == 0 {
                before = page.read_with(cx, |page, _| page.drawn);
            }
        }
        let (drawn, at) = page.read_with(cx, |page, _| {
            (page.drawn - before, page.scroll.offset_now().y)
        });
        crate::clock::freeze_clock(None);
        assert!(at < px(-20.), "{at:?}");
        assert!(drawn <= 1, "drawn {drawn} times");
    }

    /// A list nobody follows with a handle, drawn past its foot.
    #[skaera::test]
    fn a_list_with_no_handle_is_pulled_past_its_foot(cx: &mut TestAppContext) {
        struct List;
        impl Render for List {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let row = |at: usize| div().h(px(20.)).w_full().bg(rgb(at as u32 + 1));
                let rows = move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
                    range.map(row).collect()
                };
                div()
                    .size(px(100.))
                    .child(crate::uniform_list("rows", 10, rows).size_full())
            }
        }
        cx.disable_accessibility();
        crate::clock::freeze_clock(Some(crate::clock::now()));
        let (_, cx) = cx.add_window_view(|_, _| List);
        let foot = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let quads = window.rendered_frame.scene.quads.iter();
                let ends = quads.map(|quad| quad.bounds.bottom().0 / window.scale_factor());
                ends.fold(0., f32::max)
            })
        };
        // To its foot, 100 down, then further.
        wheel(cx, -100.);
        assert_eq!(foot(cx), 100.);
        wheel(cx, -40.);
        let pulled = foot(cx);
        crate::clock::freeze_clock(None);
        assert!(pulled < 99., "{pulled}");
    }

    /// A list of 200 rows, drawn as it's scrolled down by `steps` and then up
    /// by as many: what's seen after each, and how often it was drawn.
    fn listed(cx: &mut TestAppContext, asks: bool, steps: usize) -> (Vec<Vec<(i32, Hsla)>>, usize) {
        struct List {
            scroll: crate::UniformListScrollHandle,
            drawn: usize,
            asks: bool,
        }
        impl Render for List {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.drawn += 1;
                if self.asks {
                    self.scroll.0.borrow().base_handle.offset();
                }
                let row = |at: usize| div().h(px(20.)).w_full().bg(rgb(at as u32 + 1));
                let rows = move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
                    range.map(row).collect()
                };
                let list = crate::uniform_list("rows", 200, rows).track_scroll(self.scroll.clone());
                div().size(px(100.)).child(list.size_full())
            }
        }
        cx.disable_accessibility();
        let (page, cx) = cx.add_window_view(|_, _| List {
            scroll: Default::default(),
            drawn: 0,
            asks,
        });
        let mut seen = Vec::new();
        for step in 0..steps * 2 {
            wheel(cx, if step < steps { -7. } else { 7. });
            let mut rows = cx.update(|window, _| {
                let quads = window.rendered_frame.scene.quads.iter();
                let rows = quads.filter_map(|quad| {
                    let shown = quad.bounds.intersect(&quad.content_mask.bounds);
                    let top = quad.bounds.top().0.round() as i32;
                    (!shown.is_empty()).then_some((top, quad.background.solid))
                });
                rows.collect::<Vec<_>>()
            });
            rows.sort_by_key(|row| row.0);
            seen.push(rows);
        }
        (seen, page.read_with(cx, |page, _| page.drawn))
    }

    #[skaera::test]
    fn a_long_list_slides_as_it_would_be_drawn(cx: &mut TestAppContext) {
        let (slid, drawn) = listed(cx, false, 60);
        let (shown, every) = listed(cx, true, 60);
        // Always full of rows, and the same ones.
        assert!(slid.iter().all(|rows| rows.len() >= 5), "{slid:?}");
        for (step, (slid, shown)) in slid.iter().zip(&shown).enumerate() {
            assert_eq!(slid, shown, "step {step}");
        }
        // 840 there and back, half its height of 100 at a time.
        assert!(every >= 120, "{every}");
        assert!(drawn <= 24, "drawn {drawn} times");
    }

    #[skaera::test]
    fn what_was_scrolled_past_comes_back(cx: &mut TestAppContext) {
        let page = Page {
            plain: true,
            ..Page::default()
        };
        let (page, cx) = {
            cx.disable_accessibility();
            cx.add_window_view(|_, _| page)
        };
        for by in [-7., -7., -7., 7., 7., 7.] {
            wheel(cx, by);
        }
        assert!(page.read_with(cx, |page, _| page.drawn) <= 3);
        let red = cx.update(|window, _| {
            let red = Hsla::from(rgb(0xff0000));
            let quads = window.rendered_frame.scene.quads.iter();
            quads.filter(|quad| quad.background.solid == red).count()
        });
        assert_eq!(red, 1);
    }

    #[skaera::test]
    fn what_the_pointer_comes_over_lights_once_it_stops(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let page = Page {
            lights: true,
            ..Page::default()
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        // How far down the window the lit row is, and how often it was drawn.
        let seen = |cx: &mut VisualTestContext| {
            let top = cx.update(|window, _| {
                let mut quads = window.rendered_frame.scene.quads.iter();
                let lit = quads.find(|quad| quad.background.solid.l > 0.99);
                lit.map(|quad| (quad.bounds.origin.y.0 / window.scale_factor()).round())
            });
            (top, page.read_with(cx, |page, _| page.drawn))
        };
        wheel(cx, -7.);
        // The pointer is 50 down: over the row from 40 to 60.
        let (top, drawn) = seen(cx);
        assert_eq!(top, Some(33.));
        // It's over others as they go by, and the lit one goes on.
        wheel(cx, -21.);
        assert_eq!(seen(cx), (Some(12.), drawn));
        wheel(cx, -28.);
        assert_eq!(seen(cx), (Some(-16.), drawn));
        // 56 scrolled: in the row from 100 to 120.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(seen(cx).0, Some(44.));
    }

    #[skaera::test]
    fn nothing_new_lights_while_its_pulled_past_its_end(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let mut now = crate::clock::now();
        crate::clock::freeze_clock(Some(now));
        let page = Page {
            lights: true,
            ..Page::default()
        };
        let (_, cx) = cx.add_window_view(|_, _| page);
        // How far down the window the lit row is.
        let lit = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let quads = &window.rendered_frame.scene.quads;
                let lit = quads.iter().find(|quad| quad.background.solid.l > 0.99);
                lit.map(|quad| (quad.bounds.origin.y.0 / window.scale_factor()).round())
            })
        };
        let wait = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(std::time::Duration::from_millis(500));
            cx.run_until_parked();
        };
        // Near the top of the row from 40 to 60.
        let pointer = point(px(50.), px(42.));
        let scroll = |cx: &mut VisualTestContext, by: f32, touch_phase| {
            cx.simulate_event(ScrollWheelEvent {
                position: pointer,
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                touch_phase,
                ..Default::default()
            });
            cx.update(|window, cx| window.run_next_frame(cx));
            cx.run_until_parked();
        };
        cx.simulate_mouse_move(pointer, None, crate::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(lit(cx), Some(40.));
        for _ in 0..12 {
            scroll(cx, 20., crate::TouchPhase::Moved);
        }
        // Held there, the row before it is under the pointer, and the window
        // drawn for something else.
        wait(cx);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let held = lit(cx);
        scroll(cx, 0., crate::TouchPhase::Ended);
        for _ in 0..200 {
            now += std::time::Duration::from_millis(8);
            crate::clock::freeze_clock(Some(now));
            cx.update(|window, cx| window.run_next_frame(cx));
            cx.run_until_parked();
        }
        wait(cx);
        let home = lit(cx);
        crate::clock::freeze_clock(None);
        assert_eq!((held, home), (Some(54.), Some(40.)));
    }

    /// Flung to its top and then pulled down by a finger, frame by frame: where it is
    /// each time.
    fn pulled_at_the_top(cx: &mut TestAppContext, still: bool) -> Vec<Option<f32>> {
        use crate::platform::touch::{Gesture, give};
        cx.disable_accessibility();
        let mut now = crate::clock::now();
        crate::clock::freeze_clock(Some(now));
        let page = Page {
            still,
            ..Page::default()
        };
        let (_, cx) = cx.add_window_view(|_, _| page);
        let position = point(px(50.), px(50.));
        let started = |cx: &mut VisualTestContext| {
            cx.simulate_event(ScrollWheelEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(0.))),
                touch_phase: crate::TouchPhase::Started,
                ..Default::default()
            })
        };
        let act = |cx: &mut VisualTestContext, gesture| {
            let cx = RefCell::new(cx);
            give(gesture, Default::default(), |input| {
                cx.borrow_mut().update(|window, cx| window.dispatch_event(input, cx))
            });
        };
        let by = |by: f32| Gesture::Scroll {
            position,
            delta: point(px(0.), px(by)),
        };
        let mut seen = Vec::new();
        let mut frame = |cx: &mut VisualTestContext| {
            now += std::time::Duration::from_millis(16);
            crate::clock::freeze_clock(Some(now));
            cx.executor().advance_clock(std::time::Duration::from_millis(16));
            cx.update(|window, cx| window.run_next_frame(cx));
            cx.run_until_parked();
            seen.push(cx.update(|window, _| {
                let quads = window.rendered_frame.scene.quads.iter();
                let first = quads.filter(|quad| quad.background.solid == Hsla::from(rgb(0)));
                let tops = first.map(|quad| quad.bounds.top().0 / window.scale_factor());
                tops.reduce(f32::min)
            }));
        };
        started(cx);
        for (count, distance) in [(8, -8.), (3, 12.)] {
            for _ in 0..count {
                act(cx, by(distance));
                frame(cx);
            }
        }
        act(cx, Gesture::Lift { position });
        for _ in 0..40 {
            frame(cx);
        }
        started(cx);
        act(cx, Gesture::Touch { position });
        for _ in 0..4 {
            frame(cx);
        }
        act(cx, Gesture::Rest { position });
        for _ in 0..10 {
            act(cx, by(6.));
            frame(cx);
        }
        act(cx, Gesture::Lift { position });
        for _ in 0..6 {
            frame(cx);
        }
        crate::clock::freeze_clock(None);
        seen
    }

    #[skaera::test]
    fn a_pull_at_the_top_is_seen_as_it_goes(cx: &mut TestAppContext) {
        let plain = pulled_at_the_top(cx, false);
        assert_eq!(plain, pulled_at_the_top(cx, true));
        // From where it lies at its top: a little further each frame, less and less.
        let pulled: Vec<f32> = plain[55..65].iter().flatten().copied().collect();
        assert_eq!(pulled.len(), 10);
        assert!(pulled.is_sorted() && pulled[0] < 4. && pulled[9] > 8., "{pulled:?}");
    }
}
