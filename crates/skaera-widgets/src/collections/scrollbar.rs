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
//! Merged from Cubby's `scrollbar.rs` and Jellyfiche's `scrollbar.rs` and
//! `SmoothScroll::scrollbar`. What it scrolls is anything [`Scrolled`]:
//! a Skaera scroll area (a [`ScrollHandle`]), or something scrolled
//! elsewhere that reports where it is (Cubby's store page, scrolled in
//! Chromium), whose thumb glides to each report.
//!
//! The scrollbar is drawn, not spoken: screen readers scroll the area
//! itself, and the keyboard scrolls by moving through what's in it.

use crate::motion::{self, Fade, SwitchSpring};
use crate::style::{Style, radius};
use skaera::prelude::*;
use skaera::{
    BorderStyle, Bounds, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollHandle, SharedString, Stateful, canvas, div, point, px, quad, size, transparent_black,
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
        let track = (viewport - 2. * TRACK_INSET).max(0.);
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
    fn stretch(&self) -> f32 {
        Scrolled::stretch(&self.0.borrow().base_handle)
    }
}

/// A bar's state between frames.
struct Bar {
    /// How strongly the thumb shows, 0 to its opacity.
    fade: Fade,
    /// How wide it is: 0 thin, 1 wide, springing a little past either.
    width: SwitchSpring,
    /// The offset last drawn, to notice scrolling: none before the first
    /// draw, when where the area starts (a folder put back where it was
    /// scrolled to) isn't scrolling, and showed the bar for nothing.
    offset: Option<f32>,
    active_until: Option<Instant>,
    hovered: bool,
    /// A thumb drag: where the pointer and the offset started.
    drag: Option<(f32, f32)>,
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
            fade: Fade::new(motion::QUICK, 0.),
            width: SwitchSpring::new(false),
            offset: None,
            active_until: None,
            hovered: false,
            drag: None,
            escape: None,
            glide: None,
            range: None,
            shown_offset: None,
            wake: None,
        }
    }
}

impl Bar {
    /// Shows for a while if the area was scrolled since it was last drawn.
    fn notice(&mut self, scrolled: &impl Scrolled, now: Instant) {
        let reported = scrolled.offset();
        let last = *self.offset.get_or_insert(reported);
        // Pulled past its end, it shows, though the offset stays where it is.
        if (last - reported).abs() > 0.01 || scrolled.stretch() != 0. {
            self.offset = Some(reported);
            self.active_until = Some(now + ACTIVE);
        }
    }

    /// Heads for how it should show now.
    fn show(&mut self, now: Instant, animate: bool) {
        let wide = self.hovered || self.drag.is_some();
        let active = self.active_until.is_some_and(|until| until > now);
        let target = match (wide, active) {
            (true, _) => HOVER_OPACITY,
            (_, true) => ACTIVE_OPACITY,
            _ => 0.,
        };
        self.fade.head_for(target, animate);
        self.width.retarget(wide, animate);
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

    /// Whether the thumb is wide (under the pointer or dragged), for tests.
    pub fn is_wide(&self) -> bool {
        let bar = self.0.borrow();
        bar.hovered || bar.drag.is_some()
    }

    /// Whether the thumb is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.0.borrow().drag.is_some()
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
            Geometry::new(scrolled.viewport(), scrolled.range(), scrolled.offset())
        else {
            // As the area was last laid out, everything fits. Laid out now
            // it may not (it's new, or grew shorter): then the bar comes
            // with the next frame, not whenever something else draws one.
            return Some(div().id(selector).absolute().child(canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (viewport, range) = (scrolled.viewport(), scrolled.range());
                    if Geometry::new(viewport, range, scrolled.offset()).is_some() {
                        motion::next_frame(window);
                    }
                },
            )));
        };
        let (hover, press, paint) = (self.0.clone(), self.0.clone(), self.0.clone());
        let (pager, painted) = (scrolled.clone(), scrolled);
        let ink = style.text;
        let debug = selector.clone();
        Some(
            div()
                .id(selector)
                .debug_selector(move || debug.to_string())
                .absolute()
                .right_0()
                .top(px(TRACK_INSET))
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
                        let top = pager.top() + TRACK_INSET;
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
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, cx| {
                            paint_bar(&paint, &painted, geometry, bounds, ink, window, cx)
                        },
                    )
                    .size_full(),
                ),
        )
    }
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
            && let Some(shown) = Geometry::new(viewport, range, offset)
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
    window.on_mouse_event(move |event: &MouseMoveEvent, _, window, _| {
        let mut bar = moved.borrow_mut();
        if let Some((pointer, start)) = bar.drag {
            let delta = f32::from(event.position.y) - pointer;
            if delta == 0. {
                return;
            }
            bar.glide = None;
            handle.set_offset(geometry.dragged_offset(start, delta));
            window.refresh();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
        let mut bar = released.borrow_mut();
        if bar.drag.take().is_some() {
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
    fn geometry_handles_short_content_and_endpoints() {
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
