//! Work under way: a [`Spinner`] while how far it's got isn't known, and a
//! [`ProgressBar`] once it is.
//!
//! Screen readers hear both as progress indicators: a spinner as busy, a
//! bar with how far it's got, as a percentage. Neither takes the keyboard.
//! With the desktop's animations off, a spinner stands still.

use crate::motion::{self, Fade};
use crate::press::ROUND;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{AnimationExt, App, Div, ElementId, Hsla, Pixels, SharedString, Window, div, px, svg};

/// How long a bar takes to glide to a new figure: long enough that a figure
/// coming in every second or so reads as steady movement, not steps.
pub const GLIDE: f32 = 0.8;
/// How long it takes to its end, once the work is done. Work done in a moment
/// is seen to be done if its bar stays for as long before what comes next.
pub const FINISH: f32 = 0.35;

/// A spinner: a three-quarter ring turning once a second, `size` points
/// square, in `colour`. Its id must be unique in the window.
///
/// Screen readers hear a busy progress indicator, called "Loading" unless
/// it's given a [`Spinner::label`]; one inside a control that says it's
/// busy itself (a [`crate::Button`]'s) is [`Spinner::decorative`].
#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: f32,
    colour: Hsla,
    label: Option<SharedString>,
    decorative: bool,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>, size: f32, colour: Hsla) -> Self {
        Spinner {
            id: id.into(),
            size,
            colour,
            label: None,
            decorative: false,
        }
    }

    /// What screen readers say is loading.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Left out of what screen readers hear: the control it's in says it's
    /// busy.
    pub fn decorative(mut self) -> Self {
        self.decorative = true;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = svg()
            .path("process-working")
            .size(px(self.size))
            .flex_none()
            .text_color(self.colour);
        // It turns only while the desktop plays animations; still, the ring
        // alone says work is under way.
        let ring = if motion::animate(cx) {
            ring.with_animation(
                self.id.clone(),
                skaera::Animation::new(std::time::Duration::from_secs(1)).repeat(),
                |spinner, turned| {
                    spinner.with_transformation(skaera::Transformation::rotate(skaera::radians(
                        turned * std::f32::consts::TAU,
                    )))
                },
            )
            .into_any_element()
        } else {
            ring.into_any_element()
        };
        let spinner = div()
            .id(self.id)
            .flex_none()
            .size(px(self.size))
            .child(ring);
        if self.decorative {
            return spinner;
        }
        spinner
            .role(skaera::Role::ProgressIndicator)
            .aria_label(self.label.unwrap_or_else(|| "Loading".into()))
            .aria_busy(true)
    }
}

/// A bar's fill, `fraction` of the way across the shape it fills, whose
/// corners have `radius` ([`ROUND`] for a pill), clipped to that shape: a
/// sliver at the start follows the track's curve, rather than showing as a
/// circle, and the end meeting the track's own end rounds with it. With an
/// `id`, it glides to each new figure over [`GLIDE`], and to its end over
/// [`FINISH`], keeping its place between frames under that id.
pub fn progress_fill(
    id: Option<ElementId>,
    fraction: f32,
    radius: f32,
    colour: Hsla,
) -> skaera::Canvas<()> {
    let target = fraction.clamp(0., 1.);
    skaera::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let fade = match id {
                Some(id) => window.with_global_id(id, |global, window| {
                    window.with_element_state(global, |fade: Option<Fade>, _| {
                        let mut fade = fade.unwrap_or(Fade::new(GLIDE, target));
                        fade = gliding(fade, target);
                        fade.head_for(target, motion::animate(cx));
                        (fade, fade)
                    })
                }),
                None => Fade::new(GLIDE, target),
            };
            let height = bounds.size.height;
            let track = track_of(bounds, radius);
            motion::paint_moving(window, move |shapes| {
                let (now, moving) = fade.sample();
                if now > 0. {
                    let filled = skaera::size(bounds.size.width * now, height);
                    let filled = skaera::Bounds::new(bounds.origin, filled);
                    shapes.paint_quad_in(&track, skaera::fill(filled, colour));
                }
                moving
            });
        },
    )
    .size_full()
}

/// `fade` as it goes for `target`: sooner there when that's the end.
fn gliding(fade: Fade, target: f32) -> Fade {
    if fade.to() == target {
        return fade;
    }
    Fade::new(if target == 1. { FINISH } else { GLIDE }, fade.sample().0)
}

