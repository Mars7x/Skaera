//! Touchscreen gestures, as the pointer input Skaera understands. Skaera
//! has no touch events of its own, so a finger is read the way touch
//! toolkits read it:
//!
//! - lifted where it went down: a click (two quick taps, a double click);
//! - moved further than `SLOP` first: a pan, scrolling the content under it
//!   one-to-one, as a trackpad's precise scrolling does, and flinging it on
//!   when it lifts. It scrolls what it went down on, wherever it goes;
//! - down on content still moving: stops it, and clicks nothing;
//! - held a moment: what's under it lights, as under a pointer;
//! - held still for `LONG_PRESS`: a right click, for the context menu.
//!
//! Only the first finger down is followed; others are ignored until it lifts.

use skaera_core::{Pixels, Point, point, px};
use std::time::{Duration, Instant};

/// How far a finger may move and still tap, in logical pixels.
pub(crate) const SLOP: f32 = 8.;
/// How long a finger rests before what's under it lights: one that's about to
/// pan has moved by then.
pub(crate) const REST: Duration = Duration::from_millis(100);
/// How long a finger held still opens the context menu.
pub(crate) const LONG_PRESS: Duration = Duration::from_millis(500);
/// How soon a second tap makes a double click.
const DOUBLE_TAP: Duration = Duration::from_millis(400);
/// How near a second tap must land for a double click.
const DOUBLE_TAP_DISTANCE: f32 = 24.;

/// What a gesture means, as pointer input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Gesture {
    /// A left click at a point; `count` 2 for a double tap.
    Click { position: Point<Pixels>, count: usize },
    /// Scroll the content under `position` by `delta` (positive moves it
    /// down and right, as the finger moves). `position` is where the finger
    /// went down.
    Scroll {
        position: Point<Pixels>,
        delta: Point<Pixels>,
    },
    /// A right click, for the context menu.
    ContextMenu { position: Point<Pixels> },
    /// A finger resting on something, not yet read as anything.
    Rest { position: Point<Pixels> },
    /// The finger that was scrolling, or had stopped what was moving, lifted.
    Lift { position: Point<Pixels> },
    /// The finger went with nothing more to do.
    Leave,
}

#[derive(Debug)]
struct Finger {
    id: i32,
    start: Point<Pixels>,
    last: Point<Pixels>,
    down: Instant,
    panning: bool,
    /// Already read as a long press: lifting does nothing more.
    done: bool,
    /// It stopped something moving, so it isn't a tap.
    caught: bool,
}

/// The finger being followed, and the last tap, for double taps.
#[derive(Debug, Default)]
pub(crate) struct Touch {
    finger: Option<Finger>,
    last_tap: Option<(Instant, Point<Pixels>)>,
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let (dx, dy) = (f32::from(a.x - b.x), f32::from(a.y - b.y));
    (dx * dx + dy * dy).sqrt()
}

impl Touch {
    /// A finger touched down. True when it's the one followed.
    pub(crate) fn down(&mut self, id: i32, position: Point<Pixels>, now: Instant) -> bool {
        if self.finger.is_some() {
            return false;
        }
        self.finger = Some(Finger {
            id,
            start: position,
            last: position,
            down: now,
            panning: false,
            done: false,
            caught: false,
        });
        true
    }

    /// The finger that just went down stopped something moving.
    pub(crate) fn caught(&mut self) {
        if let Some(finger) = self.finger.as_mut() {
            finger.caught = true;
        }
    }

    /// A finger moved.
    pub(crate) fn motion(&mut self, id: i32, position: Point<Pixels>) -> Option<Gesture> {
        let finger = self.finger.as_mut().filter(|f| f.id == id && !f.done)?;
        if !finger.panning && distance(position, finger.start) > SLOP {
            finger.panning = true;
        }
        if !finger.panning {
            return None;
        }
        let delta = point(position.x - finger.last.x, position.y - finger.last.y);
        finger.last = position;
        let position = finger.start;
        (delta != point(px(0.), px(0.))).then_some(Gesture::Scroll { position, delta })
    }

    /// A finger lifted.
    pub(crate) fn up(&mut self, id: i32, now: Instant) -> Option<Gesture> {
        let finger = self.finger.take_if(|f| f.id == id)?;
        let position = finger.start;
        if finger.panning || finger.caught {
            return Some(Gesture::Lift { position });
        }
        if finger.done {
            return Some(Gesture::Leave);
        }
        let count = match self.last_tap {
            Some((at, last))
                if now.duration_since(at) <= DOUBLE_TAP
                    && distance(last, position) <= DOUBLE_TAP_DISTANCE =>
            {
                self.last_tap = None;
                2
            }
            _ => {
                self.last_tap = Some((now, position));
                1
            }
        };
        Some(Gesture::Click { position, count })
    }

    /// Checked once `REST` after a finger went down: one still there, and not
    /// panning, is resting on something.
    pub(crate) fn rest(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_ref()?;
        let resting = !finger.panning
            && !finger.done
            && !finger.caught
            && now.saturating_duration_since(finger.down) >= REST;
        resting.then_some(Gesture::Rest {
            position: finger.start,
        })
    }

    /// Checked once `LONG_PRESS` after a finger went down: a finger still
    /// down and still is a long press.
    pub(crate) fn long_press(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_mut()?;
        if finger.panning
            || finger.done
            || finger.caught
            || now.saturating_duration_since(finger.down) < LONG_PRESS
        {
            return None;
        }
        finger.done = true;
        self.last_tap = None;
        Some(Gesture::ContextMenu {
            position: finger.start,
        })
    }

