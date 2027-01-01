//! The overlay scrollbar a [`crate::ScrolledWindow`] lays over its content: it
//! takes no room.
//!
//! A hairline of a thumb slides in from the edge while its area scrolls, and
//! goes after a moment's stillness. Under the pointer, or while dragged, it
//! springs a little wider; when the pointer leaves, it lingers before it goes.
//! Where the content is pulled past its end, the thumb squashes against its
//! own and comes back with it.
//! Dragging the thumb scrolls; a press on the track glides the thumb to where
//! it was made, and drags on from there while the button is down. Nothing
//! shows when everything fits. With animations off, it comes, widens and goes
//! at once.
//!
//! A finger put down on the thumb while it shows drags it, and one held near it takes
//! hold of it too. Until then the finger is what's beneath's: it taps that, or
//! scrolls the area. For a finger the thumb shows for longer, to be reached.
//!
//! Merged from Cubby's `scrollbar.rs` and Jellyfiche's `scrollbar.rs` and
//! `SmoothScroll::scrollbar`. What it scrolls is anything [`Scrolled`]:
//! a Skaera scroll area (a [`ScrollHandle`]), or something scrolled
//! elsewhere that reports where it is (Cubby's store page, scrolled in
//! Chromium), whose thumb glides to each report.
//!
//! The scrollbar is drawn, not spoken: screen readers scroll the area
//! itself, and the keyboard scrolls by moving through what's in it.

use crate::motion::{self, Fade, Glide, Spring};
use crate::navigation::floating;
use crate::style::{Style, radius};
use skaera::prelude::*;
use skaera::{
    BorderStyle, Bounds, DispatchPhase, Div, Haptic, Hitbox, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, ScrollHandle, ScrollWheelEvent,
    SharedString, Stateful, TouchHold, TouchHoldEvent, TouchPhase, canvas, div, point, px, quad,
    size, transparent_black,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long the bar shows after scrolling, before it fades.
pub const ACTIVE: Duration = Duration::from_millis(800);
/// How long it stays after the pointer leaves it.
pub const LINGER: Duration = Duration::from_millis(1500);
/// The thumb's opacity (of the text colour) while scrolling, and while
/// pointed at or dragged.
pub const ACTIVE_OPACITY: f32 = 0.28;
pub const HOVER_OPACITY: f32 = 0.5;
/// The thumb while it's thin: 3 points wide, 3 in from the area's edge.
pub const THIN: f32 = 3.;
pub const THIN_INSET: f32 = 3.;
/// The thumb under the pointer: 5 points wide, as far in from the edge as
/// the thin one.
pub const WIDE: f32 = 5.;
pub const WIDE_INSET: f32 = THIN_INSET;
/// How far it slides in from the edge as it shows: from just past it.
const SLIDE: f32 = THIN + THIN_INSET;
/// The strip along the edge that takes the pointer: easy to catch, however
/// thin the thumb (wider, it covered the edge of Jellyfiche's tiles).
pub const HIT_WIDTH: f32 = 12.;
/// How far in from the edge a finger held still takes hold of the thumb, and the
/// least it can be along it.
pub const TOUCH_WIDTH: f32 = 44.;
/// How far in from the edge a finger has the thumb as it lands: nearer than one that
/// scrolls the page goes down.
const TOUCH_AT_ONCE: f32 = 32.;
const TOUCH_LENGTH: f32 = 56.;
/// Content that moved this lately is still moving, to a finger put down.
const MOVING: Duration = Duration::from_millis(60);
/// The track stops this far short of the area's top and bottom: where a
/// window's corner starts to curve, so scrolled to the end, the thumb's round
/// foot sits the same distance in from the corner as from the edge.
pub const TRACK_INSET: f32 = radius::SURFACE - WIDE / 2.;
/// The shortest the thumb gets, and squashed against its end.
pub const MIN_THUMB: f32 = 40.;
const SQUASHED: f32 = 12.;

/// Where the thumb is and how long, for an area `viewport` points tall that
/// scrolls `range` points, at `offset` (0 at the top, negative scrolled).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// The thumb's length.
    pub thumb: f32,
    /// How far the thumb travels, top to bottom.
    pub travel: f32,
    /// The thumb's top, down the track.
    pub top: f32,
    /// How far the area scrolls.
    pub range: f32,
}

impl Geometry {
    /// The thumb for an area `viewport` tall that scrolls `range`, at
    /// `offset`; `None` when everything fits (or there's no room for a
    /// track).
    pub fn new(viewport: f32, range: f32, offset: f32) -> Option<Geometry> {
        Geometry::clear_of(0., viewport, range, offset)
    }

    /// The same, on a track that ends `foot` points short of the area's.
    fn clear_of(foot: f32, viewport: f32, range: f32, offset: f32) -> Option<Geometry> {
        Self::inset(TRACK_INSET, foot, viewport, range, offset)
    }

