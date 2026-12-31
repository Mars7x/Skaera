//! The one clock every motion in Skaera reads: scrolling's easing and
//! fling, scroll shadows, animations, and every widget's motion.
//!
//! It's the real time, unless a test has pinned it ([`freeze_clock`],
//! [`advance`]) or, with the `frozen-clock` feature, on a thread where it
//! hasn't yet: then it stands still where it first read, until a test moves
//! it on. So what a test sees never hangs on how fast its build runs.

use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    /// Where a test has put the clock ([`freeze_clock`], [`advance`]);
    /// `None` runs it with real time.
    static PINNED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// How far motion's time is behind the real time, slow frames having
    /// held it back ([`frame_time`]).
    static LAG: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// The time of the frame being drawn ([`during_frame`]).
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The longest step motion takes from one frame to the next that follows on,
/// in refreshes of the display. Past it, a frame is slow.
const LONGEST_STEP: u32 = 2;

/// Now, for every motion: see the module's notes.
pub fn now() -> Instant {
    if let Some(pinned) = PINNED.with(Cell::get) {
        return pinned;
    }
    let real = FRAME.with(Cell::get).unwrap_or_else(|| {
        let now = Instant::now();
        now.checked_sub(LAG.with(Cell::get)).unwrap_or(now)
    });
    if cfg!(feature = "frozen-clock") {
        PINNED.with(|pinned| pinned.set(Some(real)));
        return real;
    }
    real
}

/// Draws a frame by `f`, for which [`now`] is `at` throughout: everything in
/// it is drawn for the same moment.
pub fn during_frame<R>(at: Instant, f: impl FnOnce() -> R) -> R {
    let before = FRAME.with(|frame| frame.replace(Some(at)));
    let result = f();
    FRAME.with(|frame| frame.set(before));
    result
}

/// The times a window's frames are drawn for ([`during_frame`]).
///
/// A frame starts a little sooner or later after the last than the display
/// takes to show it, as the compositor and the app are busier or less so.
/// Drawn for the moment it started, what moves took a longer step in one
/// frame and a shorter in the next, though the display shows them evenly:
/// it shook. While frames follow one another these are a whole number of
/// refreshes apart, and are only eased towards the real time.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beat {
    /// When the last frame started, and the time it was drawn for.
    last: Option<(Instant, Instant)>,
    /// Whether it was a slow one ([`frame_time`]).
    slow: bool,
}

impl Beat {
    /// The time for a frame starting `now`, on a display that takes
    /// `refresh` to show one.
    pub fn frame(&mut self, now: Instant, refresh: Duration) -> Instant {
        let at = self.last.and_then(|(started, drawn)| {
            let refresh = refresh.as_secs_f64();
            let gap = now.saturating_duration_since(started).as_secs_f64();
            let refreshes = (gap / refresh).round().max(1.);
            // Not following on (it rested), or not on the display's beat (a
            // variable refresh rate).
            if refreshes > 4. || (gap - refreshes * refresh).abs() > refresh * 0.4 {
                return None;
            }
            let next = drawn + Duration::from_secs_f64(refreshes * refresh);
            let ahead = next.saturating_duration_since(now).as_secs_f64();
            let behind = now.saturating_duration_since(next).as_secs_f64();
            if ahead.max(behind) > refresh {
                return None;
            }
            Some(next + Duration::from_secs_f64(behind * 0.1) - Duration::from_secs_f64(ahead * 0.1))
        });
        // Never back.
        let at = at.unwrap_or(now).max(self.last.map_or(now, |(_, drawn)| drawn));
        self.last = Some((now, at));
        at
    }
}

/// The time to draw a frame for ([`during_frame`]) that starts at the real
/// time `real`, in a window whose frames keep `beat`; `following` one that
/// asked for it, as something was moving.
///
/// A slow frame (a menu or a page being built as it opens) then holds motion
/// back rather than skip it on: what was moving carries on by one refresh from
/// where it was last drawn, and motion's time stays that much behind the real
/// one. While every frame is slow it's by [`LONGEST_STEP`], so nothing takes
/// too long. A window at rest holds nothing back.
pub fn frame_time(beat: &mut Beat, real: Instant, refresh: Duration, following: bool) -> Instant {
    let lag = LAG.with(Cell::get);
    let now = real.checked_sub(lag).unwrap_or(real);
    let gap = match beat.last {
        Some((started, _)) if following => now.saturating_duration_since(started),
        _ => Duration::ZERO,
    };
    // Half a refresh more: a frame starts a little sooner or later.
    let slow = gap > refresh * LONGEST_STEP + refresh / 2;
    let step = if beat.slow { LONGEST_STEP } else { 1 };
    let late = if slow { gap - refresh * step } else { Duration::ZERO };
    beat.slow = slow;
    LAG.with(|kept| kept.set(lag + late));
    beat.frame(now.checked_sub(late).unwrap_or(now), refresh)
}

