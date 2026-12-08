//! Work under way: a [`spinner`] while how far it's got isn't known, and a
//! [`ProgressBar`] once it is.

use crate::motion::{self, Fade};
use crate::style::Style;
use skaero::prelude::*;
use skaero::{AnimationExt, App, Div, ElementId, Hsla, Window, div, px, svg};

/// How long a bar takes to glide to a new figure: long enough that a figure
/// coming in every second or so reads as steady movement, not steps.
pub const GLIDE: f32 = 0.8;

/// A spinner: a three-quarter ring turning once a second, `size` points
/// square, in `colour`.
pub fn spinner(id: impl Into<ElementId>, size: f32, colour: Hsla) -> impl IntoElement {
    svg()
        .path("process-working")
        .size(px(size))
        .flex_none()
        .text_color(colour)
        .with_animation(
            id,
            skaero::Animation::new(std::time::Duration::from_secs(1)).repeat(),
            |spinner, turned| {
                spinner.with_transformation(skaero::Transformation::rotate(skaero::radians(
                    turned * std::f32::consts::TAU,
                )))
            },
        )
}

/// A bar's fill, `fraction` of the way across the (rounded) shape it fills,
/// clipped to that shape: a sliver at the start follows the track's curve,
/// rather than showing as a circle, and the end meeting the track's own end
/// rounds with it. With an `id`, it glides to each new figure over
/// [`GLIDE`], keeping its place between frames under that id.
pub fn progress_fill(id: Option<ElementId>, fraction: f32, colour: Hsla) -> skaero::Canvas<()> {
    let target = fraction.clamp(0., 1.);
    skaero::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let now = match id {
                Some(id) => window.with_global_id(id, |global, window| {
                    window.with_element_state(global, |fade: Option<Fade>, window| {
                        let mut fade = fade.unwrap_or(Fade::new(GLIDE, target));
                        fade.head_for(target, motion::animate(cx));
                        let (now, moving) = fade.sample();
                        if moving {
                            motion::next_frame(window);
                        }
                        (now, fade)
                    })
                }),
                None => target,
            };
            if now <= 0. {
                return;
            }
            let height = bounds.size.height;
            let width = bounds.size.width * now;
            let track = skaero::ContentMask::rounded(bounds, skaero::Corners::all(height / 2.));
            window.with_content_mask(Some(track), |window| {
                window.paint_quad(skaero::fill(
                    skaero::Bounds::new(bounds.origin, skaero::size(width, height)),
                    colour,
                ));
            });
        },
    )
    .size_full()
}

/// A thin rounded bar, `fraction` full: by default 4 points high, its track
/// the text colour at 14% and its fill the text colour at 85%.
#[derive(IntoElement)]
pub struct ProgressBar {
    fraction: f32,
    height: f32,
    track: Option<Hsla>,
    fill: Option<Hsla>,
    glide: Option<ElementId>,
}

impl ProgressBar {
    pub fn new(fraction: f32) -> Self {
        ProgressBar {
            fraction,
            height: 4.,
            track: None,
            fill: None,
            glide: None,
        }
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// The track's colour, in place of the text colour at 14%.
    pub fn track(mut self, colour: Hsla) -> Self {
        self.track = Some(colour);
        self
    }

    /// The fill's colour, in place of the text colour at 85%: the accent,
    /// say.
    pub fn fill(mut self, colour: Hsla) -> Self {
        self.fill = Some(colour);
        self
    }

    /// Glides to each new figure, keeping its place under `id`; without, it
    /// shows each figure as it's given.
    pub fn glide(mut self, id: impl Into<ElementId>) -> Self {
        self.glide = Some(id.into());
        self
    }

    /// The bar drawn in `style`.
    pub fn build(self, style: &Style) -> Div {
        div()
            .w_full()
            .h(px(self.height))
            .flex_none()
            .rounded_full()
            .bg(self.track.unwrap_or(style.text.opacity(0.14)))
            .child(progress_fill(
                self.glide,
                self.fraction,
                self.fill.unwrap_or(style.text.opacity(0.85)),
            ))
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}
