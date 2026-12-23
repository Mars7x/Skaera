//! The one clock every motion in Skaera reads: scrolling's easing and
//! fling, scroll shadows, animations, and every widget's motion.
//!
//! It's the real time, unless a test has pinned it ([`freeze_clock`],
//! [`advance`]) or, with the `frozen-clock` feature, on a thread where it
//! hasn't yet: then it stands still where it first read, until a test moves
//! it on. So what a test sees never hangs on how fast its build runs.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

thread_local! {
    /// Where a test has put the clock ([`freeze_clock`], [`advance`]);
    /// `None` runs it with real time.
    static PINNED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The last reading of the real clock, and motion's, for
    /// [`hold_slow_frames`].
    static CLOCK: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
    /// The time of the frame being drawn ([`during_frame`]).
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Whether a slow frame holds motion back ([`hold_slow_frames`]).
static HOLD_SLOW_FRAMES: AtomicBool = AtomicBool::new(false);

/// The longest step motion's time takes between two readings while slow
/// frames hold it back: about two frames.
const LONGEST_STEP: Duration = Duration::from_millis(34);

/// Has a slow frame (a page being built as it opens) hold motion back
/// rather than skip it on, so what was moving carries on from where it was
/// drawn: [`now`] then never moves more than about two frames between two
/// readings. Off by default, where [`now`] is the real time, as an app that
/// also times things by it (a long press, a double click) needs.
pub fn hold_slow_frames(on: bool) {
    HOLD_SLOW_FRAMES.store(on, Ordering::Relaxed);
}

/// Now, for every motion: see the module's notes.
pub fn now() -> Instant {
    if let Some(pinned) = PINNED.with(Cell::get) {
        return pinned;
    }
    let real = FRAME.with(Cell::get).unwrap_or_else(Instant::now);
    if cfg!(feature = "frozen-clock") {
        PINNED.with(|pinned| pinned.set(Some(real)));
        return real;
    }
    if HOLD_SLOW_FRAMES.load(Ordering::Relaxed) {
        reading(real)
    } else {
        real
    }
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

/// How long it's been since `start`, by [`now`].
pub fn elapsed(start: Instant) -> Duration {
    now().saturating_duration_since(start)
}

/// Motion's time at the real time `real`, read after the last reading, no
/// more than [`LONGEST_STEP`] on from it.
fn reading(real: Instant) -> Instant {
    CLOCK.with(|clock| {
        let shown = match clock.get() {
            Some((last_real, last_shown)) => {
                last_shown + real.saturating_duration_since(last_real).min(LONGEST_STEP)
            }
            None => real,
        };
        // Read between frames, it may be ahead of the next one's time.
        let real = clock.get().map_or(real, |(last, _)| last.max(real));
        clock.set(Some((real, shown)));
        shown
    })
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

    #[test]
    fn a_slow_frame_holds_motion_back_rather_than_skipping_it() {
        let real = Instant::now();
        let before = reading(real);
        // A frame at the usual pace moves it on as far...
        let usual = reading(real + Duration::from_millis(16));
        assert_eq!(usual - before, Duration::from_millis(16));
        // ...and a slow one no further than LONGEST_STEP.
        let slow = reading(real + Duration::from_millis(136));
        assert_eq!(slow - usual, LONGEST_STEP);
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