    fn inset(start: f32, foot: f32, viewport: f32, range: f32, offset: f32) -> Option<Geometry> {
        let track = (viewport - start - TRACK_INSET - foot).max(0.);
        if range <= 0.5 || track <= 1. || !range.is_finite() {
            return None;
        }
        let thumb = (track * viewport / (viewport + range))
            .max(MIN_THUMB)
            .min(track);
        let travel = track - thumb;
        if travel <= 0. {
            return None;
        }
        Some(Geometry {
            thumb,
            travel,
            top: (-offset / range).clamp(0., 1.) * travel,
            range,
        })
    }

    /// The thumb's top and length with the content drawn `stretch` past its
    /// end (positive past the start): shorter by as much, against the end
    /// it's at.
    fn squashed(self, stretch: f32) -> (f32, f32) {
        let thumb = (self.thumb - stretch.abs()).max(SQUASHED.min(self.thumb));
        let top = if stretch < 0. {
            self.top + self.thumb - thumb
        } else {
            self.top
        };
        (top, thumb)
    }

    /// The offset after dragging the thumb `delta` points from where it
    /// was at offset `start`.
    pub fn dragged_offset(self, start: f32, delta: f32) -> f32 {
        (start - delta * self.range / self.travel).clamp(-self.range, 0.)
    }

    /// The offset that puts the thumb's middle where the track was pressed,
    /// `y` down it: a press goes where it's made, not a page toward it.
    pub fn offset_at(self, y: f32) -> f32 {
        let top = (y - self.thumb / 2.).clamp(0., self.travel);
        -(top / self.travel) * self.range
    }

    /// Whether a finger `y` down the track is on the thumb, or near enough.
    fn in_reach(self, y: f32) -> bool {
        let spare = (TOUCH_LENGTH - self.thumb).max(16.) / 2.;
        (self.top - spare..=self.top + self.thumb + spare).contains(&y)
    }
}

/// How fast to scroll, in points a second, while the pointer is at `y`
/// near or past the `top` or `bottom` of an area: a rubber band or a drag
/// held at its edge scrolls it. Slow just inside the edge, quickening over
/// 300 points beyond it, never faster than 3600; positive scrolls up.
/// From Jellyfiche's `selection_velocity`.
pub fn autoscroll_speed(y: f32, top: f32, bottom: f32) -> f32 {
    if !y.is_finite() || bottom <= top {
        return 0.;
    }
    let edge = 24_f32.min((bottom - top) / 2.);
    let (depth, direction) = if y < top + edge {
        (top + edge - y, 1.)
    } else if y > bottom - edge {
        (y - bottom + edge, -1.)
    } else {
        return 0.;
    };
    let speed = if depth <= edge {
        let t = depth / edge;
        600. * t * t * (3. - 2. * t)
    } else {
        (600. + (depth - edge) * 10.).min(3600.)
    };
    direction * speed
}

/// Something that scrolls: a Skaera scroll area, or something scrolled
/// elsewhere that reports where it is. Offsets are as Skaera's: 0 at the
/// top, negative scrolled down.
pub trait Scrolled: Clone + 'static {
    /// The area's top, in the window.
    fn top(&self) -> f32;
    /// How tall the area is.
    fn viewport(&self) -> f32;
    /// How far it can scroll.
    fn range(&self) -> f32;
    /// How far it has.
    fn offset(&self) -> f32;
    /// Scrolls it there at once.
    fn set_offset(&self, offset: f32);
    /// Stops it where it is, if it's scrolling on by itself.
    fn halt(&self) {}
    /// How far past its end it's drawn, bouncing there: positive past the
    /// top.
    fn stretch(&self) -> f32 {
        0.
    }
    /// What scrolls it, where that slides by itself: the bar goes with it
    /// ([`skaera::Window::follow_scroll`]).
    fn handle(&self) -> Option<ScrollHandle> {
        None
    }
    /// Whether its offset comes in reports, late and sometimes in steps
    /// (Cubby's store page, scrolled in Chromium): the thumb glides to
    /// each.
    fn reported(&self) -> bool {
        false
    }
}

impl Scrolled for ScrollHandle {
    fn top(&self) -> f32 {
        f32::from(self.bounds().top())
    }
    fn viewport(&self) -> f32 {
        f32::from(self.bounds().size.height)
    }
    fn range(&self) -> f32 {
        f32::from(self.max_offset().height)
    }
    fn offset(&self) -> f32 {
        f32::from(self.offset_now().y)
    }
    fn set_offset(&self, offset: f32) {
        let at = self.offset_now();
        ScrollHandle::set_offset(self, point(at.x, px(offset)));
    }
    fn halt(&self) {
        self.glide_to(self.offset_now());
    }
    fn stretch(&self) -> f32 {
        f32::from(ScrollHandle::stretch(self).y)
    }
    fn handle(&self) -> Option<ScrollHandle> {
        Some(self.clone())
    }
}

