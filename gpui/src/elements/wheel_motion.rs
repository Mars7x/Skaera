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

use crate::{Pixels, Point, point, px};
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

/// One scroll container's glide in progress.
#[derive(Debug, Default)]
pub(crate) struct WheelMotion {
    rest: Point<f32>,
    frame: Option<Instant>,
}

impl WheelMotion {
    /// Takes a wheel notch's `delta` and returns what to move now; the rest
    /// waits for [`WheelMotion::step`].
    pub(crate) fn input(&mut self, delta: Point<Pixels>, now: Instant) -> Point<Pixels> {
        self.frame = Some(now);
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
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
