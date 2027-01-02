//! Eased mouse-wheel scrolling for scroll containers.
//!
//! A mouse wheel reports whole notches ([`crate::ScrollDelta::Lines`]); applied
//! at once, each notch jumps the content by several lines. Here a tenth of each
//! notch moves at once, so the response starts on the same frame, and the rest
//! glides in over the next few frames. Touchpads and other precise devices
//! ([`crate::ScrollDelta::Pixels`]) already move smoothly and pass through
//! untouched; one also cancels a glide in progress.
//!
//! The total distance is never changed, only spread over time, and at most
//! [`CAP`] pixels wait per axis: a fast burst of notches moves the excess at
//! once rather than queueing a long flight.
//!
//! Ported from Jellyfiche's `scrolling.rs`.
//!
//! **Kinetic scrolling.** A touchpad's fingers lifting mid-swipe (the
//! platform's scroll event with [`crate::TouchPhase::Ended`]) carry the
//! content on at the speed it was moving, slowing with friction until it
//! stops. The speed is taken from the precise input of the last
//! [`VELOCITY_WINDOW`]; a slow lift (under [`MIN_FLING`]) stops where it is.
//! Any scrolling input, or a press in the container, stops a fling.
//!
//! The container's content shrinking under the scroll position (a tab
//! switched to a shorter one, rows removed) would clamp the offset to the new
//! end at once, jumping the view; instead it settles there over
//! [`SETTLE_SECONDS`], eased out. A resize of the container itself still
//! clamps at once, as does any wheel or touchpad input.
//!
//! **The bounce.** Pulled past an end by fingers, the content follows them
//! less and less ([`stretched`]), and springs back as they lift. A fling that
//! reaches an end runs into the same spring at the speed it had. The offset
//! itself never leaves its range: the pull is kept beside it and only moves
//! where the content is drawn, so nothing that reads the offset (a scroll
//! bar, a header's shadow) has to know of it. What fits
//! its container stays still. A wheel's notches never pull: they have no
//! fingers to lift.
//!
//! Whatever moves it, the offset the content is drawn at is on whole device
//! pixels ([`on_device_pixels`]); the offset kept is exact. A glide passes
//! through fractions of a pixel on most frames, and glyphs are drawn on whole
//! pixels while boxes and images are not: at a fraction, text and the boxes
//! around it moved by different amounts from frame to frame, and edges and
//! pictures went soft and sharp again as they moved.

use crate::{Pixels, Point, Size, Spring, point, px};
use std::time::Instant;

/// The share of each notch that waits to glide in.
const CARRY: f32 = 0.90;
/// The most distance that may wait to glide in, per axis, in pixels.
const CAP: f32 = 480.;
/// How fast the remaining distance decays, per second (exponential).
const RATE: f32 = 26.;
/// A glide whose next frame comes later than this is dropped: the window was
/// hidden or stalled, and finishing it late would surprise.
const STALE_SECONDS: f32 = 0.2;
/// How long the offset takes to settle onto content that shrank under it.
const SETTLE_SECONDS: f32 = 0.24;
/// The stretch of touchpad input a fling's speed is measured over.
const VELOCITY_WINDOW: f32 = 0.1;
/// The slowest lift that flings, in pixels a second.
const MIN_FLING: f32 = 120.;
/// The fastest fling, in pixels a second.
const MAX_FLING: f32 = 8000.;
/// How fast a fling slows, per second (exponential): a fast swipe takes about
/// a second to settle.
const FRICTION: f32 = 3.;
/// A fling slower than this, in pixels a second, has stopped.
const STOPPED: f32 = 20.;

/// How much of a pull past the end shows, at first: less the further it goes.
const GIVE: f32 = 0.55;
/// The furthest it's ever drawn from there, of the container's length.
const FURTHEST: f32 = 0.4;
/// How long a container is a page's, in pixels: a shorter one, such as a
/// dialog's, gives a smaller share of itself, or a pull would leave much of it empty.
const PAGE: f32 = 700.;
/// The spring that brings it back, never past its place. Leave a visible tail on a quick lift.
const SPRING: Spring = Spring::settle(16.);
/// Nearer its place than this, in pixels, and slower than [`STOPPED`], it's
/// home.
const HOME: f32 = 0.3;
/// Fingers this long still past the end have gone without a word, as those of
/// a device that never tells of it have. A touchscreen always tells.
const GONE_SECONDS: f32 = 1.;