impl Scrolled for skaera::UniformListScrollHandle {
    fn top(&self) -> f32 {
        self.0.borrow().base_handle.top()
    }
    fn viewport(&self) -> f32 {
        self.0.borrow().base_handle.viewport()
    }
    fn range(&self) -> f32 {
        Scrolled::range(&self.0.borrow().base_handle)
    }
    fn offset(&self) -> f32 {
        Scrolled::offset(&self.0.borrow().base_handle)
    }
    fn set_offset(&self, offset: f32) {
        Scrolled::set_offset(&self.0.borrow().base_handle, offset)
    }
    fn halt(&self) {
        self.0.borrow().base_handle.halt()
    }
    fn stretch(&self) -> f32 {
        Scrolled::stretch(&self.0.borrow().base_handle)
    }
    fn handle(&self) -> Option<ScrollHandle> {
        Some(self.0.borrow().base_handle.clone())
    }
}

/// A finger that went down on the thumb.
#[derive(Clone, Copy, Debug)]
struct Finger {
    /// It stopped what was still moving, so it isn't a tap.
    stopped: bool,
    /// It has stayed long enough to have hold of the thumb.
    holds: bool,
    /// It has set off with it, but not yet moved it.
    sets_off: bool,
    /// It landed right on it, and needn't wait.
    at_once: bool,
}

/// A bar's state between frames.
struct Bar {
    start: f32,
    /// How much of the area's foot the track stops short of, above a
    /// floating bar: as it's laid out, or as the area's view says.
    foot: f32,
    foot_said: f32,
    /// How strongly the thumb shows, 0 to its opacity.
    fade: Fade,
    /// How wide it is: 0 thin, 1 wide, never past either.
    width: Glide,
    /// The offset last drawn, to notice scrolling: none before the first
    /// draw, when where the area starts (a folder put back where it was
    /// scrolled to) isn't scrolling, and showed the bar for nothing.
    offset: Option<f32>,
    active_until: Option<Instant>,
    hovered: bool,
    /// Pointer and offset at the drag origin, advanced together on direct touch pulls.
    drag: Option<(f32, f32)>,
    finger: Option<Finger>,
    /// Whether a finger is down on a touchscreen, and whether one scrolled it last.
    touching: bool,
    by_finger: bool,
    /// When the area was last seen to scroll.
    moved: Option<Instant>,
    /// While dragged, Escape lets go of the thumb, where it is: the
    /// keystroke's taken before the focused element's keys (the bar isn't
    /// on the focus's way), and given up once the drag ends.
    escape: Option<skaera::Subscription>,
    /// A press on the track, gliding there: from, to, and when.
    glide: Option<(f32, f32, Instant)>,
    /// How far the area scrolls, as the thumb shows it: when the content
    /// grows or shrinks under it (a page loading more as it's scrolled),
    /// the thumb glides to its new length and place instead of jumping,
    /// while still following the scrolling itself at once.
    range: Option<Fade>,
    /// Where the thumb shows the area scrolled to, and when, for an area
    /// whose offset comes in reports ([`Scrolled::reported`]).
    shown_offset: Option<(f32, Instant)>,
    /// A timer to draw again when the bar's wait to fade is over: while it
    /// only waits, nothing moves, so it asks for no frames.
    wake: Option<skaera::Task<()>>,
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            start: TRACK_INSET,
            foot: 0.,
            foot_said: 0.,
            fade: Fade::new(motion::QUICK, 0.),
            width: Glide::on(0., Spring::settle(42.)),
            offset: None,
            active_until: None,
            hovered: false,
            drag: None,
            finger: None,
            touching: false,
            by_finger: false,
            moved: None,
            escape: None,
            glide: None,
            range: None,
            shown_offset: None,
            wake: None,
        }
    }
}

impl Bar {
    /// Where the thumb is, on a track clear of a floating bar.
    fn geometry(&self, scrolled: &impl Scrolled, range: f32, offset: f32) -> Option<Geometry> {
        Geometry::inset(self.start, self.foot.max(self.foot_said), scrolled.viewport(), range, offset)
    }

    /// Shows for a while if the area was scrolled since it was last drawn.
    fn notice(&mut self, scrolled: &impl Scrolled, now: Instant) {
        let reported = scrolled.offset();
        let last = *self.offset.get_or_insert(reported);
        // Pulled past its end, it shows, though the offset stays where it is.
        if (last - reported).abs() > 0.01 || scrolled.stretch() != 0. {
            self.offset = Some(reported);
            self.active_until = Some(now + if self.by_finger { LINGER } else { ACTIVE });
            self.moved = Some(now);
        }
    }

    /// Whether a finger has hold of the thumb.
    fn is_held(&self) -> bool {
        self.finger.is_some_and(|finger| finger.holds)
    }

    /// Whether it's wide: under the pointer, dragged, or held by a finger.
    fn is_wide(&self) -> bool {
        self.hovered || self.drag.is_some() || self.finger.is_some_and(|f| f.at_once || f.holds)
    }

    /// The finger went. What it had hold of lingers before it fades.
    fn let_go(&mut self) {
        if self.finger.take().is_some_and(|finger| finger.holds) {
            self.drag = None;
            self.active_until = Some(motion::now() + LINGER);
        }
    }

