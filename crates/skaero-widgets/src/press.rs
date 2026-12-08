//! How a button answers the pointer: its fill lightens under the pointer
//! over [`motion::HOVER_IN`] and back over [`motion::HOVER_OUT`], while a
//! press fades in and out over [`motion::QUICK`]. A button that stands out
//! (an accent button, a pill or a tab) springs as well. A button paints its
//! fill with [`press_fill`] rather than as a background, so the fill can
//! move while the label stays put (Skaero can't scale an element and its
//! text).
//!
//! The press follows Aera's press spring (`aera-core`'s `item_press`): the
//! fill presses in, critically damped, and holds while the button is down;
//! every click holds at least 70 ms, so a quick one shows too. Let go, it
//! springs back past its size a little and settles, where Aera's file tiles
//! settle without one: a button is a solid shape, with no picture to wobble.

use crate::motion::{self, ColourFade};
use skaero::{
    BorderStyle, Bounds, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, Styled, canvas, point, px, quad, size, transparent_black,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far a press shrinks the fill.
const DEPTH: f32 = 0.06;
/// How fast it presses in: critically damped, as Aera's.
const PRESS_RATE: f32 = 65.;
/// Every click presses in for at least this long before springing back.
const MIN_PRESS: f32 = 0.07;
/// The spring back: a damping ratio near 0.5, overshooting a little.
const RELEASE_DECAY: f32 = 14.;
const RELEASE_FREQUENCY: f32 = 26.;

/// A button's fill: at rest, under the pointer, and while pressed.
#[derive(Clone, Copy, Debug)]
pub struct Fill {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    /// The corner radius; a pill's is half its height.
    pub radius: f32,
    /// Whether a press springs the fill: the accent buttons, pills and
    /// tabs. Others just change colour.
    pub spring: bool,
}

/// The fill's colour on its way to another, and its resting colour last
/// frame: a change of that is a choice made or unmade, which fades.
#[derive(Clone, Copy)]
struct FillFade {
    colour: ColourFade,
    rest: Hsla,
}

/// A button's state between frames: its press, if any, and whether the
/// pointer has left the window.
type ButtonState = (
    Rc<Cell<Option<Press>>>,
    Rc<Cell<bool>>,
    Rc<Cell<Option<FillFade>>>,
);

/// One press: when it went down, and when (and from where) it let go.
#[derive(Clone, Copy)]
struct Press {
    down: Instant,
    release: Option<(Instant, f32, f32)>,
}

impl Press {
    /// Pressing in: from full size toward `1 - DEPTH`, critically damped.
    fn compression(&self, at: Instant) -> (f32, f32) {
        let t = at.saturating_duration_since(self.down).as_secs_f32();
        let (from, target) = (1., 1. - DEPTH);
        let displacement = from - target;
        let coefficient = PRESS_RATE * displacement;
        let decay = (-PRESS_RATE * t).exp();
        (
            target + (displacement + coefficient * t) * decay,
            -PRESS_RATE * coefficient * t * decay,
        )
    }

    /// Let go at `now`: springs back once it has pressed for `MIN_PRESS`.
    fn release(&mut self, now: Instant) {
        if self.release.is_some() {
            return;
        }
        let at = (self.down + Duration::from_secs_f32(MIN_PRESS)).max(now);
        let (scale, velocity) = self.compression(at);
        self.release = Some((at, scale, velocity));
    }

    /// The fill's scale at `now`, and whether the press is still moving or
    /// held (`None` once it has settled back).
    fn sample(&self, now: Instant) -> Option<(f32, bool)> {
        if let Some((at, from, velocity)) = self.release
            && now >= at
        {
            let t = (now - at).as_secs_f32();
            let offset = from - 1.;
            let b = (velocity + RELEASE_DECAY * offset) / RELEASE_FREQUENCY;
            let (sin, cos) = (RELEASE_FREQUENCY * t).sin_cos();
            let envelope = (-RELEASE_DECAY * t).exp();
            let scale = 1. + envelope * (offset * cos + b * sin);
            if envelope < 0.002 {
                return None;
            }
            return Some((scale, true));
        }
        let (scale, speed) = self.compression(now);
        Some((scale, self.release.is_some() || speed.abs() > 0.001))
    }
}

/// A corner radius making a fill a pill, whatever its height.
pub const ROUND: f32 = f32::MAX;

/// A background lit under the pointer, easing on and off: in place of
/// `.hover(|style| style.bg(hover))`, which changes at once. Put it first in
/// the element, which must be `relative`; `id` is the element's own.
pub fn hover_fill(id: impl Into<String>, hover: Hsla, radius: f32) -> impl IntoElement {
    rimmed_hover_fill(id, hover, radius, None)
}

/// [`hover_fill`] with a hairline `rim` that fades in and out with it, for
/// rows on glass (a menu's): a rim on the row itself would show at once,
/// an outline alone while the fill eased in under it.
pub fn rimmed_hover_fill(
    id: impl Into<String>,
    hover: Hsla,
    radius: f32,
    rim: Option<Hsla>,
) -> impl IntoElement {
    rimmed_press_fill(
        id,
        Fill {
            // Transparent of the same colour, so it fades rather than greys.
            rest: hover.opacity(0.),
            hover,
            pressed: hover,
            radius,
            spring: false,
        },
        rim,
    )
}

/// The fill of the button called `id`, to put first in it (the button must
/// be `relative`): lighter under the pointer, springing on a press.
pub fn press_fill(id: impl Into<String>, fill: Fill) -> impl IntoElement {
    rimmed_press_fill(id, fill, None)
}

/// [`press_fill`] with a hairline `rim` round the fill, drawn with it, so a
/// press shrinks both together (a rim on the element itself would stay put
/// as the fill shrank inside it, a ring round a pressed button). For glass,
/// where controls carry a rim ([`Style::rim`]): give the element no border.
pub fn rimmed_press_fill(
    id: impl Into<String>,
    fill: Fill,
    rim: Option<Hsla>,
) -> impl IntoElement {
    let id: String = id.into();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, skaero::HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let animate = motion::animate(cx);
            let (state, outside, fade) = window.with_global_id(
                skaero::SharedString::from(id.clone()).into(),
                |global, window| {
                    window.with_element_state(global, |state: Option<ButtonState>, _| {
                        let state = state.unwrap_or_default();
                        (state.clone(), state)
                    })
                },
            );
            // Skaero keeps the pointer's last place when it leaves the window,
            // so a button it left from would stay lit: leaving, it unlights
            // (and lets go of a press it won't hear released), until the
            // pointer moves inside again.
            let hovered = hitbox.is_hovered(window) && !outside.get();
            let (watched, back) = (hitbox.clone(), outside.clone());
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() {
                    back.set(false);
                    if watched.is_hovered(window) != hovered {
                        window.refresh();
                    }
                }
            });
            let (left, dropped) = (outside.clone(), state.clone());
            window.on_mouse_event(move |_: &MouseExitEvent, _, window, _| {
                left.set(true);
                if let Some(mut press) = dropped.get() {
                    press.release(motion::now());
                    dropped.set(Some(press));
                }
                window.refresh();
            });
            // Pressed while it holds the pointer, released when it's let go
            // anywhere.
            let (down, held) = (state.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && event.button == MouseButton::Left && held.is_hovered(window) {
                    down.set(Some(Press {
                        down: motion::now(),
                        release: None,
                    }));
                    window.refresh();
                }
            });
            let up = state.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                if phase.bubble()
                    && let Some(mut press) = up.get()
                    && press.release.is_none()
                {
                    press.release(motion::now());
                    up.set(Some(press));
                    window.refresh();
                }
            });

            let held = state.get().is_some_and(|press| press.release.is_none());
            // With the desktop's animations off, nothing springs or fades.
            let (scale, springing) = if fill.spring && animate {
                match state
                    .get()
                    .and_then(|press| press.sample(motion::now()))
                {
                    Some(sample) => sample,
                    None => {
                        state.set(None);
                        (1., false)
                    }
                }
            } else {
                // No spring: the press is over as soon as it's let go.
                if !held {
                    state.set(None);
                }
                (1., false)
            };
            let target = if held {
                fill.pressed
            } else if hovered {
                fill.hover
            } else {
                fill.rest
            };
            let mut fill_fade = fade.get().unwrap_or(FillFade {
                colour: ColourFade::new(target),
                rest: fill.rest,
            });
            // A press and its release fade, as does a choice made or
            // unmade; hover eases on
            // quickly and off a little slower. A fill that's only a hover
            // (pressed as it's hovered) has no press of its own.
            let pressing = fill.pressed != fill.hover
                && (target == fill.pressed || fill_fade.colour.target() == fill.pressed);
            let choosing = fill_fade.rest != fill.rest;
            let seconds = if !animate {
                0.
            } else if pressing || choosing {
                motion::QUICK
            } else if target == fill.hover {
                motion::HOVER_IN
            } else {
                motion::HOVER_OUT
            };
            fill_fade.colour.retarget_over(target, seconds);
            fill_fade.rest = fill.rest;
            fade.set(Some(fill_fade));
            let (colour, fading) = fill_fade.colour.sample();
            if springing || fading {
                motion::next_frame(window);
            }
            // The rim shows as much as the fill does: all of a button's,
            // which is always filled; a row's only as its fill fades in.
            let fullest = fill.rest.a.max(fill.hover.a).max(fill.pressed.a);
            let shown = if fullest > 0. {
                (colour.a / fullest).clamp(0., 1.)
            } else {
                1.
            };
            let rim = rim
                .map(|rim| rim.opacity(shown))
                .filter(|rim| rim.a > 0.);
            if colour.a <= 0. && rim.is_none() {
                return;
            }
            // Scaled about its centre, on whole device pixels at rest.
            let centre = bounds.center();
            let (width, height) = (
                f32::from(bounds.size.width) * scale,
                f32::from(bounds.size.height) * scale,
            );
            let origin = point(centre.x - px(width / 2.), centre.y - px(height / 2.));
            // No rounder than its shape: [`ROUND`] makes a pill.
            let radius = (fill.radius * scale).min(width.min(height) / 2.);
            window.paint_quad(quad(
                Bounds::new(origin, size(px(width), px(height))),
                px(radius),
                colour,
                px(if rim.is_some() { 1. } else { 0. }),
                rim.unwrap_or_else(transparent_black),
                BorderStyle::default(),
            ));
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_presses_in_springs_past_and_settles() {
        let start = Instant::now();
        let mut press = Press {
            down: start,
            release: None,
        };
        // Held, it presses in toward its depth.
        let (held, _) = press.sample(start + Duration::from_millis(200)).unwrap();
        assert!((held - (1. - DEPTH)).abs() < 0.002, "{held}");
        // A quick click still presses for MIN_PRESS before letting go...
        press.release(start + Duration::from_millis(5));
        let (still_in, _) = press.sample(start + Duration::from_millis(60)).unwrap();
        assert!(still_in < 1. - DEPTH * 0.8, "{still_in}");
        // ...then springs back past full size, and settles.
        let peak = (70..400)
            .filter_map(|ms| press.sample(start + Duration::from_millis(ms)))
            .map(|(scale, _)| scale)
            .fold(0f32, f32::max);
        assert!(peak > 1.002 && peak < 1.03, "{peak}");
        assert!(press.sample(start + Duration::from_secs(2)).is_none());
    }
}