    /// The compositor took the touch over, or the touchscreen went: nothing is
    /// clicked, and what was scrolling is let go.
    pub(crate) fn cancel(&mut self) -> Option<Gesture> {
        let finger = self.finger.take()?;
        self.last_tap = None;
        Some(match finger.panning || finger.caught {
            true => Gesture::Lift {
                position: finger.start,
            },
            false => Gesture::Leave,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Gesture, LONG_PRESS, REST, Touch};
    use skaera_core::{point, px};
    use std::time::{Duration, Instant};

    #[test]
    fn a_tap_clicks_and_two_quick_taps_double_click() {
        let mut t = Touch::default();
        let now = Instant::now();
        let p = point(px(100.), px(50.));
        assert!(t.down(0, p, now));
        // A wobble within the slop is still a tap.
        assert_eq!(t.motion(0, point(px(103.), px(52.))), None);
        assert_eq!(
            t.up(0, now + Duration::from_millis(80)),
            Some(Gesture::Click { position: p, count: 1 })
        );
        t.down(0, p, now + Duration::from_millis(200));
        assert_eq!(
            t.up(0, now + Duration::from_millis(260)),
            Some(Gesture::Click { position: p, count: 2 })
        );
        // Long after: a single click again.
        t.down(0, p, now + Duration::from_secs(3));
        assert!(matches!(
            t.up(0, now + Duration::from_secs(3)),
            Some(Gesture::Click { count: 1, .. })
        ));
    }

    #[test]
    fn a_drag_scrolls_one_to_one_and_does_not_click() {
        let mut t = Touch::default();
        let now = Instant::now();
        t.down(3, point(px(200.), px(300.)), now);
        // Past the slop: scrolling follows the finger from where it went down.
        assert_eq!(
            t.motion(3, point(px(200.), px(280.))),
            Some(Gesture::Scroll {
                position: point(px(200.), px(300.)),
                delta: point(px(0.), px(-20.))
            })
        );
        assert_eq!(
            t.motion(3, point(px(200.), px(250.))),
            Some(Gesture::Scroll {
                position: point(px(200.), px(300.)),
                delta: point(px(0.), px(-30.))
            })
        );
        assert_eq!(
            t.up(3, now + Duration::from_millis(300)),
            Some(Gesture::Lift {
                position: point(px(200.), px(300.))
            })
        );
    }

    #[test]
    fn holding_still_opens_the_menu_once() {
        let mut t = Touch::default();
        let now = Instant::now();
        let p = point(px(40.), px(40.));
        t.down(1, p, now);
        assert_eq!(t.long_press(now + Duration::from_millis(100)), None);
        assert_eq!(
            t.long_press(now + LONG_PRESS),
            Some(Gesture::ContextMenu { position: p })
        );
        assert_eq!(t.long_press(now + LONG_PRESS * 2), None);
        // Lifting afterwards clicks nothing.
        assert_eq!(t.up(1, now + LONG_PRESS * 2), Some(Gesture::Leave));
        // A finger that moved isn't a long press.
        t.down(2, p, now);
        t.motion(2, point(px(40.), px(90.)));
        assert_eq!(t.long_press(now + LONG_PRESS), None);
    }

    #[test]
    fn only_the_first_finger_is_followed() {
        let mut t = Touch::default();
        let now = Instant::now();
        assert!(t.down(0, point(px(10.), px(10.)), now));
        assert!(!t.down(1, point(px(90.), px(90.)), now));
        assert_eq!(t.motion(1, point(px(90.), px(10.))), None);
        assert_eq!(t.up(1, now), None);
        assert!(t.up(0, now).is_some());
        // Cancelled by the compositor: nothing more comes of it.
        t.down(4, point(px(10.), px(10.)), now);
        assert_eq!(t.cancel(), Some(Gesture::Leave));
        assert_eq!(t.up(4, now), None);
        assert_eq!(t.cancel(), None);
        // Mid-pan, what it scrolled is let go.
        let p = point(px(10.), px(10.));
        t.down(5, p, now);
        t.motion(5, point(px(10.), px(60.)));
        assert_eq!(t.cancel(), Some(Gesture::Lift { position: p }));
    }

    #[test]
    fn a_finger_that_stops_something_moving_taps_nothing() {
        let mut t = Touch::default();
        let now = Instant::now();
        let p = point(px(40.), px(40.));
        t.down(0, p, now);
        t.caught();
        assert_eq!(t.rest(now + REST), None);
        assert_eq!(t.long_press(now + LONG_PRESS), None);
        assert_eq!(t.up(0, now), Some(Gesture::Lift { position: p }));
        // The next is a tap as ever.
        t.down(0, p, now);
        assert!(matches!(t.up(0, now), Some(Gesture::Click { count: 1, .. })));
    }

    #[test]
    fn a_finger_lights_what_it_rests_on_and_not_what_it_pans() {
        let mut t = Touch::default();
        let now = Instant::now();
        let p = point(px(40.), px(40.));
        t.down(0, p, now);
        assert_eq!(t.rest(now + REST / 2), None, "an earlier finger's timer");
        assert_eq!(t.rest(now + REST), Some(Gesture::Rest { position: p }));
        t.motion(0, point(px(40.), px(90.)));
        assert_eq!(t.rest(now + REST), None);
    }
}