/// How far content pulled `by` past its end is drawn from it, in a container
/// `across` long.
fn stretched(by: f32, across: f32) -> f32 {
    if by == 0. || across <= 0. {
        return 0.;
    }
    let furthest = across * FURTHEST * (across / PAGE).min(1.).sqrt();
    by.signum() * furthest * (1. - 1. / (by.abs() * GIVE / furthest + 1.))
}

/// Content pulled past its end along one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pull {
    /// How far the fingers went past the end: positive past the start.
    by: f32,
    /// On its way home: its speed, in pixels a second.
    speed: f32,
}

impl Pull {
    /// Moves by `delta` from `offset`, which goes from `-max` to nought: what
    /// of it scrolls. What's past the end, if it `gives`, pulls; coming back,
    /// the pull goes first.
    fn take(&mut self, mut delta: f32, offset: f32, max: f32, gives: bool) -> f32 {
        if self.by * delta < 0. {
            let back = delta.abs().min(self.by.abs()) * delta.signum();
            self.by += back;
            delta -= back;
        }
        let to = (offset + delta).clamp(-max, 0.);
        if gives && max > 0. {
            self.by += offset + delta - to;
        }
        to - offset
    }

    /// The spring over `dt`.
    fn spring(&mut self, dt: f32) {
        let from = self.by;
        (self.by, self.speed) = SPRING.after(from, self.speed, dt);
        let home = self.by.abs() < HOME && self.speed.abs() < STOPPED;
        if home || self.by * from < 0. {
            *self = Pull::default();
        }
    }
}

/// Momentum for a custom single-axis scroller, using the same velocity
/// window, speed limits and friction as a normal scroll container.
#[derive(Default)]
pub struct ScrollMomentum(WheelMotion);

impl ScrollMomentum {
    /// Start a fresh gesture, interrupting any glide.
    pub fn begin(&mut self, now: Instant) {
        self.0.samples.clear();
        self.input(0., now);
    }

    /// Record signed travel in logical pixels. Reversing direction discards
    /// the old velocity, so a short return stroke never flings the wrong way.
    pub fn input(&mut self, delta: f32, now: Instant) {
        if let Some(&(last, by)) = self.0.samples.last()
            && by.x * delta < 0.
        {
            self.begin(last);
        }
        self.0.precise_input(point(px(delta), px(0.)), now);
    }

    /// Release the scroller. Returns whether it will continue travelling.
    pub fn release(&mut self, now: Instant) -> bool {
        self.0.fling(now)
    }

    /// Travel since the previous frame, until at rest.
    pub fn step(&mut self, now: Instant) -> Option<f32> {
        self.0.step(now).map(|step| f32::from(step.x))
    }
}

/// Wheel notches for a surface that owns its scrolling, such as a web view.
/// Use normal scroll containers for toolkit content.
#[derive(Debug, Default)]
pub struct ScrollGlide(WheelMotion);

impl ScrollGlide {
    /// Queue a line delta converted to logical pixels and return the immediate part.
    pub fn input(&mut self, delta: Point<Pixels>, now: Instant) -> Point<Pixels> {
        self.0.input(delta, now)
    }

    /// Return the next frame's distance while a glide is active.
    pub fn step(&mut self, now: Instant) -> Option<Point<Pixels>> {
        self.0.step(now)
    }

    /// Whether to request another frame.
    pub fn is_moving(&self) -> bool {
        self.0.is_moving()
    }

    /// Deliver all outstanding motion once when animations are disabled.
    pub fn finish(&mut self) -> Point<Pixels> {
        let pending = self.0.rest;
        self.cancel();
        point(px(pending.x), px(pending.y))
    }

    /// Drop the glide when precise input takes over or the surface changes.
    pub fn cancel(&mut self) {
        self.0.reset();
    }
}

