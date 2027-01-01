//! Touchscreen gestures, as the pointer input Skaera understands. Skaera
//! has no touch events of its own, so a finger is read the way touch
//! toolkits read it:
//!
//! - lifted where it went down: a click (two quick taps, a double click);
//! - moved further than `SLOP` first: a pan, scrolling the content under it
//!   one-to-one from there, as a trackpad's precise scrolling does, and
//!   flinging it on when it lifts. It scrolls what it went down on, wherever it goes;
//! - down on content still moving: stops it, and clicks nothing;
//! - landing: a button under it presses in at once, unless it's in something that
//!   scrolls;
//! - held a moment: what else is under it lights and presses in, as under a pointer's
//!   press, and lifting then clicks it;
//! - held still for `HOLD`: picks up what's under it, if that can be dragged,
//!   and moving then drags it;
//! - held still for `LONG_PRESS`: a right click, for the context menu. Moving
//!   still drags what was picked up, and the menu closes. Where there's no menu,
//!   lifting still clicks.
//!
//! A second finger pinches with the first where what's under them zooms. The
//! one left when the other lifts goes on scrolling. Anywhere else, and past
//! two, more fingers are ignored until the first lifts.

use crate::{
    Modifiers, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PinchEvent,
    Pixels, PlatformInput, Point, ScrollDelta, ScrollWheelEvent, TouchHold, TouchHoldEvent,
    TouchPhase, platform::DispatchEventResult, point, px,
};
use std::time::{Duration, Instant};

/// How far a finger may move and still tap, in logical pixels.
pub const SLOP: f32 = 8.;
/// How long a finger rests before what's under it presses in: one that's about to
/// pan has moved by then.
pub const REST: Duration = Duration::from_millis(60);
/// How long a finger held still picks up what's under it.
pub const HOLD: Duration = Duration::from_millis(300);
/// How long a finger held still opens the context menu.
pub const LONG_PRESS: Duration = Duration::from_millis(500);
/// How soon a second tap makes a double click.
pub const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(400);
/// How near a second tap must land for a double click.
const DOUBLE_TAP_DISTANCE: f32 = 40.;

/// Where the pointer Skaera follows is taken as a finger lifts, off the window: it leaves
/// nothing hovered.
pub(crate) const AWAY: Point<Pixels> = point(px(-10000.), px(-10000.));

/// Whether a synthetic pointer position signals cancellation of a touch
/// drag. Captured drags can finish outside the original control normally.
pub fn cancelled(position: Point<Pixels>) -> bool {
    position == AWAY
}

thread_local! {
    static PAN_CANCELLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// True while dispatching the end of an interrupted touchscreen pan. A
/// listener should release its hold without committing a swipe or fling.
pub fn pan_cancelled() -> bool {
    PAN_CANCELLED.get()
}

/// The nearest two fingers pinching are taken to be: closer, the smallest
/// movement would zoom a long way.
const CLOSEST: f32 = 24.;

/// What a gesture means, as pointer input ([`give`]).
// Each variant's comment covers its fields.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// A left click at a point; `count` 2 for a double tap, 3 for a third, and
    /// so on.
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
    /// A finger landed, and stopped nothing that was moving. If something there
    /// takes it at once, [`Touch::grab`] it.
    Touch { position: Point<Pixels> },
    /// A finger held still long enough to pick up what's under it. If there's
    /// something to, [`Touch::grab`] it.
    Hold { position: Point<Pixels> },
    /// A finger that picked something up set off with it, from `start`.
    Pull {
        start: Point<Pixels>,
        position: Point<Pixels>,
    },
    /// It carries it on.
    Drag { position: Point<Pixels> },
    /// It lifted, dropping it.
    Drop { position: Point<Pixels> },
    /// The touch was taken away as it dragged: nothing is dropped.
    Abandon,
    /// The finger that was scrolling, or had stopped what was moving, lifted.
    Lift { position: Point<Pixels> },
    /// The system interrupted a pan. Release its hold without a fling.
    Cancel { position: Point<Pixels> },
    /// The finger went with nothing more to do.
    Leave,
    /// Two fingers, `position` midway between them, moved by `delta` together
    /// and `scale` times as far apart. As they begin, [`Touch::unpinch`] if
    /// nothing there zooms.
    Pinch {
        position: Point<Pixels>,
        delta: Point<Pixels>,
        scale: f32,
        phase: TouchPhase,
    },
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
    /// It picked up what's under it.
    grabbed: bool,
    /// It's dragging that.
    dragging: bool,
}

