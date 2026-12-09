//! A clamp, as libadwaita's `AdwClamp`: a column at most so wide, centred
//! in the room it's given, so text never runs from edge to edge of a wide
//! window. Preferences, About and empty pages sit in one.
//!
//! Given the room it has ([`Clamp::within`]), it tightens as libadwaita's
//! does: as wide as the room up to the tightening threshold, then growing
//! more slowly than the room, reaching its maximum only when the room is
//! well past it. Without, it's the room's width up to its maximum.
//!
//! It isn't heard by screen readers itself, and has no keys.

use skaera::prelude::*;
use skaera::{AnyElement, App, Window, div, px};

/// A clamp's maximum width when the app gives none: libadwaita's 600.
pub const MAXIMUM: f32 = 600.;
/// Where it starts to tighten when the app gives none: libadwaita's 400.
pub const TIGHTENING: f32 = 400.;

/// A clamp: `Clamp::new().child(..)`.
#[derive(IntoElement)]
pub struct Clamp {
    maximum: f32,
    tightening: f32,
    within: Option<f32>,
    children: Vec<AnyElement>,
}

impl Default for Clamp {
    fn default() -> Self {
        Clamp::new()
    }
}

impl Clamp {
    pub fn new() -> Self {
        Clamp {
            maximum: MAXIMUM,
            tightening: TIGHTENING,
            within: None,
            children: Vec::new(),
        }
    }

    /// The widest the column grows.
    pub fn maximum_size(mut self, maximum: f32) -> Self {
        self.maximum = maximum;
        self
    }

    /// The width from which the column grows more slowly than its room.
    pub fn tightening_threshold(mut self, tightening: f32) -> Self {
        self.tightening = tightening;
        self
    }

    /// The room the clamp has across, for it to tighten as libadwaita's.
    pub fn within(mut self, width: f32) -> Self {
        self.within = Some(width);
        self
    }

    /// Adds `child` to the column.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// The column's width in `room` points, as libadwaita's `AdwClamp`
    /// works it out: the room itself up to the threshold, then easing from
    /// there toward the maximum.
    pub fn width_in(&self, room: f32) -> f32 {
        let (lower, upper) = (self.tightening.min(self.maximum), self.maximum);
        if room <= lower {
            return room;
        }
        if room >= upper + (upper - lower) * 2. {
            return upper;
        }
        // libadwaita's: a cubic ease from the threshold to the maximum, over
        // three times the gap between them.
        let span = (upper - lower) * 3.;
        let progress = ((room - lower) / span).clamp(0., 1.);
        let eased = 1. - (1. - progress).powi(3);
        (lower + (upper - lower) * eased).min(room)
    }
}

impl RenderOnce for Clamp {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let width = self.within.map(|room| self.width_in(room));
        div().w_full().flex().justify_center().child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .map(|column| match width {
                    Some(width) => column.max_w(px(width)),
                    None => column.max_w(px(self.maximum)),
                })
                .children(self.children),
        )
    }
}