/// One scroll container's glide in progress.
#[derive(Debug, Default)]
pub(crate) struct WheelMotion {
    rest: Point<f32>,
    frame: Option<Instant>,
    /// Settling onto shrunk content: the offset it started from, and when.
    settle: Option<(Point<Pixels>, Instant)>,
    /// The container's size last frame.
    viewport: Option<Size<Pixels>>,
    /// Whether scrolling input came since the last frame: an offset past the
    /// end is then the input's doing, and clamps at once.
    scrolled: bool,
    /// The touchpad's recent input, when and how far: what a fling's speed
    /// is measured from.
    samples: Vec<(Instant, Point<f32>)>,
    /// A fling under way: its speed, in pixels a second.
    fling: Option<Point<f32>>,
    /// Pulled past an end.
    pull: Point<Pull>,
    /// The fingers pulling it haven't lifted; and when they last moved.
    held: Option<Instant>,
    /// They're on a touchscreen, which tells when they lift: until then it's theirs,
    /// however long they stay still.
    on_screen: bool,
    /// When the spring last moved it.
    sprung: Option<Instant>,
    /// How far it scrolls each way, as last laid out.
    max: Size<Pixels>,
}

impl WheelMotion {
    /// Takes a wheel notch's `delta` and returns what to move now; the rest
    /// waits for [`WheelMotion::step`].
    pub(crate) fn input(&mut self, delta: Point<Pixels>, now: Instant) -> Point<Pixels> {
        self.frame = Some(now);
        self.settle = None;
        self.scrolled = true;
        let x = Self::queue(&mut self.rest.x, f32::from(delta.x));
        let y = Self::queue(&mut self.rest.y, f32::from(delta.y));
        point(px(x), px(y))
    }

    fn queue(rest: &mut f32, delta: f32) -> f32 {
        if delta == 0. {
            return 0.;
        }
        // A turn of the wheel the other way drops what was still gliding.
        if *rest != 0. && rest.signum() != delta.signum() {
            *rest = 0.;
        }
        let queued = *rest + delta * CARRY;
        *rest = queued.clamp(-CAP, CAP);
        delta * (1. - CARRY) + queued - *rest
    }

    /// The distance to move on the frame painted at `now`, or `None` when
    /// nothing is gliding.
    pub(crate) fn step(&mut self, now: Instant) -> Option<Point<Pixels>> {
        let last = self.frame?;
        let dt = now.saturating_duration_since(last).as_secs_f32();
        if dt > STALE_SECONDS {
            self.reset();
            return None;
        }
        self.frame = Some(now);
        if let Some(speed) = self.fling.as_mut() {
            // The distance travelled over `dt` at a speed decaying by
            // FRICTION: the integral of `v e^(-kt)`.
            let decay = (-FRICTION * dt).exp();
            let travelled = (1. - decay) / FRICTION;
            let step = point(px(speed.x * travelled), px(speed.y * travelled));
            speed.x *= decay;
            speed.y *= decay;
            if speed.x.hypot(speed.y) < STOPPED {
                self.reset();
            }
            return Some(step);
        }
        let decay = 1. - (-RATE * dt).exp();
        let advance = |rest: &mut f32| {
            let step = if rest.abs() <= 0.25 {
                *rest
            } else {
                *rest * decay
            };
            *rest -= step;
            step
        };
        let step = point(px(advance(&mut self.rest.x)), px(advance(&mut self.rest.y)));
        if self.rest.x == 0. && self.rest.y == 0. {
            self.reset();
        }
        Some(step)
    }

    /// Whether distance is still waiting to glide in.
    pub(crate) fn is_moving(&self) -> bool {
        self.frame.is_some()
    }

