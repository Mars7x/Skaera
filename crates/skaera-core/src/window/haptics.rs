//! What a finger feels as it uses the app.
//!
//! A widget or an app says what happened ([`Haptic`]), and the platform makes that felt as its
//! hardware can. What holds for all of them is here:
//!
//! - Only a finger feels anything: nothing is played while a mouse was used last.
//! - Two at once would be a buzz. One that comes on the heels of another is left out, unless it
//!   matters more.
//! - Ticks that come fast, as a wheel's do when it's flung, are fainter.

use super::Window;
use std::time::{Duration, Instant};

/// Something a finger is to feel, named for what happened and not for how it feels: that's the
/// platform's to choose. [`Window::haptic`] plays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    /// One of several went by: a wheel's row, a page, a tab that's slid over.
    Tick,
    /// A button went in under the finger.
    Press,
    /// Something changed over to another state: a switch, a tick box, the tab that's shown.
    Click,
    /// Something came up into the hand: a row to drag, or a menu that a hold opened.
    Lift,
    /// It was set down.
    Drop,
    /// It goes no further: the end of a slider, or of a row of tabs.
    Stop,
    /// What was asked for is done.
    Success,
    /// Something needs care, such as a question before what can't be undone.
    Warning,
    /// What was asked for couldn't be done.
    Failure,
}

impl Haptic {
    /// How much it matters: one that matters more is felt however soon it comes.
    fn matters(self) -> u8 {
        match self {
            Haptic::Tick => 0,
            Haptic::Press | Haptic::Stop => 1,
            Haptic::Click | Haptic::Lift | Haptic::Drop => 2,
            Haptic::Success | Haptic::Warning | Haptic::Failure => 3,
        }
    }
}

/// Closer than this, two feel like one that's smeared.
const APART: Duration = Duration::from_millis(32);
/// Ticks further apart than this are as strong as they come, and those that are as close as may
/// be have `FAINTEST` of that.
const UNHURRIED: Duration = Duration::from_millis(130);
const FAINTEST: f32 = 0.45;

/// The last one a window played.
#[derive(Default)]
pub(super) struct Haptics {
    last: Option<(Instant, Haptic)>,
}

impl Haptics {
    /// How strongly to play `what` at `now`, of how strong it is by itself; `None` if it's to
    /// be left out.
    fn next(&mut self, what: Haptic, now: Instant) -> Option<f32> {
        let mut strength = 1.;
        if let Some((at, last)) = self.last {
            let since = now.saturating_duration_since(at);
            if since < APART && what.matters() <= last.matters() {
                return None;
            }
            if what == Haptic::Tick && last == Haptic::Tick && since < UNHURRIED {
                let slow = (since - APART).as_secs_f32() / (UNHURRIED - APART).as_secs_f32();
                strength = FAINTEST + (1. - FAINTEST) * slow;
            }
        }
        self.last = Some((now, what));
        Some(strength)
    }
}

impl Window {
    /// Has the finger that's on the app, or was last, feel `what`. Nothing, if a mouse was used
    /// since, or where the device or its settings have none.
    ///
    /// Skaera's widgets do so by themselves. An app only has to for what it alone knows, such as
    /// how something it was asked for turned out ([`Haptic::Success`], [`Haptic::Failure`]).
    pub fn haptic(&mut self, what: Haptic) {
        self.haptic_of(what, 1.);
    }

    /// The same at `strength`, from 0 to 1, of how strong it is.
    pub fn haptic_of(&mut self, what: Haptic, strength: f32) {
        if !self.touched {
            return;
        }
        // The real time: how close two feel has nothing to do with how motion is drawn.
        if let Some(share) = self.haptics.next(what, Instant::now()) {
            self.platform_window.haptic(what, (strength * share).clamp(0., 1.));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Empty, TestAppContext, TouchHold, TouchHoldEvent, point, px};

    #[test]
    fn two_at_once_are_one() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut haptics = Haptics::default();
        assert_eq!(haptics.next(Haptic::Press, start), Some(1.));
        assert_eq!(haptics.next(Haptic::Tick, start + ms(10)), None);
        assert_eq!(haptics.next(Haptic::Press, start + ms(20)), None);
        // It matters more.
        assert_eq!(haptics.next(Haptic::Click, start + ms(20)), Some(1.));
        assert_eq!(haptics.next(Haptic::Press, start + ms(60)), Some(1.));
    }

    #[test]
    fn ticks_that_come_fast_are_fainter() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut haptics = Haptics::default();
        assert_eq!(haptics.next(Haptic::Tick, start), Some(1.));
        let fast = haptics.next(Haptic::Tick, start + ms(40)).unwrap();
        let slower = haptics.next(Haptic::Tick, start + ms(120)).unwrap();
        assert!(FAINTEST < fast && fast < slower && slower < 1., "{fast} {slower}");
        assert_eq!(haptics.next(Haptic::Tick, start + ms(400)), Some(1.));
    }

    #[crate::test]
    fn only_a_finger_feels_anything(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Empty);
        let position = point(px(10.), px(10.));
        cx.update(|window, _| window.haptic(Haptic::Click));
        assert_eq!(cx.haptics(), []);
        cx.simulate_event(TouchHoldEvent { position, phase: TouchHold::Touched });
        cx.update(|window, _| window.haptic(Haptic::Click));
        assert_eq!(cx.haptics(), [Haptic::Click]);
        cx.simulate_event(crate::MouseExitEvent {
            position,
            pressed_button: None,
            modifiers: Default::default(),
        });
        cx.simulate_mouse_move(position, None, Default::default());
        cx.update(|window, _| window.haptic(Haptic::Success));
        assert_eq!(cx.haptics(), [], "a mouse was used since");
    }
}
