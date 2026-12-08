//! How full something is, in parts: a [`LevelBar`] of [`LevelSegment`]s,
//! each its own share of the bar in its own tone, one after another from
//! the start. A drive's bar in an install dialog: what's used already in a
//! muted grey, then the game's share in the accent (in red where it won't
//! fit).
//!
//! GTK's `GtkLevelBar` is the counterpart, with its offsets (`low`,
//! `high`, `full`) colouring one value; here each part is a value of its
//! own, which a level bar of one segment also covers. It's drawn as
//! Skaero's [`crate::ProgressBar`] is: a thin rounded track, each part
//! clipped to its curve.
//!
//! Screen readers hear a meter (AT-SPI's level bar) named by its
//! [`LevelBar::label`], its value how full it is in all (0 to 100), and
//! each part in words as its description ("Used 62%, Celeste 8%"), so the
//! tones never say anything alone. It takes no keyboard focus. Each part
//! glides to a new share over [`crate::progress::GLIDE`], at once with the
//! desktop's animations off. In high contrast, the parts are set apart by
//! a sliver of the track.

use crate::motion::{self, Fade};
use crate::progress::GLIDE;
use crate::style::Style;
use skaero::prelude::*;
use skaero::{App, Div, Hsla, SharedString, Stateful, Window, canvas, div, px};

/// A part's tone, which sets its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LevelTone {
    /// What's there already: the muted colour at 60%.
    #[default]
    Neutral,
    /// What's being added, or looked at: the accent.
    Accent,
    /// Within bounds: the success colour.
    Success,
    /// Nearly too much: GNOME's yellow.
    Warning,
    /// Too much, or won't fit: the error colour.
    Error,
    /// A colour of the app's.
    Custom(Hsla),
}

impl LevelTone {
    /// Its colour in `style`.
    pub fn colour(self, style: &Style) -> Hsla {
        match self {
            LevelTone::Neutral => style.muted.opacity(0.6),
            LevelTone::Accent => style.accent,
            LevelTone::Success => style.success,
            LevelTone::Warning => crate::feedback::warning(style),
            LevelTone::Error => style.error,
            LevelTone::Custom(colour) => colour,
        }
    }
}

/// One part of a [`LevelBar`]: its share of the whole (`0.` to `1.`), what
/// it is in words, and its tone.
#[derive(Clone, Debug)]
pub struct LevelSegment {
    label: SharedString,
    fraction: f32,
    tone: LevelTone,
}

impl LevelSegment {
    /// `fraction` of the bar, called `label` ("Used", "Celeste"), in the
    /// neutral tone.
    pub fn new(label: impl Into<SharedString>, fraction: f32) -> Self {
        LevelSegment {
            label: label.into(),
            fraction,
            tone: LevelTone::Neutral,
        }
    }

    pub fn tone(mut self, tone: LevelTone) -> Self {
        self.tone = tone;
        self
    }
}

/// Where each part lies along the bar, as fractions of its length: one
/// after another from the start, cut off where they'd pass its end.
pub fn spans(fractions: &[f32]) -> Vec<(f32, f32)> {
    let mut at = 0.;
    fractions
        .iter()
        .map(|fraction| {
            let start = at;
            at = (at + fraction.clamp(0., 1.)).min(1.);
            (start, at)
        })
        .collect()
}

/// How far a sliver of track sets the parts apart in high contrast.
const HIGH_CONTRAST_GAP: f32 = 1.5;

/// A bar of parts: `LevelBar::new("drive-home").label("Home")
/// .segment(LevelSegment::new("Used", 0.62))
/// .segment(LevelSegment::new("Celeste", 0.08).tone(LevelTone::Accent))`.
///
/// Its element id and debug selector are `id`, unique in the window; its
/// parts glide under it.
#[derive(IntoElement)]
pub struct LevelBar {
    id: SharedString,
    label: Option<SharedString>,
    description: Option<SharedString>,
    segments: Vec<LevelSegment>,
    height: f32,
    track: Option<Hsla>,
}

impl LevelBar {
    pub fn new(id: impl Into<SharedString>) -> Self {
        LevelBar {
            id: id.into(),
            label: None,
            description: None,
            segments: Vec::new(),
            height: 4.,
            track: None,
        }
    }

    /// What screen readers call it: what it measures ("Home, 1.2 TB").
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What screen readers hear after how full it is, in place of its
    /// parts in words.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A part, after those before it.
    pub fn segment(mut self, segment: LevelSegment) -> Self {
        self.segments.push(segment);
        self
    }

    /// How high it's drawn: 4 points by default.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// The track's colour, in place of the palette's fill.
    pub fn track(mut self, colour: Hsla) -> Self {
        self.track = Some(colour);
        self
    }