    /// Drops any glide or fling in progress.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            viewport: self.viewport,
            scrolled: self.scrolled,
            samples: std::mem::take(&mut self.samples),
            pull: self.pull,
            held: self.held,
            on_screen: self.on_screen,
            sprung: self.sprung,
            max: self.max,
            ..Self::default()
        };
    }

    /// How far it scrolls, `max`, now it's laid out.
    pub(crate) fn reaches(&mut self, max: Size<Pixels>) {
        self.max = max;
    }

    /// Whether there's nowhere for it to go: all of it shows, and it isn't
    /// pulled. One round another that scrolls glided along with it for
    /// nothing, and had the window drawn for each frame of that.
    pub(crate) fn is_stuck(&self) -> bool {
        self.max == Size::default() && !self.is_pulled()
    }

    /// What of a precise `delta` from `offset` scrolls. Past the end it pulls,
    /// if it `gives` there.
    pub(crate) fn pulled_by(
        &mut self,
        delta: Point<Pixels>,
        offset: Point<Pixels>,
        gives: Point<bool>,
        now: Instant,
    ) -> Point<Pixels> {
        let (pull, max) = (&mut self.pull, self.max);
        let x = pull.x.take(delta.x.into(), offset.x.into(), max.width.into(), gives.x);
        let y = pull.y.take(delta.y.into(), offset.y.into(), max.height.into(), gives.y);
        if self.is_pulled() {
            (self.held, self.sprung) = (Some(now), None);
            (self.pull.x.speed, self.pull.y.speed) = (0., 0.);
        }
        point(px(x), px(y))
    }

    /// Whether it's drawn past an end, or on its way back.
    pub(crate) fn is_pulled(&self) -> bool {
        [self.pull.x, self.pull.y].iter().any(|pull| pull.by != 0. || pull.speed != 0.)
    }

    /// The fingers lifted: what they pulled springs back, from the speed they
    /// had.
    pub(crate) fn let_go(&mut self, now: Instant) {
        self.on_screen = false;
        if self.held.take().is_none() {
            return;
        }
        let speed = self.speed(now).unwrap_or_default();
        self.sprung = Some(now);
        for (pull, speed) in [(&mut self.pull.x, speed.x), (&mut self.pull.y, speed.y)] {
            // Going back in, they fling it on instead.
            if pull.by * speed > 0. {
                pull.speed = speed.clamp(-MAX_FLING, MAX_FLING);
            }
        }
    }

    /// This frame's share of a glide or a fling, from `offset`: how far to
    /// scroll. One that's flung into the end pulls, at the speed it had.
    pub(crate) fn step_from(&mut self, offset: Point<Pixels>, now: Instant) -> Option<Point<Pixels>> {
        let flung = self.fling;
        let step = self.step(now)?;
        let Some(speed) = flung else {
            return Some(step);
        };
        let before = self.pull;
        let (pull, max) = (&mut self.pull, self.max);
        let x = pull.x.take(step.x.into(), offset.x.into(), max.width.into(), true);
        let y = pull.y.take(step.y.into(), offset.y.into(), max.height.into(), true);
        let mut left = self.fling;
        let hit = |pull: &mut Pull, before: Pull, speed: f32| {
            let hit = pull.by * speed > 0. && pull.by.abs() > before.by.abs();
            if hit {
                pull.speed = speed;
            }
            hit
        };
        if hit(&mut self.pull.x, before.x, speed.x) {
            left = left.map(|left| point(0., left.y));
        }
        if hit(&mut self.pull.y, before.y, speed.y) {
            left = left.map(|left| point(left.x, 0.));
        }
        self.fling = left;
        if self.is_pulled() && self.sprung.is_none() {
            self.sprung = Some(now);
        }
        Some(point(px(x), px(y)))
    }

    /// How far past its place the content is drawn on the frame painted at
    /// `now`, in a container of `viewport`'s size. While that's anything,
    /// the next frame should come ([`WheelMotion::is_pulled`]).
    pub(crate) fn stretch(&mut self, viewport: Size<Pixels>, now: Instant) -> Point<Pixels> {
        if self
            .held
            .filter(|_| !self.on_screen)
            .is_some_and(|held| now.saturating_duration_since(held).as_secs_f32() > GONE_SECONDS)
        {
            self.let_go(now);
        }
        if let Some(last) = self.sprung {
            // A frame that comes late goes no further than a slow one would.
            let dt = now.saturating_duration_since(last).as_secs_f32().min(0.05);
            let flung = self.fling.unwrap_or_default();
            for (pull, flung) in [(&mut self.pull.x, flung.x), (&mut self.pull.y, flung.y)] {
                // Flung back in, that brings it.
                if pull.by * flung >= 0. {
                    pull.spring(dt);
                }
            }
            self.sprung = self.is_pulled().then_some(now);
        }
        point(
            px(stretched(self.pull.x.by, viewport.width.into())),
            px(stretched(self.pull.y.by, viewport.height.into())),
        )
    }

    /// Puts it in its place at once, for when nothing should move.
    pub(crate) fn unstretch(&mut self) {
        (self.pull, self.held, self.sprung) = (Point::default(), None, None);
    }

    /// A touch drag routed directly to this area may have intercepted the
    /// initial touch. It has an explicit release, unlike a touchpad.
    pub(crate) fn touch_input(
        &mut self,
        delta: Point<Pixels>,
        offset: Point<Pixels>,
        animate: bool,
        now: Instant,
    ) -> Point<Pixels> {
        if !self.on_screen {
            self.touched(now);
        }
        self.precise_input(delta, now);
        self.pulled_by(delta, offset, point(animate, animate), now)
    }

    /// Precise scrolling input (a touchpad) of `delta`, which moves at once:
    /// drops any glide or fling in progress, and is kept to measure a fling
    /// by.
    pub(crate) fn precise_input(&mut self, delta: Point<Pixels>, now: Instant) {
        self.reset();
        self.scrolled = true;
        self.samples
            .retain(|(at, _)| now.saturating_duration_since(*at).as_secs_f32() <= VELOCITY_WINDOW);
        self.samples
            .push((now, point(f32::from(delta.x), f32::from(delta.y))));
    }

    /// The fingers lifted at `now`: flings on at the speed of the last
    /// [`VELOCITY_WINDOW`] of input, if that's fast enough. Whether it
    /// flings.
    pub(crate) fn fling(&mut self, now: Instant) -> bool {
        let speed = self.speed(now);
        self.samples.clear();
        let Some(mut speed) = speed else {
            return false;
        };
        // Pulled past the end and still going, the spring has it.
        for (speed, pull) in [(&mut speed.x, self.pull.x), (&mut speed.y, self.pull.y)] {
            if pull.by * *speed > 0. {
                *speed = 0.;
            }
        }
        let fast = speed.x.hypot(speed.y);
        if fast < MIN_FLING {
            return false;
        }
        if fast > MAX_FLING {
            speed = point(speed.x * MAX_FLING / fast, speed.y * MAX_FLING / fast);
        }
        self.rest = Point::default();
        self.settle = None;
        self.fling = Some(speed);
        self.frame = Some(now);
        self.scrolled = true;
        true
    }

    /// How fast the fingers were going by `now`, in pixels a second.
    fn speed(&self, now: Instant) -> Option<Point<f32>> {
        let recent: Vec<_> = self
            .samples
            .iter()
            .filter(|(at, _)| now.saturating_duration_since(*at).as_secs_f32() <= VELOCITY_WINDOW)
            .collect();
        let (Some(first), true) = (recent.first(), recent.len() >= 2) else {
            return None;
        };
        // Over the time the input took, from the first event's (whose
        // distance was gathered before it) to the lift.
        let span = now
            .saturating_duration_since(first.0)
            .as_secs_f32()
            .max(1. / 120.);
        let moved = recent
            .iter()
            .skip(1)
            .fold(point(0., 0.), |sum, (_, d)| point(sum.x + d.x, sum.y + d.y));
        Some(point(moved.x / span, moved.y / span))
    }

    /// A finger landed on it: what's moving stops where it is, on its way home from
    /// past an end too, and stays under the finger. Whether anything was.
    pub(crate) fn touched(&mut self, now: Instant) -> bool {
        self.on_screen = true;
        let springing = self.is_pulled();
        if springing {
            (self.held, self.sprung) = (Some(now), None);
            (self.pull.x.speed, self.pull.y.speed) = (0., 0.);
        }
        self.press() || springing
    }

    /// A press in the container: a fling stops where it is, as a finger
    /// on a moving page stops it. Whether there was one.
    pub(crate) fn press(&mut self) -> bool {
        let flinging = self.fling.is_some();
        if flinging {
            self.reset();
        }
        self.samples.clear();
        flinging
    }

    /// The offset to show on the frame painted at `now`, given the offset
    /// as it stands (`offset`) and clamped to the content (`clamped`), in a
    /// container of `viewport`'s size: the clamped one, or on its way there
    /// when the content shrank under the offset. `None` when that's the
    /// clamped one; otherwise the next frame should come.
    pub(crate) fn settle(
        &mut self,
        offset: Point<Pixels>,
        clamped: Point<Pixels>,
        viewport: Size<Pixels>,
        now: Instant,
    ) -> Option<Point<Pixels>> {
        let resized = self.viewport.replace(viewport) != Some(viewport);
        let scrolled = std::mem::take(&mut self.scrolled);
        if resized || scrolled || self.frame.is_some() {
            // Resized, or scrolled into the end: clamp at once.
            self.settle = None;
            return None;
        }
        if self.settle.is_none() && offset != clamped {
            self.settle = Some((offset, now));
        }
        let (from, start) = self.settle?;
        let t = now.saturating_duration_since(start).as_secs_f32() / SETTLE_SECONDS;
        if t >= 1. {
            self.settle = None;
            return None;
        }
        let eased = 1. - (1. - t).powi(3);
        Some(point(
            from.x + (clamped.x - from.x) * eased,
            from.y + (clamped.y - from.y) * eased,
        ))
    }
}