/// The shape a fill is clipped to: corners of `radius`, a pill's at most.
fn track_of(bounds: skaera::Bounds<Pixels>, radius: f32) -> skaera::ContentMask<Pixels> {
    let radius = px(radius).min(bounds.size.height / 2.);
    skaera::ContentMask::rounded(bounds, skaera::Corners::all(radius))
}

/// How long an indeterminate fill takes to sweep across once.
pub const SWEEP: f32 = 1.4;
/// How much of the width the sweeping fill covers, as a
/// [`crate::ProgressRow`]'s sliver.
pub const SWEEP_WIDTH: f32 = 0.28;
/// Where a still sweep stands, with animations off: a third of the way in.
pub const SWEEP_STILL: f32 = 0.34;

/// Where an indeterminate fill is `seconds` into its sweep: its start and
/// end, as fractions of the width (either may lie outside it, where the
/// track clips it). It comes in from the start, crosses and leaves at the
/// end, easing in and out, then comes round again.
pub fn sweep_at(seconds: f32) -> (f32, f32) {
    let eased = motion::ease_in_out((seconds / SWEEP).fract());
    let start = -SWEEP_WIDTH + eased * (1. + SWEEP_WIDTH);
    (start, start + SWEEP_WIDTH)
}

/// The fill for work whose progress isn't known: [`SWEEP_WIDTH`] of the
/// shape it fills, sweeping across it ([`sweep_at`]), clipped to that
/// shape, whose corners have `radius`, timed from when it was first drawn
/// under `id`. With the desktop's animations off it stands still a third of
/// the way in ([`SWEEP_STILL`]), as a [`crate::ProgressRow`]'s does.
pub fn sweep_fill(id: ElementId, radius: f32, colour: Hsla) -> skaera::Canvas<()> {
    skaera::canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let height = bounds.size.height;
            let track = track_of(bounds, radius);
            let start = motion::animate(cx).then(|| {
                window.with_global_id(id, |global, window| {
                    window.with_element_state(global, |start: Option<std::time::Instant>, _| {
                        let start = start.unwrap_or_else(motion::now);
                        (start, start)
                    })
                })
            });
            // Out of sight, it would keep the window busy for nothing.
            let shown = window.content_mask().bounds.intersects(&bounds);
            motion::paint_moving(window, move |shapes| {
                let (from, to) = match start {
                    Some(start) => sweep_at(motion::elapsed(start).as_secs_f32()),
                    None => (SWEEP_STILL, SWEEP_STILL + SWEEP_WIDTH),
                };
                let (from, to) = (from.max(0.), to.min(1.));
                let width = bounds.size.width;
                if to > from {
                    let filled = skaera::Bounds::new(
                        skaera::point(bounds.origin.x + width * from, bounds.origin.y),
                        skaera::size(width * (to - from), height),
                    );
                    shapes.paint_quad_in(&track, skaera::fill(filled, colour));
                }
                start.is_some() && shown
            });
        },
    )
    .size_full()
}

/// A thin rounded bar, `fraction` full: by default 4 points high, its track
/// the text colour at 14% and its fill the text colour at 85%.
///
/// Given an id ([`ProgressBar::id`], or the one it [`ProgressBar::glide`]s
/// under), screen readers hear it as a progress indicator saying how far
/// it's got, called by its [`ProgressBar::label`]; without one it's drawn
/// only, for a control that says how far it's got itself.
#[derive(IntoElement)]
pub struct ProgressBar {
    fraction: f32,
    height: f32,
    track: Option<Hsla>,
    fill: Option<Hsla>,
    glide: Option<ElementId>,
    id: Option<ElementId>,
    label: Option<SharedString>,
    description: Option<SharedString>,
}

impl ProgressBar {
    pub fn new(fraction: f32) -> Self {
        ProgressBar {
            fraction,
            height: 4.,
            track: None,
            fill: None,
            glide: None,
            id: None,
            label: None,
            description: None,
        }
    }