    /// Heads for how it should show now.
    fn show(&mut self, now: Instant, animate: bool) {
        let wide = self.is_wide();
        let active = self.active_until.is_some_and(|until| until > now);
        let target = match (wide, active) {
            (true, _) => HOVER_OPACITY,
            (_, true) => ACTIVE_OPACITY,
            _ => 0.,
        };
        self.fade.head_for(target, animate);
        let grabbed = self.finger.is_some_and(|f| f.at_once || f.holds);
        self.widen(wide, grabbed, animate);
    }

    fn widen(&mut self, wide: bool, grabbed: bool, animate: bool) {
        let target = if wide { 1. } else { 0. };
        if animate && self.width.target() != target {
            // Show most of the extra width on contact. On reversal discard
            // the old velocity so even a very short grab can't overshoot.
            let (width, _) = self.width.sample(motion::now());
            let start = if grabbed { width.max(0.75) } else { width };
            // head_for samples the old target. Retarget before setting the
            // grab width so that sample cannot pull it back towards zero.
            self.width.head_for(target, true);
            self.width.carry(start, 0.);
        } else {
            self.width.head_for(target, animate);
        }
    }

    /// The range to draw the thumb with: `now`, eased to from the last,
    /// unless either is nothing (a new page, or nothing to scroll), which
    /// shows at once. Whether it's still moving.
    fn shown_range(&mut self, now: f32, animate: bool) -> (f32, bool) {
        match &mut self.range {
            Some(fade) if now > 0.5 && fade.sample().0 > 0.5 => {
                fade.head_for(now, animate);
                fade.sample()
            }
            _ => {
                self.range = Some(Fade::new(motion::MOVE, now));
                (now, false)
            }
        }
    }

    /// The offset to draw the thumb at: `now`, or for a `reported` one
    /// heading there quickly from where it was drawn, so a report that
    /// comes late and far on glides instead of jumping. A drag, or a jump of
    /// pages (a new page, the track pressed), shows at once. Whether it's
    /// still moving.
    fn shown_offset(
        &mut self,
        now: f32,
        reported: bool,
        viewport: f32,
        at: Instant,
    ) -> (f32, bool) {
        /// How quickly the thumb closes the gap: most of it in this long.
        const CATCH_UP: f32 = 0.045;
        let shown = self
            .shown_offset
            .filter(|_| reported && self.drag.is_none() && self.glide.is_none());
        let Some((shown, last)) = shown else {
            self.shown_offset = Some((now, at));
            return (now, false);
        };
        let gap = now - shown;
        if gap.abs() < 0.5 || gap.abs() > viewport * 4. {
            self.shown_offset = Some((now, at));
            return (now, false);
        }
        let elapsed = at.saturating_duration_since(last).as_secs_f32();
        let next = shown + gap * (1. - (-elapsed / CATCH_UP).exp());
        self.shown_offset = Some((next, at));
        (next, true)
    }
}

/// One scroll area's overlay scrollbar, kept by the view (cloning it shares
/// it). A [`crate::ScrolledWindow`] draws one; an app drawing its own scroll
/// area lays [`ScrollBar::overlay`] over it.
#[derive(Clone, Default)]
pub struct ScrollBar(Rc<RefCell<Bar>>);

impl ScrollBar {
    /// Shows the bar for a while, as scrolling does: for an area scrolled
    /// by something the bar doesn't see.
    pub fn flash(&self) {
        self.0.borrow_mut().active_until = Some(motion::now() + ACTIVE);
    }

    /// How strongly the thumb shows (0 hidden), for tests.
    pub fn opacity(&self) -> f32 {
        self.0.borrow().fade.sample().0
    }

    /// Whether the thumb is wide (under the pointer, dragged or held by a
    /// finger), for tests.
    pub fn is_wide(&self) -> bool {
        self.0.borrow().is_wide()
    }

    /// How much of the area's foot the track stops short of.
    #[cfg(test)]
    pub(crate) fn foot(&self) -> f32 {
        let bar = self.0.borrow();
        bar.foot.max(bar.foot_said)
    }