/// `offset` on the nearest whole device pixel at `scale_factor`, kept
/// within `max` (the most the content scrolls, a positive size): the offset
/// content is drawn at, so it moves in whole pixels. At the very end the
/// offset may stay a fraction, as `max` is.
pub(crate) fn on_device_pixels(
    offset: Point<Pixels>,
    scale_factor: f32,
    max: Size<Pixels>,
) -> Point<Pixels> {
    let snap = |value: Pixels, max: Pixels| {
        px((f32::from(value) * scale_factor).round() / scale_factor).clamp(-max, px(0.))
    };
    point(snap(offset.x, max.width), snap(offset.y, max.height))
}

#[cfg(test)]
mod tests {
    #[test]
    fn wheel_glide_finishes_once_or_yields_to_precise_input() {
        let mut glide = super::ScrollGlide::default();
        let now = std::time::Instant::now();
        let delta = crate::point(crate::px(120.), crate::px(-80.));
        let first = glide.input(delta, now);
        assert!(glide.is_moving());
        assert_eq!(first + glide.finish(), delta);
        assert_eq!(glide.finish(), Default::default());
        glide.input(delta, now);
        glide.cancel();
        assert!(glide.step(now).is_none());
        assert_eq!(glide.finish(), Default::default());
    }

    use super::*;
    use crate::size;
    use std::time::Duration;

