//! Where the top of a phone's keyboard is, as the app is laid out above it.
//!
//! The system slides its keyboard in and out, and that's followed exactly. But
//! it also swaps one keyboard for another, from a field to a password's, with
//! nothing in between, and for a few frames on the way says a height that
//! neither has: followed at once, the page jumped and jumped back. A height
//! like that is left until it has stood a moment, and then glided to.

use crate::Spring;
use std::time::{Duration, Instant};

/// UIKit can display a few frames between taking focus and starting the
/// keyboard slide, then stall. Let an accompanying transition start with
/// the slide. Never wait indefinitely for a hardware keyboard.
pub fn waiting_for_slide(requested: Option<Instant>, now: Instant, moving: bool, animating: bool) -> bool {
    animating && !moving && requested.is_some_and(|start| {
        now.saturating_duration_since(start) < Duration::from_millis(50)
    })
}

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

/// Where the system's slide will be as a frame is shown. Asked for, it says where it is at that
/// moment, which is sooner by a little, and by a little more or less each time: a sheet that
/// followed that shook on its way, and trailed behind.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ahead(Option<(Instant, f32)>);

impl Ahead {
    /// The furthest ahead it's guessed.
    const MOST: Duration = Duration::from_millis(25);

    /// Where it is `ahead` of `now`, on its way to `to`, where it's at `at` now.
    pub fn at(&mut self, at: f32, to: f32, now: Instant, ahead: Duration) -> f32 {
        let before = self.0.replace((now, at));
        let Some((then, before)) = before else {
            return at;
        };
        let past = now.saturating_duration_since(then).as_secs_f32();
        if !(0.002..0.05).contains(&past) {
            return at;
        }
        let on = at + (at - before) / past * ahead.min(Self::MOST).as_secs_f32();
        on.clamp(at.min(to), at.max(to))
    }

    /// It's at rest.
    pub fn rest(&mut self) {
        self.0 = None;
    }
}

/// Where the keyboard's top is taken to be as the window's laid out, for an app that has that
/// done once for all of a slide ([`crate::Window::slide_over_keyboard`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct LaidOut {
    /// Where, for the slide it's on; and at the last frame, with the screen's height.
    slide: Option<f32>,
    last: (f32, f32),
    moving: bool,
}

impl LaidOut {
    /// Where to have it with the keyboard's top at `at`, in a screen `screen` high, and
    /// `moving` on its way to `to`. Whether what's drawn moves with it, too. `once` counts
    /// from when it sets off.
    pub fn follow(&mut self, at: f32, to: f32, moving: bool, once: bool, screen: f32) -> (f32, bool) {
        let begins = moving && !self.moving;
        let turned = self.last.1 != screen;
        self.moving = moving;
        self.slide = match self.slide {
            _ if !moving || turned => None,
            Some(laid) => Some(laid.max(to)),
            None if begins && once => Some(self.last.0.max(to)),
            None => None,
        };
        let laid = self.slide.unwrap_or(at);
        self.last = (laid, screen);
        (laid, self.slide.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_start_waits_only_for_the_first_movement() {
        let start = Instant::now();
        let wait = |ms, moving, animating| {
            waiting_for_slide(Some(start), start + Duration::from_millis(ms), moving, animating)
        };
        assert!(wait(8, false, true));
        assert!(wait(33, false, true));
        assert!(!wait(16, true, true));
        assert!(!wait(8, false, false));
        assert!(!wait(50, false, true));
        assert!(!waiting_for_slide(None, start, false, true));
    }

    #[test]
    fn a_slide_is_laid_out_for_the_most_room_on_its_way() {
        let mut laid = LaidOut::default();
        let mut at = |at, to, moving| laid.follow(at, to, moving, true, SCREEN);
        assert_eq!(at(866., 866., false), (866., false));
        // Up: as it was, until it's there.
        assert_eq!(at(860., 560., true), (866., true));
        assert_eq!(at(600., 560., true), (866., true));
        assert_eq!(at(560., 560., false), (560., false));
        // Down: all of the room at once.
        assert_eq!(at(570., 866., true), (866., true));
        // It turns back on the way.
        assert_eq!(at(700., 560., true), (866., true));
        assert_eq!(at(560., 560., false), (560., false));
    }

    #[test]
    fn a_slide_that_is_not_asked_for_is_laid_out_at_each_step() {
        let mut laid = LaidOut::default();
        laid.follow(866., 866., false, false, SCREEN);
        assert_eq!(laid.follow(800., 560., true, false, SCREEN), (800., false));
        // Asked for on its way, it's for the next one.
        assert_eq!(laid.follow(700., 560., true, true, SCREEN), (700., false));
        // Nor does one go on through a turn of the phone.
        laid.follow(560., 560., false, true, SCREEN);
        assert_eq!(laid.follow(300., 420., true, true, 420.), (300., false));
    }

    #[test]
    fn a_slide_is_met_where_it_will_be() {
        let (mut ahead, start) = (Ahead::default(), Instant::now());
        let ms = Duration::from_millis;
        assert_eq!(ahead.at(800., 500., start, ms(8)), 800.);
        assert_eq!(ahead.at(780., 500., start + ms(10), ms(5)).round(), 770.);
        // Never past where it's going.
        assert_eq!(ahead.at(505., 500., start + ms(20), ms(8)), 500.);
        ahead.rest();
        assert_eq!(ahead.at(500., 800., start + ms(30), ms(8)), 500.);
    }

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
