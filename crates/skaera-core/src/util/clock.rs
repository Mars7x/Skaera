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
    let real = Instant::now();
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