    #[test]
    fn shrunk_content_settles_the_offset_but_a_resize_clamps_at_once() {
        let start = Instant::now();
        let viewport = size(px(400.), px(300.));
        let mut motion = WheelMotion::default();
        // In range, on a first frame: nothing to do.
        let at = point(px(0.), px(-500.));
        assert_eq!(motion.settle(at, at, viewport, start), None);
        // The content shrinks: the offset eases from -500 toward -200.
        let end = point(px(0.), px(-200.));
        let first = motion.settle(at, end, viewport, start).unwrap();
        assert_eq!(first, at);
        let later = start + Duration::from_millis(100);
        let mid = motion.settle(first, end, viewport, later).unwrap();
        assert!(mid.y > px(-500.) && mid.y < px(-200.), "{mid:?}");
        let done = start + Duration::from_millis(300);
        assert_eq!(motion.settle(mid, end, viewport, done), None);
        // A larger window clamps at once...
        let bigger = size(px(400.), px(600.));
        assert_eq!(motion.settle(at, end, bigger, done), None);
        // ...as does a touchpad scrolling past the end.
        motion.precise_input(point(px(0.), px(-4.)), done);
        assert_eq!(motion.settle(at, end, bigger, done), None);
    }

    #[test]
    fn content_is_drawn_on_whole_device_pixels() {
        let max = size(px(0.), px(300.5));
        let at = |y: f32, scale: f32| on_device_pixels(point(px(0.), px(y)), scale, max).y;
        assert_eq!(at(-22.500818, 1.), px(-23.));
        assert_eq!(at(-37.4, 1.), px(-37.));
        // At 1.25, a device pixel is 0.8 points.
        assert_eq!(at(-37.4, 1.25), px(-37.6));
        assert_eq!(at(-10.3, 2.), px(-10.5));
        // Never past either end.
        assert_eq!(at(-300.5, 1.), px(-300.5));
        assert_eq!(at(0.2, 1.), px(0.));
    }

    fn run(motion: &mut WheelMotion, start: Instant) -> f32 {
        let mut moved = 0.;
        let mut now = start;
        for _ in 0..240 {
            now += Duration::from_millis(16);
            match motion.step(now) {
                Some(step) => moved += f32::from(step.y),
                None => break,
            }
        }
        moved
    }