/// The second finger of a pinch, and where the first has got to in it.
#[derive(Debug)]
struct Pinch {
    id: i32,
    first: Point<Pixels>,
    second: Point<Pixels>,
}

impl Pinch {
    fn middle(&self) -> Point<Pixels> {
        point(
            (self.first.x + self.second.x) / 2.,
            (self.first.y + self.second.y) / 2.,
        )
    }

    fn apart(&self) -> f32 {
        distance(self.first, self.second).max(CLOSEST)
    }

    fn still(&self, phase: TouchPhase) -> Gesture {
        Gesture::Pinch {
            position: self.middle(),
            delta: Point::default(),
            scale: 1.,
            phase,
        }
    }
}

/// The finger being followed, and the last tap, for double and triple taps.
#[derive(Debug, Default)]
pub struct Touch {
    finger: Option<Finger>,
    pinch: Option<Pinch>,
    /// When, where, and how many it made.
    last_tap: Option<(Instant, Point<Pixels>, usize)>,
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let (dx, dy) = (f32::from(a.x - b.x), f32::from(a.y - b.y));
    (dx * dx + dy * dy).sqrt()
}

impl Touch {
    /// A finger touched down. True when it's the one followed.
    pub fn down(&mut self, id: i32, position: Point<Pixels>, now: Instant) -> bool {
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
            grabbed: false,
            dragging: false,
        });
        true
    }

    /// A second finger touched down beside the one followed: they may pinch,
    /// unless that one has something in hand.
    pub fn second(&mut self, id: i32, position: Point<Pixels>) -> Option<Gesture> {
        let finger = self.finger.as_ref()?;
        if self.pinch.is_some() || finger.done || finger.grabbed || finger.dragging {
            return None;
        }
        let pinch = Pinch {
            id,
            first: finger.last,
            second: position,
        };
        let gesture = pinch.still(TouchPhase::Started);
        self.pinch = Some(pinch);
        Some(gesture)
    }

    /// Nothing under the two fingers zooms: the first goes on alone.
    pub fn unpinch(&mut self) {
        self.pinch = None;
    }

    /// Where the finger that was scrolling went down, once it pinches.
    pub fn scrolled_from(&self) -> Option<Point<Pixels>> {
        self.pinch.as_ref()?;
        let finger = self.finger.as_ref()?;
        finger.panning.then_some(finger.start)
    }

    /// The finger that just went down stopped something moving.
    pub fn caught(&mut self) {
        if let Some(finger) = self.finger.as_mut() {
            finger.caught = true;
        }
    }

    /// What came of a gesture ([`give`]).
    pub fn answered(&mut self, gesture: Gesture, taken: bool) {
        match gesture {
            Gesture::Rest { .. } | Gesture::Hold { .. } | Gesture::Touch { .. } if taken => self.grab(),
            Gesture::Pull { .. } if !taken => self.let_go(),
            Gesture::Pinch {
                phase: TouchPhase::Started,
                ..
            } if !taken => self.unpinch(),
            Gesture::ContextMenu { .. } if !taken => self.nothing_opened(),
            _ => {}
        }
    }

    /// The finger picked up what's under it, held still or as it landed.
    pub fn grab(&mut self) {
        if let Some(finger) = self.finger.as_mut() {
            finger.grabbed = true;
        }
    }

    /// What the finger picked up didn't come: it does nothing more.
    pub fn let_go(&mut self) {
        if let Some(finger) = self.finger.as_mut() {
            finger.grabbed = false;
            finger.dragging = false;
            finger.done = true;
        }
    }

    /// Nothing opened under the finger held still: it goes on, and clicks what
    /// it's on as it lifts.
    pub fn nothing_opened(&mut self) {
        if let Some(finger) = self.finger.as_mut() {
            finger.done = false;
        }
    }

    /// Whether a finger is down and followed.
    pub fn following(&self) -> bool {
        self.finger.is_some()
    }

    /// Whether the finger is dragging something.
    pub fn dragging(&self) -> bool {
        self.finger.as_ref().is_some_and(|finger| finger.dragging)
    }

    /// The compositor carries on the drag: the finger is its own now.
    pub fn hand_over(&mut self) {
        self.finger = None;
        self.last_tap = None;
    }

    /// A finger moved.
    pub fn motion(&mut self, id: i32, position: Point<Pixels>) -> Option<Gesture> {
        if let (Some(pinch), Some(finger)) = (self.pinch.as_mut(), self.finger.as_ref()) {
            let (middle, apart) = (pinch.middle(), pinch.apart());
            if id == finger.id {
                pinch.first = position;
            } else if id == pinch.id {
                pinch.second = position;
            } else {
                return None;
            }
            return Some(Gesture::Pinch {
                position: pinch.middle(),
                delta: pinch.middle() - middle,
                scale: pinch.apart() / apart,
                phase: TouchPhase::Moved,
            });
        }
        let finger = self.finger.as_mut().filter(|f| f.id == id)?;
        if finger.dragging {
            finger.last = position;
            return Some(Gesture::Drag { position });
        }
        if finger.grabbed && distance(position, finger.start) > SLOP {
            finger.dragging = true;
            finger.last = position;
            self.last_tap = None;
            let start = finger.start;
            return Some(Gesture::Pull { start, position });
        }
        if finger.done || finger.grabbed {
            return None;
        }
        if !finger.panning && distance(position, finger.start) > SLOP {
            finger.panning = true;
            // What it scrolls goes on from here, rather than jump by what it took to
            // tell this from a tap.
            let gone = SLOP / distance(position, finger.start);
            finger.last = finger.start + (position - finger.start).map(|by| by * gone);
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
    pub fn up(&mut self, id: i32, now: Instant) -> Option<Gesture> {
        if let (Some(pinch), Some(finger)) = (self.pinch.as_ref(), self.finger.as_mut()) {
            if id != finger.id && id != pinch.id {
                return None;
            }
            // The other one scrolls on from where it is.
            (finger.id, finger.last) = match id == finger.id {
                true => (pinch.id, pinch.second),
                false => (finger.id, pinch.first),
            };
            (finger.start, finger.panning) = (finger.last, true);
            let gesture = pinch.still(TouchPhase::Ended);
            (self.pinch, self.last_tap) = (None, None);
            return Some(gesture);
        }
        let finger = self.finger.take_if(|f| f.id == id)?;
        let position = finger.start;
        if finger.dragging {
            return Some(Gesture::Drop {
                position: finger.last,
            });
        }
        if finger.panning || finger.caught {
            return Some(Gesture::Lift { position });
        }
        if finger.done {
            return Some(Gesture::Leave);
        }
        let count = match self.last_tap {
            Some((at, last, count))
                if finger.down.saturating_duration_since(at) < DOUBLE_CLICK_INTERVAL
                    && distance(last, position) <= DOUBLE_TAP_DISTANCE =>
            {
                count + 1
            }
            _ => 1,
        };
        self.last_tap = Some((now, position, count));
        Some(Gesture::Click { position, count })
    }

    /// Checked once `REST` after a finger went down: one still there, and not
    /// panning, is resting on something.
    pub fn rest(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_ref()?;
        let resting = !finger.panning
            && !finger.dragging
            && self.pinch.is_none()
            && !finger.done
            && !finger.caught
            && now.saturating_duration_since(finger.down) >= REST;
        resting.then_some(Gesture::Rest {
            position: finger.start,
        })
    }

    /// Checked once `HOLD` after a finger went down: a finger still down and
    /// still picks up what's under it.
    pub fn hold(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_ref()?;
        let held = !finger.panning
            && !finger.dragging
            && self.pinch.is_none()
            && !finger.done
            && !finger.caught
            && now.saturating_duration_since(finger.down) >= HOLD;
        held.then_some(Gesture::Hold {
            position: finger.start,
        })
    }

    /// Checked once `LONG_PRESS` after a finger went down: a finger still
    /// down and still is a long press.
    pub fn long_press(&mut self, now: Instant) -> Option<Gesture> {
        let finger = self.finger.as_mut()?;
        if finger.panning
            || finger.done
            || finger.caught
            || finger.dragging
            || self.pinch.is_some()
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
    pub fn cancel(&mut self) -> Option<Gesture> {
        let finger = self.finger.take()?;
        self.last_tap = None;
        if let Some(pinch) = self.pinch.take() {
            return Some(pinch.still(TouchPhase::Ended));
        }
        if finger.dragging {
            return Some(Gesture::Abandon);
        }
        Some(match finger.panning || finger.caught {
            true => Gesture::Cancel {
                position: finger.start,
            },
            false => Gesture::Leave,
        })
    }
}

/// Gives a window `gesture`, as the pointer input it means. `window` takes
/// each input and says what came of it. Whether something was there to pick
/// up, came with the finger, or opened: tell [`Touch::answered`].
pub fn give(
    gesture: Gesture,
    modifiers: Modifiers,
    give: impl Fn(PlatformInput) -> DispatchEventResult,
) -> bool {
    let window = |input| give(input).default_prevented;
    let at = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        })
    };
    let drag = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        })
    };
    let hold = |position, phase| PlatformInput::TouchHold(TouchHoldEvent { position, phase });
    let press = |position, button, click_count| {
        [
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            }),
        ]
    };
    let scroll = |position, delta, touch_phase| {
        PlatformInput::ScrollWheel(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(delta),
            modifiers,
            touch_phase,
        })
    };
    let away = AWAY;
    let leave = || {
        window(at(away));
        window(PlatformInput::MouseExited(MouseExitEvent {
            position: away,
            pressed_button: None,
            modifiers,
        }));
    };
    match gesture {
        Gesture::Click { position, count } => {
            window(at(position));
            for input in press(position, MouseButton::Left, count) {
                window(input);
            }
            leave();
        }
        Gesture::Scroll { position, delta } => {
            window(scroll(position, delta, TouchPhase::Moved));
            // What goes by under the finger doesn't light.
            window(PlatformInput::MouseExited(MouseExitEvent {
                position,
                pressed_button: None,
                modifiers,
            }));
        }
        Gesture::Lift { position } | Gesture::Cancel { position } => {
            // Keep the ordinary Ended event for listeners that only clean up.
            // Limit the distinction to synchronous delivery, including nested input.
            let was = PAN_CANCELLED.replace(matches!(gesture, Gesture::Cancel { .. }));
            let restore = crate::util::defer(move || PAN_CANCELLED.set(was));
            window(scroll(position, Point::default(), TouchPhase::Ended));
            drop(restore);
            leave();
        }
        Gesture::Touch { position } => {
            return window(hold(position, TouchHold::Touched));
        }
        Gesture::Rest { position } => {
            window(at(position));
            return window(hold(position, TouchHold::Rested));
        }
        Gesture::Leave => leave(),
        Gesture::Pinch {
            position,
            delta,
            scale,
            phase,
        } => {
            let taken = window(PlatformInput::Pinch(PinchEvent {
                position,
                scale,
                delta,
                phase,
                modifiers,
            }));
            // Nor does what's under a pinch.
            window(PlatformInput::MouseExited(MouseExitEvent {
                position,
                pressed_button: None,
                modifiers,
            }));
            return taken;
        }
        Gesture::Hold { position } => {
            return window(hold(position, TouchHold::Held));
        }
        Gesture::Pull { start, position } => {
            window(hold(start, TouchHold::Pulled));
            window(at(start));
            let [down, _] = press(start, MouseButton::Left, 1);
            window(down);
            if window(drag(position)) {
                return true;
            }
            // Nothing came: let go where there's nothing to click.
            let [_, up] = press(away, MouseButton::Left, 1);
            window(drag(away));
            window(up);
            leave();
        }
        Gesture::Drag { position } => {
            window(drag(position));
        }
        Gesture::Drop { position } => {
            let [_, up] = press(position, MouseButton::Left, 1);
            window(up);
            leave();
        }
        Gesture::Abandon => {
            let [_, up] = press(away, MouseButton::Left, 1);
            window(drag(away));
            window(up);
            leave();
        }
        Gesture::ContextMenu { position } => {
            window(at(position));
            // A menu takes the press that opens it.
            let [down, up] = press(position, MouseButton::Right, 1);
            let opened = !give(down).propagate;
            window(up);
            if opened {
                window(hold(position, TouchHold::Opened));
            }
            return opened;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Gesture, HOLD, LONG_PRESS, REST, Touch};
    use crate::{TouchPhase, point, px};
    use std::time::{Duration, Instant};

    #[test]
    fn quick_taps_in_one_place_are_counted() {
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
        t.down(0, p, now + Duration::from_millis(400));
        assert_eq!(
            t.up(0, now + Duration::from_millis(460)),
            Some(Gesture::Click { position: p, count: 3 })
        );
        // It's how long the finger was away that counts, not how long it stayed.
        t.down(0, p, now + Duration::from_millis(840));
        assert!(matches!(
            t.up(0, now + Duration::from_millis(1080)),
            Some(Gesture::Click { count: 4, .. })
        ));
        // Long after: a single click again.
        t.down(0, p, now + Duration::from_secs(3));
        assert!(matches!(
            t.up(0, now + Duration::from_secs(3)),
            Some(Gesture::Click { count: 1, .. })
        ));
    }

    #[test]
    fn a_finger_is_followed_from_when_it_goes_down_until_it_goes() {
        let mut t = Touch::default();
        let now = Instant::now();
        let p = point(px(100.), px(50.));
        assert!(!t.following());
        t.down(0, p, now);
        t.hold(now + HOLD);
        t.grab();
        t.long_press(now + LONG_PRESS);
        assert!(t.following(), "held still, its menu open");
        t.up(0, now + LONG_PRESS);
        assert!(!t.following());
        t.down(1, p, now);
        t.hand_over();
        assert!(!t.following(), "the compositor has it");
    }

    #[test]
    fn a_drag_scrolls_one_to_one_and_does_not_click() {
        let mut t = Touch::default();
        let now = Instant::now();
        t.down(3, point(px(200.), px(300.)), now);
        // Past the slop: scrolling follows the finger from there.
        assert_eq!(
            t.motion(3, point(px(200.), px(280.))),
            Some(Gesture::Scroll {
                position: point(px(200.), px(300.)),
                delta: point(px(0.), px(-12.))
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
        // Unless there was no menu to open.
        t.down(1, p, now);
        t.long_press(now + LONG_PRESS);
        t.nothing_opened();
        assert_eq!(
            t.up(1, now + LONG_PRESS * 2),
            Some(Gesture::Click { position: p, count: 1 })
        );
        // A finger that moved isn't a long press.
        t.down(2, p, now);
        t.motion(2, point(px(40.), px(90.)));
        assert_eq!(t.long_press(now + LONG_PRESS), None);
    }

    #[test]
    fn timers_do_not_move_an_immediate_drag_back_to_its_start() {
        let at = |x, y| point(px(x), px(y));
        let mut touch = Touch::default();
        let now = Instant::now();
        touch.down(0, at(10., 10.), now);
        touch.grab();
        assert!(matches!(touch.motion(0, at(10., 70.)), Some(Gesture::Pull { .. })));
        assert_eq!(touch.rest(now + REST), None);
        assert_eq!(touch.hold(now + HOLD), None);
    }

    #[test]
    fn what_a_finger_holds_it_drags_menu_or_not() {
        let now = Instant::now();
        let start = point(px(40.), px(40.));
        let near = point(px(44.), px(42.));
        let away = point(px(40.), px(90.));
        for menu in [false, true] {
            let mut t = Touch::default();
            t.down(0, start, now);
            assert_eq!(t.hold(now + HOLD / 2), None, "an earlier finger's timer");
            assert_eq!(t.hold(now + HOLD), Some(Gesture::Hold { position: start }));
            t.grab();
            if menu {
                let opened = Some(Gesture::ContextMenu { position: start });
                assert_eq!(t.long_press(now + LONG_PRESS), opened);
            }
            // A wobble is still a hold.
            assert_eq!(t.motion(0, near), None);
            let position = away;
            assert_eq!(t.motion(0, away), Some(Gesture::Pull { start, position }));
            assert!(t.dragging());
            assert_eq!(t.long_press(now + LONG_PRESS), None);
            assert_eq!(t.motion(0, near), Some(Gesture::Drag { position: near }));
            assert_eq!(t.up(0, now), Some(Gesture::Drop { position: near }));
        }
        // Nothing there to drag: it scrolls as ever.
        let mut t = Touch::default();
        t.down(0, start, now);
        t.hold(now + HOLD);
        assert!(matches!(t.motion(0, away), Some(Gesture::Scroll { .. })));
        // Held a while and lifted, it's still a tap.
        let mut t = Touch::default();
        t.down(0, start, now);
        t.grab();
        assert!(matches!(t.up(0, now + HOLD), Some(Gesture::Click { .. })));
    }

    #[test]
    fn a_drag_taken_away_drops_nothing() {
        let now = Instant::now();
        let (start, away) = (point(px(40.), px(40.)), point(px(40.), px(90.)));
        let mut t = Touch::default();
        t.down(0, start, now);
        t.grab();
        t.motion(0, away);
        assert_eq!(t.cancel(), Some(Gesture::Abandon));
        // The compositor's own drag: the next finger is a new one.
        t.down(0, start, now);
        t.grab();
        t.motion(0, away);
        t.hand_over();
        assert_eq!(t.up(0, now), None);
        assert!(t.down(1, start, now));
        // Nothing came of it: the rest of the touch does nothing.
        t.grab();
        t.motion(1, away);
        t.let_go();
        assert_eq!(t.motion(1, start), None);
        assert_eq!(t.up(1, now), Some(Gesture::Leave));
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
        assert_eq!(t.cancel(), Some(Gesture::Cancel { position: p }));
        assert_eq!(t.up(5, now), None);
    }

    #[test]
    fn only_the_interrupted_pan_ends_cancelled() {
        let position = point(px(12.), px(40.));
        for gesture in [Gesture::Cancel { position }, Gesture::Lift { position }] {
            let seen = std::cell::Cell::new(None);
            super::give(gesture, Default::default(), |input| {
                if let crate::PlatformInput::ScrollWheel(event) = input {
                    assert_eq!(event.touch_phase, TouchPhase::Ended);
                    assert_eq!(event.position, position);
                    seen.set(Some(super::pan_cancelled()));
                } else {
                    assert!(!super::pan_cancelled());
                }
                Default::default()
            });
            assert_eq!(seen.get(), Some(matches!(gesture, Gesture::Cancel { .. })));
            assert!(!super::pan_cancelled());
        }
    }

    #[test]
    fn two_fingers_pinch_and_the_one_left_scrolls_on() {
        let at = |x, y| point(px(x), px(y));
        let now = Instant::now();
        let pinch = |position, delta, scale, phase| {
            Some(Gesture::Pinch {
                position,
                delta,
                scale,
                phase,
            })
        };
        let still = at(0., 0.);
        let mut t = Touch::default();
        t.down(0, at(100., 100.), now);
        assert!(!t.down(1, at(200., 100.), now));
        assert_eq!(
            t.second(1, at(200., 100.)),
            pinch(at(150., 100.), still, 1., TouchPhase::Started)
        );
        // Neither lights, picks up nor opens anything.
        assert_eq!(t.rest(now + REST), None);
        assert_eq!(t.hold(now + HOLD), None);
        assert_eq!(t.long_press(now + LONG_PRESS), None);
        assert_eq!(
            t.motion(1, at(300., 100.)),
            pinch(at(200., 100.), at(50., 0.), 2., TouchPhase::Moved)
        );
        assert_eq!(t.motion(2, at(0., 0.)), None, "a third finger");
        // The first lifts; the second goes on from where it is.
        assert_eq!(
            t.up(0, now),
            pinch(at(200., 100.), still, 1., TouchPhase::Ended)
        );
        assert_eq!(
            t.motion(1, at(300., 90.)),
            Some(Gesture::Scroll {
                position: at(300., 100.),
                delta: at(0., -10.)
            })
        );
        assert!(matches!(t.up(1, now), Some(Gesture::Lift { .. })));
        // Where nothing zooms, the first scrolls as if it were alone.
        t.down(0, at(100., 100.), now);
        t.second(1, at(200., 100.));
        t.unpinch();
        assert_eq!(t.motion(1, at(300., 100.)), None);
        assert!(matches!(t.motion(0, at(100., 50.)), Some(Gesture::Scroll { .. })));
        // Taken away by the compositor.
        assert!(t.second(1, at(200., 100.)).is_some());
        assert!(matches!(
            t.cancel(),
            Some(Gesture::Pinch {
                phase: TouchPhase::Ended,
                ..
            })
        ));
        assert!(!t.following());
        // One that holds something has it, and a second finger does nothing.
        t.down(0, at(100., 100.), now);
        assert!(t.hold(now + HOLD).is_some());
        t.grab();
        assert_eq!(t.second(1, at(200., 100.)), None);
        assert!(matches!(t.motion(0, at(100., 50.)), Some(Gesture::Pull { .. })));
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
    fn claiming_a_rest_turns_the_next_motion_into_a_pull() {
        let mut t = Touch::default();
        let now = Instant::now();
        t.down(0, point(px(40.), px(40.)), now);
        let rest = t.rest(now + REST).unwrap();
        let taken = super::give(rest, Default::default(), |input| super::DispatchEventResult {
            default_prevented: matches!(input, crate::PlatformInput::TouchHold(event)
                if event.phase == crate::TouchHold::Rested),
            ..Default::default()
        });
        t.answered(rest, taken);
        assert!(matches!(t.motion(0, point(px(40.), px(90.))), Some(Gesture::Pull { .. })));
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
