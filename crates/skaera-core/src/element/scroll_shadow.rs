//! A shadow falling from an edge of a scrolled area, cast only while content
//! has scrolled beneath them. [`scroll_shadow`] draws it as a gradient from
//! `color` to clear, whole as soon as the area has scrolled past that edge,
//! easing in and out over [`SHADOW_FADE`], so it doesn't flicker as content
//! crosses the edge. Place and size it as any element: absolutely, a few
//! points tall, along the edge of a `relative` container over the scrolled
//! area.

use crate::{
    Background, Canvas, ElementId, Hsla, ScrollHandle, canvas, fill, linear_color_stop,
    linear_gradient,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long the shadow takes to come or go.
pub const SHADOW_FADE: Duration = Duration::from_millis(240);

/// How far content must be scrolled past the edge for the shadow to show
/// whole: at once, so content the edge cuts across (a rounded card's top)
/// reads as passing under it, not as cut square. The fade over [`SHADOW_FADE`]
/// keeps it from flickering on.
const FULL_AT: f32 = 2.;

/// The edge of a scrolled area a [`scroll_shadow`] falls from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowEdge {
    /// The top, under a header: shows once the area is scrolled down.
    Top,
    /// The bottom, over a footer: shows while there's more beneath.
    Bottom,
}

/// A shadow falling from `edge` of the area `scroll` scrolls, darkest
/// (`color`) at the edge and clear at the element's far side.
pub fn scroll_shadow(
    id: impl Into<ElementId>,
    scroll: ScrollHandle,
    edge: ShadowEdge,
    color: Hsla,
) -> Canvas<()> {
    scroll_shadow_with_gradient(id, scroll, edge, edge.gradient(color))
}

impl ShadowEdge {
    /// The feather at full strength, fading into the page from this edge.
    pub fn gradient(self, color: Hsla) -> Background {
        linear_gradient(
            if self == Self::Top { 180. } else { 0. },
            linear_color_stop(color, 0.),
            linear_color_stop(Hsla { a: 0., ..color }, 1.),
        )
    }
}

/// A scroll shadow with a prepared gradient, for example one dithered
/// for the colour of the rows scrolling under the header.
pub fn scroll_shadow_with_gradient(
    id: impl Into<ElementId>,
    scroll: ScrollHandle,
    edge: ShadowEdge,
    gradient: Background,
) -> Canvas<()> {
    let id = id.into();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let animate = cx.animations_enabled();
            let fade = window.with_global_id(id, |global, window| {
                window.with_element_state(global, |fade: Option<Rc<Cell<Option<Fade>>>>, _| {
                    let fade = fade.unwrap_or_default();
                    (fade.clone(), fade)
                })
            });
            let follows = scroll.clone();
            window.follow_scroll(&follows, move |shapes| {
                let target = scroll_shadow_strength(&scroll, edge);
                let mut now = fade.get().filter(|_| animate).unwrap_or(Fade::at(target));
                now.head_for(target);
                fade.set(Some(now));
                let (strength, moving) = now.now();
                if strength > 0.001 {
                    shapes.paint_quad(fill(bounds, gradient.opacity(strength)));
                }
                moving
            });
        },
    )
}

/// How much of a [`scroll_shadow`] falls from `edge` of the area `scroll`
/// scrolls once it has come or gone: 0 for none, to 1.
pub fn scroll_shadow_strength(scroll: &ScrollHandle, edge: ShadowEdge) -> f32 {
    target(depth(scroll, edge))
}

/// How far content is past the edge.
fn depth(scroll: &ScrollHandle, edge: ShadowEdge) -> f32 {
    let scrolled = -f32::from(scroll.offset_now().y);
    match edge {
        ShadowEdge::Top => scrolled,
        ShadowEdge::Bottom => f32::from(scroll.max_offset().height) - scrolled,
    }
}

/// How strong the shadow should be with content `depth` past the edge: a
/// smooth step from none at the edge to whole at [`FULL_AT`].
fn target(depth: f32) -> f32 {
    let t = (depth / FULL_AT).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A strength on its way to a target.
#[derive(Clone, Copy)]
struct Fade {
    from: f32,
    to: f32,
    start: Instant,
}

impl Fade {
    fn at(value: f32) -> Fade {
        Fade {
            from: value,
            to: value,
            start: crate::clock::now(),
        }
    }

    fn head_for(&mut self, to: f32) {
        if self.to != to {
            self.from = self.now().0;
            self.to = to;
            self.start = crate::clock::now();
        }
    }

    /// Where it is, and whether it's still moving (cubic ease out).
    fn now(&self) -> (f32, bool) {
        if self.from == self.to {
            return (self.to, false);
        }
        let t = (crate::clock::elapsed(self.start).as_secs_f32() / SHADOW_FADE.as_secs_f32()).clamp(0., 1.);
        let eased = 1. - (1. - t).powi(3);
        (self.from + (self.to - self.from) * eased, t < 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shadow_grows_with_what_has_scrolled_past_the_edge() {
        assert_eq!(target(0.), 0.);
        assert_eq!(target(-10.), 0.);
        assert!(target(0.5) > 0. && target(0.5) < 0.5);
        // A small scroll shows it whole.
        assert_eq!(target(6.), 1.);
        assert_eq!(target(FULL_AT), 1.);
        assert_eq!(target(500.), 1.);
    }

    #[test]
    fn a_new_target_is_eased_to_from_where_it_is() {
        let mut fade = Fade::at(0.);
        assert_eq!(fade.now(), (0., false));
        fade.head_for(1.);
        let (now, moving) = fade.now();
        assert!(moving && now < 0.5, "{now}");
    }
}
