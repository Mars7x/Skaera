//! Where the top of a phone's keyboard is, as the app is laid out above it.
//!
//! The system slides its keyboard in and out, and that's followed exactly. But
//! it also swaps one keyboard for another, from a field to a password's, with
//! nothing in between, and for a few frames on the way says a height that
//! neither has: followed at once, the page jumped and jumped back. A height
//! like that is left until it has stood a moment, and then glided to.

use crate::Spring;
use std::time::{Duration, Instant};

/// How long a height that came at once must stand to be believed. The blips
/// seen were of three frames, at sixty a second.
const STANDS: Duration = Duration::from_millis(120);
/// How it goes to one that stood.
const GLIDE: Spring = Spring::settle(24.);

#[derive(Clone, Copy, Debug)]
struct Seen {
    /// Where the app has it, and how fast that's moving.
    at: f32,
    speed: f32,
    /// Where the system last said it is, and since when.
    said: f32,
    since: Instant,
    /// When it was last asked for, and in a screen how high.
    asked: Instant,
    screen: f32,
}

/// The keyboard's top, for the app.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyboardTop(Option<Seen>);

impl KeyboardTop {
    /// Where to have it `now`, the system saying it's at `said` in a screen
    /// `screen` high, and `sliding` there or not. Whether to ask again next
    /// frame, too.
    pub fn follow(&mut self, said: f32, sliding: bool, screen: f32, now: Instant) -> (f32, bool) {
        let mut seen = match self.0 {
            // It's at 0 before it's first laid out.
            Some(seen) if !sliding && seen.screen == screen && seen.at > 0. => seen,
            _ => {
                self.0 = Some(Seen {
                    at: said,
                    speed: 0.,
                    said,
                    since: now,
                    asked: now,
                    screen,
                });
                return (said, sliding);
            }
        };
        if seen.said != said {
            (seen.said, seen.since) = (said, now);
        }
        let past = now.saturating_duration_since(seen.asked).as_secs_f32().min(0.034);
        seen.asked = now;
        let stood = now.saturating_duration_since(seen.since) >= STANDS;
        // On its way to one place already, it goes on while another is waited for.
        if stood && seen.at != said {
            let (left, speed) = GLIDE.after(seen.at - said, seen.speed, past);
            (seen.at, seen.speed) = (said + left, speed);
            if left.abs() < 0.25 && speed.abs() < 4. {
                (seen.at, seen.speed) = (said, 0.);
            }
        }
        self.0 = Some(seen);
        (seen.at, seen.at != said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: f32 = 900.;

    fn frames(top: &mut KeyboardTop, from: &mut Instant, said: f32, count: usize) -> Vec<f32> {
        let mut frame = || {
            *from += Duration::from_millis(16);
            top.follow(said, false, SCREEN, *from).0
        };
        (0..count).map(|_| frame()).collect()
    }

    #[test]
    fn a_blip_between_two_keyboards_moves_nothing() {
        let (mut top, mut now) = (KeyboardTop::default(), Instant::now());
        assert_eq!(top.follow(560., false, SCREEN, now), (560., false));
        assert_eq!(frames(&mut top, &mut now, 600., 3), [560.; 3]);
        assert_eq!(frames(&mut top, &mut now, 560., 20), [560.; 20]);
    }

    #[test]
    fn a_height_that_stands_is_glided_to() {
        let (mut top, mut now) = (KeyboardTop::default(), Instant::now());
        top.follow(560., false, SCREEN, now);
        let path = frames(&mut top, &mut now, 600., 60);
        assert_eq!(path.last(), Some(&600.));
        assert!(path.is_sorted() && path.iter().all(|at| *at <= 600.), "{path:?}");
        assert!(path.windows(2).all(|two| two[1] - two[0] < 10.), "{path:?}");
        assert!(!top.follow(600., false, SCREEN, now).1, "no more frames");
    }

    #[test]
    fn a_slide_a_turn_and_the_first_place_are_followed_at_once() {
        let (mut top, now) = (KeyboardTop::default(), Instant::now());
        assert_eq!(top.follow(0., false, SCREEN, now), (0., false));
        assert_eq!(top.follow(866., false, SCREEN, now), (866., false));
        assert_eq!(top.follow(700., true, SCREEN, now), (700., true));
        assert_eq!(top.follow(400., false, 420., now), (400., false));
    }
}
