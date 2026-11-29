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
//! Ported from Aera's `scrolling.rs` (fork addition; see the fork README).
//!
//! The container's content shrinking under the scroll position (a tab
//! switched to a shorter one, rows removed) would clamp the offset to the new
//! end at once, jumping the view; instead it settles there over
//! [`SETTLE_SECONDS`], eased out. A resize of the container itself still
//! clamps at once, as does any wheel or touchpad input.
//!
//! Whatever moves it, the offset the content is drawn at is on whole device
//! pixels ([`on_device_pixels`]); the offset kept is exact. A glide passes
//! through fractions of a pixel on most frames, and glyphs are drawn on whole
//! pixels while boxes and images are not: at a fraction, text and the boxes
//! around it moved by different amounts from frame to frame, and edges and
//! pictures went soft and sharp again as they moved.

use crate::{Pixels, Point, Size, point, px};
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
        let decay = 1. - (-RATE * dt).exp();
        let mut advance = |rest: &mut f32| {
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

    /// Drops any glide in progress.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            viewport: self.viewport,
            scrolled: self.scrolled,
            ..Self::default()
        };
    }

    /// Precise scrolling input (a touchpad), which moves at once: drops any
    /// glide in progress.
    pub(crate) fn precise_input(&mut self) {
        self.reset();
        self.scrolled = true;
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
        motion.precise_input();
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

    #[test]
    fn a_stalled_glide_is_dropped() {
        let start = Instant::now();
        let mut motion = WheelMotion::default();
        motion.input(point(px(0.), px(-60.)), start);
        assert!(motion.step(start + Duration::from_secs(1)).is_none());
        assert!(!motion.is_moving());
    }
}