    #[test]
    fn a_notch_moves_its_whole_distance_over_a_few_frames() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        let now = f32::from(motion.input(point(px(0.), px(-60.)), start).y);
        assert!((now + 6.).abs() < 0.01, "a tenth moves at once, got {now}");
        let later = run(&mut motion, start);
        assert!((now + later + 60.).abs() < 0.01);
        assert!(!motion.is_moving());
    }

    #[test]
    fn a_burst_never_queues_more_than_the_cap() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        let mut now = 0.;
        for _ in 0..20 {
            now += f32::from(motion.input(point(px(0.), px(-60.)), start).y);
        }
        assert!(motion.rest.y.abs() <= CAP);
        let later = run(&mut motion, start);
        assert!((now + later + 1200.).abs() < 0.1, "distance is kept");
    }

    #[test]
    fn turning_back_drops_the_old_glide() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        motion.input(point(px(0.), px(-60.)), start);
        let now = f32::from(motion.input(point(px(0.), px(60.)), start).y);
        let later = run(&mut motion, start);
        assert!((now + later - 60.).abs() < 0.01);
    }

    /// A swipe at `speed` pixels a second, an event every 8 ms for 80 ms,
    /// the fingers lifting just after.
    fn swipe(motion: &mut WheelMotion, start: Instant, speed: f32) -> Instant {
        let mut at = start;
        for _ in 0..10 {
            at += Duration::from_millis(8);
            motion.precise_input(point(px(0.), px(speed * 0.008)), at);
        }
        at + Duration::from_millis(4)
    }

    #[test]
    fn a_fast_swipe_flings_on_and_slows_to_a_stop() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        let lift = swipe(&mut motion, start, -2000.);
        assert!(motion.fling(lift));
        let first = f32::from(motion.step(lift + Duration::from_millis(16)).unwrap().y);
        assert!(
            first < -20. && first > -40.,
            "about 32 px a frame at first: {first}"
        );
        let later = run(&mut motion, lift + Duration::from_millis(16));
        // Speed over friction: 2000 / 3 px in all, give or take the stop.
        let total = first + later;
        assert!(total < -600. && total > -700., "{total}");
        assert!(!motion.is_moving());
    }

    #[test]
    fn a_slow_lift_or_a_press_stops_where_it_is() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        let lift = swipe(&mut motion, start, -60.);
        assert!(!motion.fling(lift));
        assert!(!motion.is_moving());
        let lift = swipe(&mut motion, lift, -3000.);
        assert!(motion.fling(lift));
        motion.press();
        assert!(!motion.is_moving());
        // Input long before the lift doesn't count.
        let lift = swipe(&mut motion, lift, -3000.);
        assert!(!motion.fling(lift + Duration::from_millis(500)));
    }

    /// Laid out in a window 300 tall, with 500 more to scroll.
    fn page() -> WheelMotion {
        let mut motion = WheelMotion::default();
        motion.reaches(size(px(0.), px(500.)));
        motion
    }

    const ROOM: Point<bool> = Point { x: true, y: true };

    fn drawn(motion: &mut WheelMotion, now: Instant) -> f32 {
        motion.stretch(size(px(400.), px(300.)), now).y.into()
    }

    /// However far it's pulled, a dialog's few lines aren't left mostly bare.
    #[test]
    fn a_short_container_gives_less_of_itself() {
        let share = |across: f32| stretched(10_000., across) / across;
        assert!(share(250.) < 0.25, "{}", share(250.));
        assert!(share(900.) > 0.35, "{}", share(900.));
    }

    #[test]
    fn a_pull_past_the_end_gives_less_and_less_and_springs_back() {
        let start = Instant::now();
        let mut motion = page();
        let top = Point::default();
        let mut last = 0.;
        let mut gave = f32::MAX;
        for _ in 0..10 {
            let down = point(px(0.), px(50.));
            assert_eq!(motion.pulled_by(down, top, ROOM, start), top);
            let now = drawn(&mut motion, start);
            assert!(now > last && now - last < gave, "{now} after {last}");
            (gave, last) = (now - last, now);
        }
        assert!(last < 70. && last > 40., "{last}");
        // Held still, it stays; let go, it goes home and never past.
        assert_eq!(drawn(&mut motion, start + Duration::from_millis(500)), last);
        motion.let_go(start + Duration::from_millis(500));
        let mut now = start + Duration::from_millis(500);
        let mut frames = 0;
        while motion.is_pulled() {
            now += Duration::from_millis(16);
            let next = drawn(&mut motion, now);
            assert!((0. ..=last).contains(&next), "{next} after {last}");
            last = next;
            frames += 1;
        }
        assert_eq!(last, 0.);
        assert!((20..60).contains(&frames), "{frames} frames");
    }

    #[test]
    fn the_return_keeps_a_smooth_tail_at_both_phone_refresh_rates() {
        let start = Instant::now();
        for hz in [60, 120] {
            let mut motion = page();
            motion.pulled_by(point(px(0.), px(120.)), Point::default(), ROOM, start);
            motion.let_go(start);
            let mut previous = drawn(&mut motion, start);
            for frame in 1..=hz {
                let at = start + Duration::from_secs_f64(frame as f64 / hz as f64);
                let next = drawn(&mut motion, at);
                assert!((0.0..=previous).contains(&next));
                if frame == hz / 4 {
                    assert!(next > 4., "settled too soon at {hz} Hz: {next}");
                }
                previous = next;
            }
            assert_eq!(previous, 0.);
            assert!(!motion.is_pulled());
        }
    }

    #[test]
    fn a_pull_comes_back_before_the_page_scrolls() {
        let start = Instant::now();
        let mut motion = page();
        let end = point(px(0.), px(-500.));
        motion.pulled_by(point(px(0.), px(-40.)), end, ROOM, start);
        assert!(drawn(&mut motion, start) < 0.);
        let back = motion.pulled_by(point(px(0.), px(60.)), end, ROOM, start);
        assert_eq!(back.y, px(20.));
        assert!(!motion.is_pulled());
        // Neither does one that has nowhere to scroll, nor where it's held.
        motion.pulled_by(point(px(30.), px(0.)), end, ROOM, start);
        motion.pulled_by(point(px(0.), px(-30.)), end, point(true, false), start);
        assert!(!motion.is_pulled());
    }

    #[test]
    fn a_fling_runs_into_the_end_and_springs_back() {
        let start = Instant::now();
        let mut motion = page();
        let lift = swipe(&mut motion, start, 2000.);
        motion.let_go(lift);
        assert!(motion.fling(lift));
        let mut offset = point(px(0.), px(-60.));
        let (mut furthest, mut now) = (0f32, lift);
        for _ in 0..120 {
            now += Duration::from_millis(16);
            if let Some(step) = motion.step_from(offset, now) {
                offset.y += step.y;
            }
            furthest = furthest.max(drawn(&mut motion, now));
            assert!(offset.y <= px(0.));
        }
        assert_eq!(offset.y, px(0.));
        assert!(furthest > 15. && furthest < 60., "{furthest}");
        assert!(!motion.is_pulled() && !motion.is_moving());
    }

    #[test]
    fn fingers_that_go_without_a_word_let_go() {
        let start = Instant::now();
        let mut motion = page();
        motion.pulled_by(point(px(0.), px(50.)), Point::default(), ROOM, start);
        let mut now = start;
        for _ in 0..150 {
            now += Duration::from_millis(16);
            drawn(&mut motion, now);
        }
        assert!(!motion.is_pulled());
    }

    #[test]
    fn a_finger_catches_it_on_its_way_home() {
        let start = Instant::now();
        let mut motion = page();
        motion.pulled_by(point(px(0.), px(80.)), Point::default(), ROOM, start);
        motion.let_go(start);
        let mut now = start;
        for _ in 0..3 {
            now += Duration::from_millis(16);
            drawn(&mut motion, now);
        }
        assert!(motion.touched(now));
        let caught = drawn(&mut motion, now);
        assert!(caught > 1., "{caught}");
        // However long it's held there.
        now += Duration::from_secs(3);
        assert_eq!(drawn(&mut motion, now), caught);
        motion.let_go(now);
        for _ in 0..80 {
            now += Duration::from_millis(16);
            drawn(&mut motion, now);
        }
        assert!(!motion.is_pulled());
        // One that lies still isn't caught by a touch.
        assert!(!motion.touched(now));
    }

    #[test]
    fn a_stalled_glide_is_dropped() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        motion.input(point(px(0.), px(-60.)), start);
        assert!(motion.step(start + Duration::from_secs(1)).is_none());
        assert!(!motion.is_moving());
    }
}