    /// Whether the thumb is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.0.borrow().drag.is_some()
    }

    /// Align the top with the first item below a header. The bottom still
    /// clears the rounded window corner and any floating controls.
    pub fn set_track_start(&self, inset: f32) {
        self.0.borrow_mut().start = inset.clamp(0., TRACK_INSET);
    }

    /// Keeps the track clear of a floating bar the page leaves `room` for itself.
    pub(crate) fn leave(&self, room: f32) {
        self.0.borrow_mut().foot_said = floating::bar_reach_with(room);
    }

    /// The bar for the area `scrolled` scrolls, to lay over the right edge
    /// of a `relative` container holding it; an empty element when everything
    /// fits.
    /// `selector` is its element id and debug selector. It's an element of
    /// its own, to be moved (`.right(..)`) where the app wants it.
    pub fn overlay(
        &self,
        scrolled: impl Scrolled,
        selector: impl Into<SharedString>,
        style: &Style,
    ) -> Option<Stateful<Div>> {
        let selector: SharedString = selector.into();
        let Some(geometry) =
            self.0.borrow().geometry(&scrolled, scrolled.range(), scrolled.offset())
        else {
            // As the area was last laid out, everything fits. Laid out now
            // it may not (it's new, or grew shorter): then the bar comes
            // with the next frame, not whenever something else draws one.
            let bar = self.0.clone();
            return Some(div().id(selector).absolute().child(Foot(bar.clone())).child(canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (range, offset) = (scrolled.range(), scrolled.offset());
                    if bar.borrow().geometry(&scrolled, range, offset).is_some() {
                        motion::next_frame(window);
                    }
                },
            )));
        };
        let (hover, press, paint) = (self.0.clone(), self.0.clone(), self.0.clone());
        let reach = self.0.clone();
        let start = self.0.borrow().start;
        let (pager, painted) = (scrolled.clone(), scrolled);
        let ink = style.text;
        let debug = selector.clone();
        Some(
            div()
                .id(selector)
                .debug_selector(move || debug.to_string())
                .absolute()
                .right_0()
                .top(px(start))
                .bottom(px(TRACK_INSET))
                .w(px(HIT_WIDTH))
                .on_hover(move |inside: &bool, window, _| {
                    let mut bar = hover.borrow_mut();
                    bar.hovered = *inside;
                    // Left, it lingers before it fades.
                    if !inside {
                        bar.active_until = Some(motion::now() + LINGER);
                    }
                    window.refresh();
                })
                .on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let top = pager.top() + start;
                        let y = f32::from(event.position.y) - top;
                        let offset = pager.offset();
                        let let_go = press.clone();
                        let escape = cx.intercept_keystrokes(move |event, window, cx| {
                            let key = &event.keystroke;
                            if key.key == "escape"
                                && !key.modifiers.modified()
                                && let_go.borrow_mut().drag.take().is_some()
                            {
                                cx.stop_propagation();
                                window.refresh();
                            }
                        });
                        let mut bar = press.borrow_mut();
                        bar.escape = Some(escape);
                        if y >= geometry.top && y <= geometry.top + geometry.thumb {
                            bar.drag = Some((f32::from(event.position.y), offset));
                        } else {
                            // The thumb glides to where the track was
                            // pressed, and drags on from there while the
                            // button's down.
                            let to = geometry.offset_at(y);
                            if motion::animate(cx) {
                                bar.glide = Some((offset, to, motion::now()));
                            } else {
                                pager.set_offset(to);
                            }
                            bar.drag = Some((f32::from(event.position.y), to));
                        }
                        window.refresh();
                    },
                )
                .child(Foot(self.0.clone()))
                .child(
                    canvas(
                        move |bounds, window, _| {
                            // Held, it has the finger wherever that goes: nothing
                            // lights, opens or is picked up beneath it.
                            if reach.borrow().is_held() {
                                let whole = Bounds::new(Default::default(), window.viewport_size());
                                return window.insert_hitbox(whole, HitboxBehavior::BlockMouse);
                            }
                            let mut area = bounds;
                            area.origin.x = bounds.right() - px(TOUCH_WIDTH);
                            area.size.width = px(TOUCH_WIDTH);
                            window.insert_hitbox(area, HitboxBehavior::Normal)
                        },
                        move |bounds, reach, window, cx| {
                            follow_finger(&paint, &painted, reach, window);
                            paint_bar(&paint, &painted, geometry, bounds, ink, window, cx)
                        },
                    )
                    .size_full(),
                ),
        )
    }
}

/// Notes the floating bar's reach, which is known once it's laid out.
#[derive(IntoElement)]
struct Foot(Rc<RefCell<Bar>>);

impl RenderOnce for Foot {
    fn render(self, _: &mut skaera::Window, _: &mut skaera::App) -> impl IntoElement {
        self.0.borrow_mut().foot = floating::bar_reach();
        div()
    }
}