    /// The id screen readers know it by, unique in the window.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// What screen readers say is under way.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What screen readers hear after how far it's got: "Paused".
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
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
        let fraction = self.fraction.clamp(0., 1.);
        // Its node for screen readers lies over it, unseen, under its id.
        let node = self.id.clone().or_else(|| self.glide.clone()).map(|id| {
            div()
                .id(id)
                .absolute()
                .inset_0()
                .role(skaera::Role::ProgressIndicator)
                .when_some(self.label.clone(), |node, label| node.aria_label(label))
                .when_some(self.description.clone(), |node, description| {
                    node.aria_description(description)
                })
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_numeric_value((fraction * 100.).round() as f64)
        });
        div()
            .relative()
            .w_full()
            .h(px(self.height))
            .flex_none()
            .rounded_full()
            .bg(self.track.unwrap_or(style.text.opacity(0.14)))
            .child(progress_fill(
                self.glide,
                self.fraction,
                ROUND,
                self.fill.unwrap_or(style.text.opacity(0.85)),
            ))
            .children(node)
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{Context, Render, Role, TestAppContext};

    struct Working;

    impl Render for Working {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            div()
                .w(px(200.))
                .child(Spinner::new("checking", 16., style.text).label("Checking for updates"))
                .child(Spinner::new("inside", 16., style.text).decorative())
                .child(
                    ProgressBar::new(0.426)
                        .id("download")
                        .label("Downloading Celeste")
                        .build(&style),
                )
                .child(ProgressBar::new(0.5).build(&style))
        }
    }

    #[test]
    fn a_bar_gets_to_its_end_sooner() {
        let mut fade = gliding(Fade::new(GLIDE, 0.2), 0.6);
        assert_eq!((fade.seconds, fade.sample().0), (GLIDE, 0.2));
        fade.head_for(0.6, true);
        // Nothing new to go for: it goes on as it was.
        assert_eq!(gliding(fade, 0.6).seconds, GLIDE);
        let end = gliding(fade, 1.);
        assert_eq!(end.seconds, FINISH);
        // From where it was, not from where it was heading.
        assert!(end.sample().0 < 0.3, "{}", end.sample().0);
    }

    #[skaera::test]
    fn screen_readers_hear_whats_under_way(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
            cx.set_animations_enabled(false);
        });
        let (_, window) = cx.add_window_view(|_, _| Working);
        let nodes = window.a11y_tree();
        let indicators: Vec<_> = nodes
            .iter()
            .filter(|node| node.role() == Role::ProgressIndicator)
            .collect();
        // The decorative spinner and the bar without an id aren't heard.
        assert_eq!(indicators.len(), 2, "{indicators:?}");
        let spinner = indicators
            .iter()
            .find(|node| node.label() == Some("Checking for updates"))
            .unwrap();
        assert!(spinner.is_busy());
        let bar = indicators
            .iter()
            .find(|node| node.label() == Some("Downloading Celeste"))
            .unwrap();
        assert_eq!(bar.numeric_value(), Some(43.));
        assert_eq!(bar.max_numeric_value(), Some(100.));
        // Neither takes the keyboard.
        assert!(
            indicators
                .iter()
                .all(|node| !node.supports_action(skaera::AccessibleAction::Focus))
        );
    }

    #[test]
    fn the_sweep_crosses_from_before_the_start_to_past_the_end() {
        assert_eq!(sweep_at(0.), (-SWEEP_WIDTH, 0.));
        let (start, end) = sweep_at(SWEEP / 2.);
        assert!((start + end - 1.).abs() < 1e-4, "halfway, it's centred");
        assert!((end - start - SWEEP_WIDTH).abs() < 1e-4);
        let (start, _) = sweep_at(SWEEP * 0.999);
        assert!(start > 0.99, "it leaves at the end");
        // And comes round again.
        assert_eq!(sweep_at(SWEEP), sweep_at(0.));
    }

    #[test]
    fn a_fill_is_clipped_to_the_corners_of_what_it_fills() {
        let bounds = skaera::Bounds::new(
            skaera::point(px(0.), px(0.)),
            skaera::size(px(200.), px(40.)),
        );
        let corner = |radius| track_of(bounds, radius).corner_radii.top_left;
        assert_eq!(corner(crate::style::radius::BUTTON), crate::style::size::WINDOW_RADIUS);
        assert_eq!(corner(12.), px(12.));
        assert_eq!(corner(ROUND), px(20.), "a pill's ends are half circles");
    }
}
