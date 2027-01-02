//! News about the page that stays until it's dealt with, in Skaera's look: a
//! floating pill inset from the page's edges, under its header bar ("Steam is
//! offline", "Signed out of Epic"), with an optional button and a way to
//! dismiss it.
//!
//! The app says whether it's revealed; it opens, growing and fading in,
//! and closes the same way back (at once with animations off). At a
//! phone's width ([`Banner::narrow`]) its buttons go under its words.
//!
//! Screen readers hear a status named by its title (an alert for an
//! error, said at once), told as it comes without it taking the focus.
//! Its button and Dismiss are buttons, Tab stops that Enter and Space
//! press, ringed by the window's focus ring when given one.

use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Phase, Track};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    App, ClickEvent, Div, FontWeight, Hsla, SharedString, Stateful, Window, canvas, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The room left round a banner, from the page's edges.
pub const INSET: f32 = 16.;
/// Narrower than this, its buttons go under its words.
const NARROW: f32 = 450.;
/// How tall a one-line banner is, before it's measured.
const HEIGHT: f32 = 52.;
/// Its corners: concentric with its buttons', 8 points in from its edge.
const RADIUS: f32 = crate::style::radius::SURFACE;

/// What a banner tells of, which sets its icon's colour and how screen
/// readers are told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BannerKind {
    /// News: the accent. A status, told politely.
    #[default]
    Info,
    /// Something to see to soon: yellow. A status.
    Warning,
    /// Something went wrong: red. An alert, told at once.
    Error,
}

impl BannerKind {
    fn colour(self, style: &Style) -> Hsla {
        match self {
            BannerKind::Info => super::badge::accent_text(style),
            BannerKind::Warning => super::warning(style),
            BannerKind::Error => style.error,
        }
    }

    fn default_icon(self) -> &'static str {
        match self {
            BannerKind::Info => "help-about",
            BannerKind::Warning | BannerKind::Error => "dialog-warning",
        }
    }
}

struct BannerState {
    track: Track,
    revealed: bool,
    drawn: Rc<Cell<Option<Drawn>>>,
}

/// How a banner was last drawn: its width, to fold by, its height, to grow to,
/// and the width of the window it was in.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    width: f32,
    height: f32,
    window: f32,
}

/// A banner: `Banner::new("offline", "Steam is offline").revealed(true)
/// .button("Retry", ..).on_dismiss(..)`.
///
/// Draw it every frame, revealed or not, so it closes with motion. Its
/// element id and debug selector are `id`; its first button's are
/// `{id}-button`, any more `{id}-button-2` on, and Dismiss's `{id}-dismiss`.
#[derive(IntoElement)]
pub struct Banner {
    id: SharedString,
    title: SharedString,
    kind: BannerKind,
    icon: Option<SharedString>,
    revealed: bool,
    buttons: Vec<(SharedString, bool, Handler)>,
    on_dismiss: Option<Handler>,
    narrow: bool,
    touch: bool,
    inset: f32,
    ring: Option<Ring>,
    palette: Option<Style>,
}

impl Banner {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Banner {
            id: id.into(),
            title: title.into(),
            kind: BannerKind::Info,
            icon: None,
            revealed: true,
            buttons: Vec::new(),
            on_dismiss: None,
            narrow: false,
            touch: false,
            inset: INSET,
            ring: None,
            palette: None,
        }
    }

    pub fn kind(mut self, kind: BannerKind) -> Self {
        self.kind = kind;
        self
    }

    /// The icon before its words, by name, in place of its kind's.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// Whether it shows: it opens and closes with motion.
    pub fn revealed(mut self, revealed: bool) -> Self {
        self.revealed = revealed;
        self
    }

    /// A button after its words, labelled `label`: what to do about it.
    /// Rarely more than one; each after the last.
    pub fn button(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.buttons.push((label.into(), false, Rc::new(handler)));
        self
    }

    /// As [`Banner::button`], in the accent: the one thing to do.
    pub fn primary_button(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.buttons.push((label.into(), true, Rc::new(handler)));
        self
    }

    /// A Dismiss button at its end, and what it does: the app stops
    /// revealing it.
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Its buttons go under its words. They do by themselves where it's less than 450 points
    /// wide, as at a phone's width.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// Its buttons sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The room round it, from the page's edges ([`INSET`] by default).
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    /// The window's focus ring, round its buttons while they have the
    /// keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// Drawn in `style` rather than the window's [`Style`].
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }
}