/// Follows a finger put down within `reach` of the thumb: held there, it takes
/// hold of it.
fn follow_finger<S: Scrolled>(
    state: &Rc<RefCell<Bar>>,
    scrolled: &S,
    reach: Hitbox,
    window: &mut skaera::Window,
) {
    // Only a touchscreen says a scroll has started: a finger went down.
    let (bar, area) = (state.clone(), scrolled.clone());
    window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
        let mut bar = bar.borrow_mut();
        match event.touch_phase {
            TouchPhase::Started => bar.touching = true,
            TouchPhase::Ended => bar.touching = false,
            _ => bar.by_finger = bar.touching,
        }
        if event.touch_phase != TouchPhase::Started {
            // It scrolls what's beneath.
            if !bar.is_held() {
                bar.finger = None;
            }
            return;
        }
        if phase == DispatchPhase::Capture {
            let y = f32::from(event.position.y) - area.top() - bar.start;
            let on_it = bar.fade.sample().0 > 0.
                && reach.is_hovered(window)
                && bar
                    .geometry(&area, area.range(), area.offset())
                    .is_some_and(|geometry| geometry.in_reach(y));
            let now = motion::now();
            let moving = |at: Instant| now.saturating_duration_since(at) < MOVING;
            // One that stops the page may be about to scroll it on.
            let stopped = bar.moved.is_some_and(moving);
            let edge = reach.bounds.right() - event.position.x;
            let at_once = on_it && edge <= px(TOUCH_AT_ONCE);
            bar.finger = on_it.then_some(Finger {
                stopped,
                holds: false,
                sets_off: false,
                at_once,
            });
            if at_once {
                bar.show(now, motion::animate(cx));
                window.take_finger();
                window.refresh();
            }
        } else if bar.finger.is_some_and(|finger| finger.stopped) {
            // Stopped here, and not by the area, whose finger could do no more.
            cx.stop_propagation();
            bar.glide = None;
            area.halt();
            window.refresh();
        }
    });
    let bar = state.clone();
    window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
        let mut bar = bar.borrow_mut();
        let Some(finger) = bar.finger.as_mut().filter(|_| phase == DispatchPhase::Capture) else {
            return;
        };
        match event.phase {
            // One lift when the finger rests or pulls. A later hold or the
            // intercepted context click must not play another one.
            TouchHold::Rested if !finger.holds => {
                // The outer reach leaves a quick swipe to the page. Once
                // stationary, claim it and widen together with the lift.
                finger.holds = true;
                bar.show(motion::now(), motion::animate(cx));
                window.haptic_of(Haptic::Lift, 0.6);
            }
            TouchHold::Held if !finger.holds => {
                finger.holds = true;
                bar.show(motion::now(), motion::animate(cx));
            }
            TouchHold::Pulled => {
                if !finger.holds {
                    window.haptic_of(Haptic::Lift, 0.6);
                }
                (finger.holds, finger.sets_off) = (true, true);
            }
            TouchHold::Opened => {}
            _ => return cx.stop_propagation(),
        }
        window.prevent_default();
        cx.stop_propagation();
        window.refresh();
    });
    let (bar, area) = (state.clone(), scrolled.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let mut bar = bar.borrow_mut();
        let Some(finger) = bar.finger.filter(|_| phase == DispatchPhase::Capture) else {
            return;
        };
        if finger.sets_off && event.button == MouseButton::Left {
            bar.drag = Some((f32::from(event.position.y), area.offset()));
        }
        // Neither a tap nor a menu for what's beneath.
        if finger.holds || finger.stopped {
            cx.stop_propagation();
            window.refresh();
        }
    });
    let (bar, area) = (state.clone(), scrolled.clone());
    window.on_mouse_event(move |_: &MouseExitEvent, _, window, cx| {
        let mut bar = bar.borrow_mut();
        if bar.finger.is_some() {
            if bar.drag.is_some() && let Some(handle) = area.handle() {
                handle.finish_pull(true, window, cx);
            }
            bar.let_go();
            window.refresh();
        }
    });
}

