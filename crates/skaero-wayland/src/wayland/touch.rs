//! Touchscreen gestures, as the pointer input Skaero understands. Skaero
//! has no touch events of its own, so a finger is read the way touch
//! toolkits read it:
//!
//! - lifted where it went down: a click (two quick taps, a double click);
//! - moved further than `SLOP` first: a pan, scrolling the content under it
//!   one-to-one, as a trackpad's precise scrolling does;
//! - held still for `LONG_PRESS`: a right click, for the context menu.
//!
//! Only the first finger down is followed; others are ignored until it lifts.

use skaero_core::{Pixels, Point, point, px};
use std::time::{Duration, Instant};

/// How far a finger may move and still tap, in logical pixels.
pub(crate) const SLOP: f32 = 8.;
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
    /// down and right, as the finger moves).
    Scroll {
        position: Point<Pixels>,
        delta: Point<Pixels>,
    },
    /// A right click, for the context menu.
    ContextMenu { position: Point<Pixels> },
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
        });
        true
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
        (delta != point(px(0.), px(0.))).then_some(Gesture::Scroll { position, delta })
    }

    /// A finger lifted.
    pub(crate) fn up(&mut self, id: i32, now: Instant) -> Option<Gesture> {
        let finger = self.finger.take_if(|f| f.id == id)?;
        if finger.panning || finger.done {
            return None;
        }
        let position = finger.start;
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

    /// Checked once `LONG_PRESS` after a finger went down: a finger still
    /// down and still is a long press.
    pub(crate) fn long_press(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_mut()?;
        if finger.panning || finger.done || now.duration_since(finger.down) < LONG_PRESS {
            return None;
        }
        finger.done = true;
        self.last_tap = None;
        Some(Gesture::ContextMenu {
            position: finger.start,
        })
    }

    /// The compositor took the touch over: forget it.
    pub(crate) fn cancel(&mut self) {
        self.finger = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Gesture, LONG_PRESS, Touch};
    use skaero_core::{point, px};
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
                position: point(px(200.), px(280.)),
                delta: point(px(0.), px(-20.))
            })
        );
        assert_eq!(
            t.motion(3, point(px(200.), px(250.))),
            Some(Gesture::Scroll {
                position: point(px(200.), px(250.)),
                delta: point(px(0.), px(-30.))
            })
        );
        assert_eq!(t.up(3, now + Duration::from_millis(300)), None);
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
        assert_eq!(t.up(1, now + LONG_PRESS * 2), None);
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
        t.cancel();
        assert_eq!(t.up(4, now), None);
    }
}