impl RenderOnce for Banner {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        let animate = motion::animate(cx);
        let revealed = self.revealed;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| BannerState {
            // Revealed from the start, it's there at once: news the page
            // opens with doesn't slide in.
            track: Track::new(motion::ENTER, motion::EXIT, if revealed { 1. } else { 0. }),
            revealed,
            drawn: Rc::default(),
        });
        state.update(cx, |state, _| {
            if state.revealed != revealed {
                state.revealed = revealed;
                state.track.set(revealed, animate);
            }
        });
        let (t, moving) = state.read(cx).track.sample();
        if moving {
            motion::moving_frame(window);
        }
        if t == 0. && !revealed {
            // Closed: nothing drawn, and nothing for a test to find.
            return div().id(self.id);
        }
        let selector = self.id.clone();
        let outer = div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .w_full()
            .flex_none();
        let measured = state.read(cx).drawn.clone();
        let full = measured.get().map_or(HEIGHT, |drawn| drawn.height) + 2. * self.inset.min(8.);
        // As the window is resized it changes by as much, so it folds in the same frame.
        // Until it's been drawn it's taken to be as wide as the window.
        let window_width = f32::from(window.viewport_size().width);
        let width = measured.get().map_or(window_width - 2. * self.inset, |drawn| {
            drawn.width + window_width - drawn.window
        });
        self.narrow |= !self.buttons.is_empty() && width < NARROW;
        let eased = motion::ease_out(t);
        let inset = self.inset;
        let pill = self.pill(&style.raised(), measured, cx);
        let pill = div().px(px(inset)).py(px(inset.min(8.))).child(
            Phase::new(t, !revealed).fading(pill),
        );
        // While it opens or closes, it takes a growing share of its height,
        // clipped; at rest, all of it, so its shadow isn't cut.
        if t < 1. {
            outer.h(px(full * eased)).overflow_hidden().child(pill)
        } else {
            outer.child(pill)
        }
    }
}

impl Banner {
    fn pill(self, style: &Style, measured: Rc<Cell<Option<Drawn>>>, cx: &App) -> Stateful<Div> {
        let Banner {
            id,
            title,
            kind,
            icon: symbol,
            buttons,
            on_dismiss,
            narrow,
            touch,
            ring,
            ..
        } = self;
        let wrap = |element: Stateful<Div>, id: SharedString, corners: f32, cx: &App| match &ring {
            Some(ring) => ring.control(element, id.into(), corners, cx),
            None => element,
        };
        let buttons: Vec<_> = buttons
            .into_iter()
            .enumerate()
            .map(|(index, (label, primary, handler))| {
                let id: SharedString = if index == 0 {
                    format!("{id}-button").into()
                } else {
                    format!("{id}-button-{}", index + 1).into()
                };
                let selector = id.clone();
                let mut button = Button::new(id.clone())
                    .size(ButtonSize::Small)
                    .touch(touch)
                    .label(label)
                    .on_click(move |event, window, cx| handler(event, window, cx));
                if primary {
                    button = button.primary();
                }
                let corners = button.radius();
                wrap(button.build(style), id, corners, cx).debug_selector(move || selector.to_string())
            })
            .collect();
        let dismiss = on_dismiss.map(|handler| {
            let id: SharedString = format!("{id}-dismiss").into();
            let selector = id.clone();
            let button = Button::new(id.clone())
                .flat()
                .size(ButtonSize::Icon)
                .icon("window-close")
                .label("Dismiss")
                .on_click(move |event, window, cx| handler(event, window, cx))
                .build(style)
                // As tall as its other buttons to touch.
                .size(px(if touch { 40. } else { 30. }));
            wrap(button, id, crate::style::radius::HIGHLIGHT, cx).debug_selector(move || selector.to_string())
        });
        let has_end = !buttons.is_empty() || dismiss.is_some();
        let (role, live) = match kind {
            BannerKind::Error => (skaera::Role::Alert, skaera::Live::Assertive),
            _ => (skaera::Role::Status, skaera::Live::Polite),
        };
        let words = div()
            .flex()
            .items_start()
            .gap(px(14.))
            .min_w_0()
            .when(!narrow, |words| words.flex_1().items_center())
            .child(
                icon(symbol.unwrap_or_else(|| kind.default_icon().into()), 16.)
                    .when(narrow, |icon| icon.mt(px(2.)))
                    .text_color(kind.colour(style)),
            )
            .child(div().flex_1().min_w_0().child(title.clone()));
        let ends = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .when(narrow, |ends| ends.justify_end())
            .children(buttons)
            .children(dismiss);
        div()
            .id(SharedString::from(format!("{id}-pill")))
            .role(role)
            .aria_label(title)
            .aria_live(live)
            .relative()
            .w_full()
            .min_h(px(HEIGHT - 2. * 8.))
            .py(px(8.))
            .pl(px(18.))
            .pr(px(if has_end { 8. } else { 18. }))
            .flex()
            .when(narrow, |pill| pill.flex_col().gap(px(8.)).py(px(12.)))
            .when(!narrow, |pill| pill.items_center().gap(px(14.)))
            .rounded(px(RADIUS))
            .bg(style.surface)
            .border_1()
            .border_color(style.edge)
            .shadow(vec![skaera::BoxShadow {
                color: skaera::black().opacity(if style.light { 0.08 } else { 0.35 }),
                offset: skaera::point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
            }])
            .font_family(style.font.clone())
            .text_color(style.text)
            .text_size(text::BODY.px())
            .line_height(text::BODY.line_px())
            .font_weight(FontWeight::MEDIUM)
            .child(words)
            .when(has_end, |pill| pill.child(ends))
            .child(
                canvas(
                    move |bounds, window, _| {
                        let now = Drawn {
                            width: bounds.size.width.into(),
                            height: bounds.size.height.into(),
                            window: window.viewport_size().width.into(),
                        };
                        if measured.get() != Some(now) {
                            measured.set(Some(now));
                            motion::next_frame(window);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}
