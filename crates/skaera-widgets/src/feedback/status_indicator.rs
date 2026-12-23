//! How something stands, as a coloured dot before words: someone's
//! presence on a status button ("Online"), a service's connection on a
//! row. [`StatusIndicator`] is the dot and its words; [`status_dot`] is the
//! dot alone, for a control whose label carries the words
//! ([`crate::Button::indicator`], [`crate::MenuButton::indicator`]).
//!
//! One widget, so the dot is the same size and colours everywhere.
//!
//! The colour is never all it says: the words are always beside it, and
//! are what screen readers hear (a label named by them). A change of
//! colour fades over [`crate::motion::QUICK`], at once with the desktop's
//! animations off. It takes no keyboard focus.

use super::Presence;
use crate::motion::{self, ColourFade};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{App, Div, ElementId, Hsla, SharedString, Stateful, Window, canvas, div, px};

/// How wide the dot is, in points.
pub const DOT: f32 = 8.;
/// The room between the dot and its words.
pub const GAP: f32 = 7.;

/// The dot alone, [`DOT`] points across, in `colour`: drawn only, for a
/// control whose label says the same in words. It fades to a new colour,
/// keeping where it's got under `id` (unique in the window), which is its
/// debug selector too.
pub fn status_dot(id: impl Into<SharedString>, colour: Hsla) -> Div {
    let id: SharedString = id.into();
    let selector = id.clone();
    let id = ElementId::Name(id);
    div()
        .debug_selector(move || selector.to_string())
        .flex_none()
        .size(px(DOT))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let now = window.with_global_id(id, |global, window| {
                        window.with_element_state(global, |fade: Option<ColourFade>, window| {
                            let mut fade = fade.unwrap_or(ColourFade::new(colour));
                            fade.retarget(colour, motion::animate(cx));
                            let (now, moving) = fade.sample();
                            if moving {
                                motion::next_frame(window);
                            }
                            (now, fade)
                        })
                    });
                    window.paint_quad(
                        skaera::fill(bounds, now).corner_radii(bounds.size.height / 2.),
                    );
                },
            )
            .size_full(),
        )
}

/// The dot and its words, in a row: `StatusIndicator::new("own-status",
/// "Online").presence(Presence::Online)`.
///
/// Screen readers hear a label named by its words. Its element id and
/// debug selector are `id`.
#[derive(IntoElement)]
pub struct StatusIndicator {
    id: SharedString,
    words: SharedString,
    colour: Option<Hsla>,
    presence: Option<Presence>,
    muted: bool,
    announced: bool,
}

impl StatusIndicator {
    /// `words` after a dot in the text colour, until it's given one.
    pub fn new(id: impl Into<SharedString>, words: impl Into<SharedString>) -> Self {
        StatusIndicator {
            id: id.into(),
            words: words.into(),
            colour: None,
            presence: None,
            muted: false,
            announced: false,
        }
    }

    /// Screen readers say its words as they change, without the focus on
    /// it: how an account syncs, not every friend's presence.
    pub fn announced(mut self) -> Self {
        self.announced = true;
        self
    }

    /// The dot's colour: the success colour for "Connected", the error
    /// colour for "Failed".
    pub fn colour(mut self, colour: Hsla) -> Self {
        self.colour = Some(colour);
        self
    }

    /// The dot in a person's [`Presence`] colour, as their avatar's (muted
    /// offline, where the avatar has none).
    pub fn presence(mut self, presence: Presence) -> Self {
        self.presence = Some(presence);
        self
    }

    /// Its words in the muted colour, beside a row's title.
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// The dot's colour in `style`.
    fn dot_colour(&self, style: &Style) -> Hsla {
        match (self.colour, self.presence) {
            (Some(colour), _) => colour,
            (None, Some(presence)) => presence.colour(style).unwrap_or(style.muted),
            (None, None) => style.text,
        }
    }

    /// The indicator drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let dot = self.dot_colour(style);
        let selector = self.id.clone();
        div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP))
            .text_size(text::SECONDARY.px())
            .text_color(if self.muted { style.muted } else { style.text })
            .role(skaera::Role::Label)
            .aria_label(self.words.clone())
            .when(self.announced, |status| status.aria_live(skaera::Live::Polite))
            .child(status_dot(
                SharedString::from(format!("{}-dot", self.id)),
                dot,
            ))
            .child(div().whitespace_nowrap().child(self.words))
    }
}

impl RenderOnce for StatusIndicator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y_tests::{all, find};
    use skaera::{Context, Render, Role, TestAppContext};

    struct Status {
        presence: Presence,
    }

    impl Render for Status {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            div()
                .flex()
                .flex_col()
                .child(
                    StatusIndicator::new("own", self.presence.words())
                        .presence(self.presence)
                        .build(&style),
                )
                .child(
                    StatusIndicator::new("service", "Connected")
                        .colour(style.success)
                        .muted(true)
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

    #[skaera::test]
    fn the_dot_comes_before_its_words_centred_on_them(cx: &mut TestAppContext) {
        setup(cx, false);
        let (_, window) = cx.add_window_view(|_, _| Status {
            presence: Presence::Online,
        });
        window.run_until_parked();
        let row = window.debug_bounds("own").unwrap();
        let dot = window.debug_bounds("own-dot").unwrap();
        assert_eq!((dot.size.width, dot.size.height), (px(DOT), px(DOT)));
        assert_eq!(dot.origin.x, row.origin.x, "the dot leads");
        assert!(row.size.width > px(DOT + GAP), "the words follow it");
        let centre = |b: skaera::Bounds<skaera::Pixels>| b.origin.y + b.size.height / 2.;
        assert!((centre(row) - centre(dot)).abs() < px(0.5));
    }

    #[skaera::test]
    fn screen_readers_hear_the_words_not_the_colour(cx: &mut TestAppContext) {
        setup(cx, false);
        let (_, window) = cx.add_window_view(|_, _| Status {
            presence: Presence::InGame,
        });
        let nodes = window.a11y_tree();
        find(&nodes, Role::Label, "in game");
        find(&nodes, Role::Label, "Connected");
        // The dots aren't heard on their own.
        assert_eq!(all(&nodes, Role::Label).len(), 2);
        assert!(
            all(&nodes, Role::Label)
                .iter()
                .all(|node| !node.supports_action(skaera::AccessibleAction::Focus))
        );
    }

    #[skaera::test]
    fn a_new_colour_fades_only_with_animations_on(cx: &mut TestAppContext) {
        for animate in [false, true] {
            setup(cx, animate);
            let (view, window) = cx.add_window_view(|_, _| Status {
                presence: Presence::Online,
            });
            window.run_until_parked();
            let before = motion::frames_requested();
            view.update(window, |status, cx| {
                status.presence = Presence::Busy;
                cx.notify();
            });
            window.run_until_parked();
            let asked = motion::frames_requested() - before;
            assert_eq!(asked > 0, animate, "animate {animate}: {asked} frames");
        }
    }

    #[test]
    fn offline_has_a_muted_dot() {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        let offline = StatusIndicator::new("x", "Offline").presence(Presence::Offline);
        assert_eq!(offline.dot_colour(&style), style.muted);
        let online = StatusIndicator::new("x", "Online").presence(Presence::Online);
        assert_eq!(online.dot_colour(&style), style.success);
    }
}