/// Paints the thumb (and the track behind a wide one), moving any glide on
/// a frame, and follows a thumb drag anywhere in the window until the
/// button comes up.
fn paint_bar<S: Scrolled>(
    state: &Rc<RefCell<Bar>>,
    scrolled: &S,
    geometry: Geometry,
    bounds: Bounds<skaera::Pixels>,
    ink: Hsla,
    window: &mut skaera::Window,
    cx: &mut skaera::App,
) {
    let animate = motion::animate(cx);
    let now = motion::now();
    let mut bar = state.borrow_mut();
    if bar.drag.is_none() {
        bar.escape = None;
    }
    // A track press gliding the area there.
    if let Some((from, to, start)) = bar.glide {
        let (eased, moving) = if animate {
            motion::progress(start, motion::MOVE)
        } else {
            (1., false)
        };
        scrolled.set_offset(from + (to - from) * eased);
        if moving {
            motion::next_frame(window);
        } else {
            bar.glide = None;
        }
    }
    bar.notice(scrolled, now);
    let viewport = scrolled.viewport();
    let late = scrolled.reported();
    let active = bar.active_until.is_some_and(|until| until > now);
    bar.show(now, animate);
    if let Some(until) = bar.active_until.filter(|_| active)
        && bar.wake.is_none()
    {
        // It only waits to fade: one wake when the wait's over, not a frame
        // for every moment of it.
        let wait = until.saturating_duration_since(now).max(Duration::from_millis(1));
        let (woken, view) = (Rc::downgrade(state), window.current_view());
        bar.wake = Some(window.spawn(cx, async move |cx| {
            cx.background_executor().timer(wait).await;
            if let Some(state) = woken.upgrade() {
                state.borrow_mut().wake = None;
                cx.update(|_, cx| cx.notify(view)).ok();
            }
        }));
    }
    drop(bar);
    let (shared, whole_range) = (state.clone(), scrolled.range());
    let pulled = scrolled.clone();
    let paint = move |shapes: &mut skaera::Shapes| {
        let mut bar = shared.borrow_mut();
        let now = motion::now();
        bar.notice(&pulled, now);
        bar.show(now, animate);
        let (offset, gliding) = bar.shown_offset(pulled.offset(), late, viewport, now);
        let (opacity, fading) = bar.fade.sample();
        let (widened, widening) = bar.width.sample(motion::now());
        // Read as it's drawn: the content bounces with nothing else drawn.
        let stretch = pulled.stretch();
        let (range, growing) = bar.shown_range(whole_range, animate);
        if opacity > 0.
            && let Some(shown) = bar.geometry(&pulled, range, offset)
        {
            let width = THIN + (WIDE - THIN) * widened;
            let inset = THIN_INSET + (WIDE_INSET - THIN_INSET) * widened;
            let away = SLIDE * (1. - (opacity / ACTIVE_OPACITY).min(1.));
            let left = bounds.right() - px(inset + width - away);
            let (top, thumb) = shown.squashed(stretch);
            shapes.paint_quad(quad(
                Bounds::new(
                    point(left, bounds.top() + px(top)),
                    size(px(width), px(thumb)),
                ),
                px(width / 2.),
                ink.opacity(opacity),
                px(0.),
                transparent_black(),
                BorderStyle::default(),
            ));
        }
        fading || widening || growing || gliding || stretch != 0.
    };
    match scrolled.handle() {
        Some(handle) => motion::follow_scroll(window, &handle, paint),
        None => motion::paint_moving(window, paint),
    };
    let (moved, released, handle) = (state.clone(), state.clone(), scrolled.clone());
    let native = scrolled.handle();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let mut bar = moved.borrow_mut();
        if let Some((mut pointer, start)) = bar.drag {
            // Abandon sends an off-window move before the up that lets go.
            if skaera::platform::touch::cancelled(event.position) {
                return;
            }
            if let Some(finger) = bar.finger.as_mut() {
                // Said to have come, or the finger would let go of it.
                window.prevent_default();
                cx.stop_propagation();
                // Ignore the small movement that distinguishes a pull from a
                // tap, but keep any extra travel in a fast first sample.
                if std::mem::take(&mut finger.sets_off) {
                    let dy = f32::from(event.position.y) - pointer;
                    pointer += dy.clamp(-10., 10.);
                    bar.drag = Some((pointer, start));
                }
                if let Some(scroll) = &native {
                    let y = f32::from(event.position.y);
                    let by = (pointer - y) * geometry.range / geometry.travel;
                    if scroll.pull_by(point(px(0.), px(by)), window, cx) {
                        bar.drag = Some((y, Scrolled::offset(scroll)));
                        bar.glide = None;
                        return;
                    }
                }
            }
            let delta = f32::from(event.position.y) - pointer;
            // Not moved yet, a press on the track glides on.
            if delta == 0. && bar.glide.is_some() {
                return;
            }
            bar.glide = None;
            handle.set_offset(geometry.dragged_offset(start, delta));
            window.refresh();
        }
    });
    let native = scrolled.handle();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
            return;
        }
        let mut bar = released.borrow_mut();
        if bar.drag.take().is_some() {
            if bar.finger.is_some() && let Some(scroll) = &native {
                scroll.finish_pull(skaera::platform::touch::cancelled(event.position), window, cx);
            }
            window.refresh();
        }
        if bar.finger.is_some() {
            bar.let_go();
            window.refresh();
        }
        let escape = bar.escape.take();
        drop(bar);
        drop(escape);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_widens_immediately_and_settles_without_overshoot() {
        motion::freeze_clock(Some(std::time::Instant::now()));
        let mut bar = Bar::default();
        for (wide, frames) in [(true, 4), (false, 2), (true, 40), (false, 40)] {
            bar.widen(wide, wide, true);
            let (mut last, _) = bar.width.sample(motion::now());
            if wide {
                assert!(last >= 0.75);
            }
            for _ in 0..frames {
                motion::advance(Duration::from_millis(8));
                let (width, _) = bar.width.sample(motion::now());
                assert!((0.0..=1.0).contains(&width));
                assert!(if wide { width >= last } else { width <= last });
                last = width;
            }
            if frames == 40 {
                assert_eq!(last, if wide { 1. } else { 0. });
            }
        }
        bar.widen(true, true, false);
        assert_eq!(bar.width.sample(motion::now()), (1., false));
        motion::freeze_clock(None);
    }

    #[test]
    fn a_track_press_centres_the_thumb_where_it_was_made() {
        let g = Geometry::new(500., 2000., 0.).unwrap();
        let y = g.thumb / 2. + g.travel / 2.;
        assert!((g.offset_at(y) + 1000.).abs() < 0.01);
        assert_eq!(g.offset_at(0.), 0.);
        assert_eq!(g.offset_at(10_000.), -2000.);
        // The same press lands in the same place from anywhere.
        let elsewhere = Geometry::new(500., 2000., -1700.).unwrap();
        assert_eq!(elsewhere.offset_at(y), g.offset_at(y));
    }

    #[test]
    fn the_thumbs_foot_shares_its_centre_with_the_windows_corner() {
        // How far in from the edges the middle of the thumb's round end is.
        let (across, up) = (WIDE_INSET + WIDE / 2., TRACK_INSET + WIDE / 2.);
        assert_eq!(up, radius::SURFACE);
        // So it clears the curve by what it clears the edge by.
        assert!(radius::SURFACE - (radius::SURFACE - across) - WIDE / 2. >= WIDE_INSET);
    }

    #[test]
    fn a_pull_past_an_end_squashes_the_thumb_against_it() {
        let top = Geometry::new(500., 1500., 0.).unwrap();
        assert_eq!(top.squashed(0.), (top.top, top.thumb));
        assert_eq!(top.squashed(30.), (0., top.thumb - 30.));
        // At the foot it's the foot that stays.
        let foot = Geometry::new(500., 1500., -1500.).unwrap();
        let (at, thumb) = foot.squashed(-30.);
        assert_eq!(thumb, foot.thumb - 30.);
        assert!((at + thumb - (foot.top + foot.thumb)).abs() < 0.01);
        // Never to nothing.
        assert_eq!(foot.squashed(-900.).1, SQUASHED);
    }

    #[test]
    fn a_flat_header_moves_only_the_start_of_the_track() {
        let first = Geometry::inset(4., 80., 500., 1500., 0.).unwrap();
        let last = Geometry::inset(4., 80., 500., 1500., -1500.).unwrap();
        assert_eq!(first.top, 0.);
        assert_eq!(4. + last.top + last.thumb, 420. - TRACK_INSET);
        assert_eq!(first.offset_at(last.top + last.thumb / 2.), -1500.);
    }

    #[test]
    fn geometry_handles_short_content_and_endpoints() {
        // Clear of a floating bar, it still goes from one end to the other.
        let clear = Geometry::clear_of(100., 500., 1500., -1500.).unwrap();
        assert!((clear.top + clear.thumb - (400. - 2. * TRACK_INSET)).abs() < 0.01);
        assert_eq!(clear.offset_at(500.), -1500.);
        assert!(Geometry::new(500., 0., 0.).is_none());
        assert!(Geometry::new(30., 100., 0.).is_none());
        let g = Geometry::new(500., 1500., -1500.).unwrap();
        assert_eq!(g.top, g.travel);
        assert_eq!(g.thumb, 116.25);
        assert_eq!(g.dragged_offset(0., g.travel), -1500.);
        assert_eq!(g.dragged_offset(-1500., -g.travel), 0.);
        assert_eq!(g.dragged_offset(0., -500.), 0.);
        assert_eq!(g.dragged_offset(-1500., 500.), -1500.);
        assert_eq!(Geometry::new(500., 1e6, 0.).unwrap().thumb, MIN_THUMB);
    }

    #[test]
    fn a_growing_page_glides_the_thumb_and_a_new_one_snaps() {
        let mut bar = Bar::default();
        assert_eq!(bar.shown_range(3000., true), (3000., false));
        let (shown, moving) = bar.shown_range(5000., true);
        assert!(moving && shown < 5000., "{shown}");
        assert_eq!(bar.shown_range(0., true), (0., false));
        assert_eq!(bar.shown_range(4200., true), (4200., false));
    }

    #[test]
    fn a_late_report_glides_the_thumb_and_a_page_jump_does_not() {
        let mut bar = Bar::default();
        let start = Instant::now();
        assert_eq!(bar.shown_offset(-100., true, 900., start), (-100., false));
        let (shown, moving) =
            bar.shown_offset(-700., true, 900., start + Duration::from_millis(16));
        assert!(moving && shown < -100. && shown > -700., "{shown}");
        let later = start + Duration::from_millis(400);
        let (shown, _) = bar.shown_offset(-700., true, 900., later);
        assert!((shown + 700.).abs() < 0.5, "{shown}");
        assert_eq!(bar.shown_offset(-700., true, 900., later), (-700., false));
        assert_eq!(
            bar.shown_offset(-20000., true, 900., later),
            (-20000., false)
        );
        assert_eq!(bar.shown_offset(-300., false, 900., later), (-300., false));
    }

    #[test]
    fn autoscroll_quickens_past_both_edges_and_is_bounded() {
        assert_eq!(autoscroll_speed(200., 100., 500.), 0.);
        let mut previous = 0.;
        for outside in [0., 12., 24., 48., 96., 192., 300.] {
            let up = autoscroll_speed(100. - outside, 100., 500.);
            let down = autoscroll_speed(500. + outside, 100., 500.);
            assert!(up > previous);
            assert_eq!(up, -down);
            previous = up;
        }
        assert_eq!(previous, 3600.);
        assert_eq!(autoscroll_speed(-10000., 100., 500.), 3600.);
        assert_eq!(autoscroll_speed(f32::NAN, 100., 500.), 0.);
    }
}