    /// Its parts in words, as screen readers hear them: "Used 62%,
    /// Celeste 8%".
    fn spoken(&self) -> String {
        let fractions: Vec<f32> = self.segments.iter().map(|s| s.fraction).collect();
        self.segments
            .iter()
            .zip(spans(&fractions))
            .map(|(segment, (start, end))| {
                format!("{} {}%", segment.label, ((end - start) * 100.).round())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The bar drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let fractions: Vec<f32> = self.segments.iter().map(|s| s.fraction).collect();
        let full = spans(&fractions).last().map_or(0., |(_, end)| *end);
        let description = self
            .description
            .clone()
            .unwrap_or_else(|| self.spoken().into());
        let colours: Vec<Hsla> = self.segments.iter().map(|s| s.tone.colour(style)).collect();
        let gap = if style.high_contrast {
            HIGH_CONTRAST_GAP
        } else {
            0.
        };
        let id = skaero::ElementId::Name(self.id.clone());
        let selector = self.id.clone();
        div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .w_full()
            .h(px(self.height))
            .flex_none()
            .rounded_full()
            .bg(self.track.unwrap_or(style.fill))
            .role(skaero::Role::Meter)
            .when_some(self.label, |bar, label| bar.aria_label(label))
            .aria_description(description)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value((full * 100.).round() as f64)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        // Each part's share now, gliding to what it's given.
                        let now: Vec<f32> = window.with_global_id(id, |global, window| {
                            window.with_element_state(global, |fades: Option<Vec<Fade>>, window| {
                                let animate = motion::animate(cx);
                                let mut fades = fades.unwrap_or_default();
                                // A part drawn for the first time starts where
                                // it's given, as a progress bar does.
                                fades.truncate(fractions.len());
                                for to in &fractions[fades.len()..] {
                                    fades.push(Fade::new(GLIDE, to.clamp(0., 1.)));
                                }
                                let mut moving = false;
                                let now = fades
                                    .iter_mut()
                                    .zip(&fractions)
                                    .map(|(fade, to)| {
                                        fade.head_for(to.clamp(0., 1.), animate);
                                        let (now, still) = fade.sample();
                                        moving |= still;
                                        now
                                    })
                                    .collect();
                                if moving {
                                    motion::next_frame(window);
                                }
                                (now, fades)
                            })
                        });
                        let height = bounds.size.height;
                        let width = bounds.size.width;
                        let track =
                            skaero::ContentMask::rounded(bounds, skaero::Corners::all(height / 2.));
                        window.with_content_mask(Some(track), |window| {
                            for (index, ((start, end), colour)) in
                                spans(&now).into_iter().zip(&colours).enumerate()
                            {
                                // A part after another starts a sliver on, in
                                // high contrast.
                                let lead = if index > 0 && start > 0. {
                                    px(gap)
                                } else {
                                    px(0.)
                                };
                                let from = width * start + lead;
                                let to = width * end;
                                if to <= from {
                                    continue;
                                }
                                window.paint_quad(skaero::fill(
                                    skaero::Bounds::new(
                                        skaero::point(bounds.origin.x + from, bounds.origin.y),
                                        skaero::size(to - from, height),
                                    ),
                                    *colour,
                                ));
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

impl RenderOnce for LevelBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y_tests::find;
    use skaero::{Context, Render, Role, TestAppContext};

    #[test]
    fn parts_follow_one_another_and_stop_at_the_end() {
        assert_eq!(spans(&[0.5, 0.25]), vec![(0., 0.5), (0.5, 0.75)]);
        // Too much is cut off at the end; nothing below nothing.
        assert_eq!(
            spans(&[0.8, 0.5, -0.2]),
            vec![(0., 0.8), (0.8, 1.), (1., 1.)]
        );
        assert!(spans(&[]).is_empty());
    }

    struct Drive {
        share: f32,
    }

    impl Render for Drive {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            div().w(px(200.)).child(
                LevelBar::new("drive")
                    .label("Home")
                    .segment(LevelSegment::new("Used", 0.62))
                    .segment(LevelSegment::new("Celeste", self.share).tone(LevelTone::Accent))
                    .build(&style),
            )
        }
    }

    fn setup(cx: &mut TestAppContext, animate: bool) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
            cx.set_animations_enabled(animate);
        });
    }

    #[skaero::test]
    fn a_level_bar_spans_its_room_and_is_heard_as_a_meter(cx: &mut TestAppContext) {
        setup(cx, false);
        let (_, window) = cx.add_window_view(|_, _| Drive { share: 0.08 });
        window.run_until_parked();
        let bounds = window.debug_bounds("drive").unwrap();
        assert_eq!((bounds.size.width, bounds.size.height), (px(200.), px(4.)));
        let nodes = window.a11y_tree();
        let meter = find(&nodes, Role::Meter, "Home");
        assert_eq!(meter.numeric_value(), Some(70.));
        assert_eq!(meter.max_numeric_value(), Some(100.));
        assert_eq!(meter.description(), Some("Used 62%, Celeste 8%"));
        assert!(!meter.supports_action(skaero::AccessibleAction::Focus));
    }

    #[skaero::test]
    fn its_parts_glide_only_with_animations_on(cx: &mut TestAppContext) {
        for animate in [false, true] {
            setup(cx, animate);
            let (view, window) = cx.add_window_view(|_, _| Drive { share: 0.08 });
            window.run_until_parked();
            let before = motion::frames_requested();
            view.update(window, |drive, cx| {
                drive.share = 0.2;
                cx.notify();
            });
            window.run_until_parked();
            let asked = motion::frames_requested() - before;
            assert_eq!(asked > 0, animate, "animate {animate}: {asked} frames");
        }
    }
}
