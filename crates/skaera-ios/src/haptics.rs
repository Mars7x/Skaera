//! What a finger feels, by the phone's own Taptic Engine.
//!
//! UIKit's generators play it, and not Core Haptics: they do nothing where iOS says so (System
//! Haptics off in Settings, a device with no engine), and need nothing started or started
//! again.

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use skaera_core::Haptic;

/// `UIImpactFeedbackStyle`: how what bumps is made.
#[derive(Clone, Copy)]
enum Made {
    Light = 0,
    Medium = 1,
    Heavy = 2,
    Soft = 3,
    Rigid = 4,
}

const ALL: [Made; 5] = [Made::Light, Made::Medium, Made::Heavy, Made::Soft, Made::Rigid];

pub struct Haptics {
    /// One of each, in order.
    impacts: [Retained<AnyObject>; 5],
    outcome: Retained<AnyObject>,
}

impl Haptics {
    pub fn new() -> Haptics {
        // SAFETY: the initialisers' own types; a window is made on the main thread.
        unsafe {
            Haptics {
                impacts: ALL.map(|made| {
                    let new: Allocated<AnyObject> =
                        msg_send![class!(UIImpactFeedbackGenerator), alloc];
                    msg_send![new, initWithStyle: made as isize]
                }),
                outcome: msg_send![class!(UINotificationFeedbackGenerator), new],
            }
        }
    }

    /// A finger landed: wakes the engine, which takes longer than a tap otherwise. It rests
    /// again by itself a second or two later.
    pub fn wake(&self) {
        // SAFETY: the method's own types.
        let _: () = unsafe { msg_send![&*self.impacts[Made::Soft as usize], prepare] };
    }

    pub fn play(&self, what: Haptic, strength: f32) {
        // Crisp for what goes by or changes over, soft for what gives under the finger, and
        // dull for what doesn't.
        let (made, strong) = match what {
            Haptic::Tick => (Made::Rigid, 0.45),
            Haptic::Press => (Made::Soft, 0.6),
            Haptic::Click => (Made::Light, 0.9),
            Haptic::Lift => (Made::Medium, 0.8),
            Haptic::Drop => (Made::Soft, 0.95),
            Haptic::Stop => (Made::Heavy, 0.45),
            // `UINotificationFeedbackType`
            Haptic::Success => return self.tell(0),
            Haptic::Warning => return self.tell(1),
            Haptic::Failure => return self.tell(2),
        };
        let strong = f64::from(strong * strength);
        // SAFETY: the method's own types, a `CGFloat` being an `f64` on iOS.
        let _: () = unsafe {
            msg_send![&*self.impacts[made as usize], impactOccurredWithIntensity: strong]
        };
        // More ticks may come long after the finger landed, as from a wheel that was flung. The
        // engine would rest by then, and each be late.
        if what == Haptic::Tick {
            let _: () = unsafe { msg_send![&*self.impacts[made as usize], prepare] };
        }
    }

    fn tell(&self, outcome: isize) {
        // SAFETY: the method's own types.
        let _: () = unsafe { msg_send![&*self.outcome, notificationOccurred: outcome] };
    }
}