/// How long it's been since `start`, by [`now`].
pub fn elapsed(start: Instant) -> Duration {
    now().saturating_duration_since(start)
}

/// Pins [`now`] at `at` on this thread, for tests; `None` lets it run with
/// real time again (or, with `frozen-clock`, stand still from its next
/// reading).
pub fn freeze_clock(at: Option<Instant>) {
    PINNED.with(|pinned| pinned.set(at));
}

/// Moves [`now`] on by `by` on this thread, for tests, pinning it there.
pub fn advance(by: Duration) {
    let at = now() + by;
    PINNED.with(|pinned| pinned.set(Some(at)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A menu's first frame, in which all of it is built, takes a few
    /// refreshes: the next carries on from it rather than skipping on.
    #[test]
    fn a_slow_frame_holds_motion_back_rather_than_skipping_it() {
        let refresh = Duration::from_micros(11_111);
        let (first, mut beat) = (Instant::now(), Beat::default());
        let mut frame = |after: Duration, following| {
            frame_time(&mut beat, first + after, refresh, following)
        };
        let opened = frame(Duration::ZERO, false);
        let slow = refresh * 6;
        let next = frame(slow, true);
        assert_eq!(next - opened, refresh);
        // Then on at the display's pace, as much behind the real time.
        let after = frame(slow + refresh, true);
        assert!((after - next).abs_diff(refresh) < Duration::from_micros(10));
        assert_eq!(LAG.with(Cell::get), refresh * 5);
        // While all are slow, it goes as far as it may in each.
        let slower = frame(slow + refresh * 6, true);
        let slowest = frame(slow + refresh * 11, true);
        assert!((slower - after).abs_diff(refresh) < Duration::from_micros(10));
        assert!((slowest - slower).abs_diff(refresh * LONGEST_STEP) < Duration::from_micros(10));
        // A rest isn't a slow frame: it counts in full.
        let rested = frame(slow + refresh * 11 + Duration::from_secs(5), false);
        assert!((rested - slowest).abs_diff(Duration::from_secs(5)) < Duration::from_millis(1));
    }

    #[test]
    fn a_mid_transition_pause_does_not_stall_later_frames() {
        let refresh = Duration::from_millis(16);
        let start = Instant::now();
        let mut beat = Beat::default();
        let first = frame_time(&mut beat, start, refresh, false);
        for i in 1..=36 {
            let pause = if i <= 12 { Duration::ZERO } else { Duration::from_millis(512) };
            let at = frame_time(&mut beat, start + refresh * i + pause, refresh, true);
            assert_eq!(at - first, refresh * i);
        }
    }

    /// Frames that start unevenly are drawn for even times, without drifting
    /// from the real one.
    #[test]
    fn frames_keep_the_displays_beat() {
        let refresh = Duration::from_micros(11_111);
        let started = Instant::now();
        let mut beat = Beat::default();
        let late = [0, 1_400, 300, 2_100, 0, 900, 1_800, 200];
        let mut drawn = Vec::new();
        for n in 0..80u32 {
            let now = started + refresh * n + Duration::from_micros(late[n as usize % 8]);
            drawn.push((now, beat.frame(now, refresh)));
        }
        for pair in drawn.windows(2) {
            let step = pair[1].1 - pair[0].1;
            assert!(step.abs_diff(refresh) < Duration::from_micros(250), "{step:?}");
        }
        for (now, at) in &drawn {
            assert!(now.max(at).duration_since(*now.min(at)) < Duration::from_millis(3));
        }
        // A frame missed is a step of two.
        let (now, at) = *drawn.last().unwrap();
        let after = beat.frame(now + refresh * 2, refresh);
        assert!((after - at).abs_diff(refresh * 2) < Duration::from_micros(400));
        // After a rest, and off the beat, it's the real time.
        let rested = now + Duration::from_secs(1);
        assert_eq!(beat.frame(rested, refresh), rested);
        let off = rested + refresh * 3 / 2;
        assert_eq!(beat.frame(off, refresh), off);
    }

    #[test]
    fn a_frame_is_drawn_for_one_time() {
        let at = Instant::now() + Duration::from_millis(5);
        during_frame(at, || {
            assert_eq!(now(), at);
            assert_eq!(now(), at);
        });
        assert_eq!(FRAME.with(Cell::get), None);
    }

    #[test]
    fn a_pinned_clock_stands_still_until_moved_on() {
        let at = Instant::now();
        freeze_clock(Some(at));
        assert_eq!(now(), at);
        advance(Duration::from_millis(40));
        assert_eq!(now(), at + Duration::from_millis(40));
        assert_eq!(elapsed(at), Duration::from_millis(40));
        freeze_clock(None);
        assert!(now() >= at);
    }
}
