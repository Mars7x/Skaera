//! Where a scroll area is scrolled to, frame by frame.

use super::wheel_motion::{WheelMotion, on_device_pixels};
use super::ScrollHandle;
use crate::{App, Bounds, Pixels, Point, Size, px};
use std::cell::RefCell;
use std::rc::Rc;

/// A scroll area as it was laid out, and what moves it.
#[derive(Clone)]
pub(crate) struct Scrolling {
    pub offset: Rc<RefCell<Point<Pixels>>>,
    pub motion: Option<Rc<RefCell<WheelMotion>>>,
    pub handle: Option<ScrollHandle>,
    pub bounds: Bounds<Pixels>,
    /// How far it scrolls.
    pub max: Size<Pixels>,
}

impl Scrolling {
    /// Where to draw its content now, on whole device pixels, its glide or
    /// its spring taken on to this frame, how much of that is past its end,
    /// and whether they go on with the next. `to_end` puts it at its foot.
    pub fn place(&self, to_end: bool, scale: f32, cx: &App) -> (Point<Pixels>, Point<Pixels>, bool) {
        let animates = cx.animations_enabled();
        let mut more = false;
        let mut offset = self.offset.borrow_mut();
        let mut motion = self.motion.as_ref().map(|motion| motion.borrow_mut());
        // Move this frame's share of a mouse-wheel glide
        // (`super::wheel_motion`), and keep frames coming while it lasts.
        if let Some(motion) = motion.as_mut()
            && let Some(step) = motion.step_from(*offset, crate::clock::now())
        {
            offset.x += step.x;
            offset.y += step.y;
            more |= motion.is_moving();
        }
        let unclamped = *offset;

        // Clamp scroll offset in case scroll max is smaller now (e.g., if children
        // were removed or the bounds became larger).
        offset.x = offset.x.clamp(-self.max.width, px(0.));
        offset.y = match to_end {
            true => -self.max.height,
            false => offset.y.clamp(-self.max.height, px(0.)),
        };
        if let Some(motion) = motion.as_mut() {
            // Content that shrank under the offset settles it at
            // the new end over a few frames (`super::wheel_motion`).
            // With motion off it's at the end at once.
            let settling = if to_end || !animates {
                None
            } else {
                motion.settle(unclamped, *offset, self.bounds.size, crate::clock::now())
            };
            if let Some(settling) = settling {
                *offset = settling;
                more = true;
            } else if *offset != unclamped {
                // A glide that reached the end stops there, rather than
                // pressing on.
                motion.reset();
            }
        }

        let stretch = match motion.as_mut() {
            Some(motion) if animates => {
                let stretch = motion.stretch(self.bounds.size, crate::clock::now());
                more |= motion.is_pulled();
                stretch.map(|by| px((f32::from(by) * scale).round() / scale))
            }
            Some(motion) => {
                motion.unstretch();
                Point::default()
            }
            None => Point::default(),
        };
        if let Some(handle) = self.handle.as_ref() {
            handle.placed(self.bounds, self.max, stretch);
        }
        // The content is drawn on whole device pixels; the offset
        // kept stays exact (`super::wheel_motion::on_device_pixels`).
        let at = on_device_pixels(*offset, scale, self.max) + stretch;
        (at, stretch, more)
    }
}
