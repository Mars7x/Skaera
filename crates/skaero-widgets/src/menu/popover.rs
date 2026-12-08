//! A card opened from a widget, as GTK's `GtkPopover`: Skiff's account
//! card, a settings popover. It drops just below what it opens from, with
//! no arrow, on a solid surface a step above the page (frosted only where
//! the app asks), and holds whatever the app puts in it, in a column.
//!
//! Open, it takes the keyboard focus, unless something in it has taken it
//! already; Tab and Shift+Tab go round the controls inside it. Escape, a
//! press or the wheel outside it closes it, and the focus goes back to
//! where it was. Screen readers hear a dialog named by its `label`.

use super::placement::{self, Align};
use super::{Anchor, CARD_RADIUS, outside_closes, shadows};
use crate::dialog::cycle_focus;
use crate::motion::{self, Phase, Track};
use crate::style::{Style, text};
use skaero::prelude::*;
use skaero::{
    AnyElement, App, Bounds, FocusHandle, FontWeight, Pixels, Point, SharedString, Window, canvas,
    div, px,
};
use std::cell::Cell;
use std::rc::Rc;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The room inside a card.
const PADDING: f32 = 16.;
/// Between what it holds.
const GAP: f32 = 14.;
/// How wide a card is unless told.
const WIDTH: f32 = 300.;

struct PopoverState {
    focus: FocusHandle,
    open: bool,
    restore: Option<FocusHandle>,
    track: Track,
    /// How tall it was last drawn, to place it.
    height: Rc<Cell<Option<f32>>>,
}

/// A card opened from a widget:
/// `Popover::new(id).anchor(bounds).open(open).on_close(..).child(..)`.
///
/// Draw it every frame, open or not, so it fades out as it closes and
/// gives the focus back. Its element id and debug selector are `id`; it
/// keeps its state under `id`, which must be unique in the window.
#[derive(IntoElement)]
pub struct Popover {
    id: SharedString,
    label: Option<SharedString>,
    anchor: Anchor,
    align: Align,
    open: bool,
    width: f32,
    frosted: bool,
    palette: Option<Style>,
    on_close: Option<Handler>,
    children: Vec<AnyElement>,
}

impl Popover {
    /// The card called `id`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Popover {
            id: id.into(),
            label: None,
            anchor: Anchor::Point(Point::default()),
            align: Align::End,
            open: true,
            width: WIDTH,
            frosted: false,
            palette: None,
            on_close: None,
            children: Vec::new(),
        }
    }

    /// Opens from the widget drawn at `bounds`, below it.
    pub fn anchor(mut self, bounds: Bounds<Pixels>) -> Self {
        self.anchor = Anchor::Bounds(bounds);
        self
    }

    /// Opens at `point`.
    pub fn at(mut self, point: Point<Pixels>) -> Self {
        self.anchor = Anchor::Point(point);
        self.align = Align::Start;
        self
    }

    /// Which edges it lines up with along what it opens from.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Whether it's open. Closed, it fades out and draws nothing.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// How wide it's drawn (300 by default), narrower where the window is.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// What screen readers call it: "Account", say.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Frosted glass tinted with the page's colour, in the glass palette,
    /// rather than the solid surface. Not for a card over art.
    pub fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// Drawn in `style` rather than the window's [`Style`].
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// What closing it does: the app marks it closed. Called on Escape,
    /// and a press or the wheel outside it.
    pub fn on_close(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        let style = if self.frosted {
            style.on_glass()
        } else {
            style
        };
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| PopoverState {
            focus: cx.focus_handle(),
            open: false,
            restore: None,
            track: Track::new(motion::ENTER, motion::EXIT, 0.),
            height: Rc::default(),
        });
        let animate = motion::animate(cx);
        let focused = window.focused(cx);
        let open = self.open;
        let (take, give_back) = state.update(cx, |state, _| {
            if open && !state.open {
                state.open = true;
                state.restore = focused.clone();
                state.track.set(true, animate);
                (Some(state.focus.clone()), None)
            } else if !open && state.open {
                state.open = false;
                state.track.set(false, animate);
                (
                    None,
                    state
                        .restore
                        .take()
                        .map(|restore| (restore, state.focus.clone())),
                )
            } else {
                (None, None)
            }
        });
        // It takes the focus after this frame, so a field the app focused
        // as it opened is seen to be inside it and keeps it.
        if let Some(focus) = take {
            window.defer(cx, move |window, cx| {
                if !focus.contains_focused(window, cx) {
                    window.focus(&focus);
                }
            });
        }
        if let Some((restore, own)) = give_back {
            window.defer(cx, move |window, cx| {
                if own.contains_focused(window, cx) || window.focused(cx).is_none() {
                    window.focus(&restore);
                }
            });
        }
        let (t, moving) = state.read(cx).track.sample();
        if moving {
            window.request_animation_frame();
        }
        if t == 0. && !open {
            return div().into_any_element();
        }

        let (focus, measured) = {
            let state = state.read(cx);
            (state.focus.clone(), state.height.clone())
        };
        // Its height as last drawn; a guess the first time, put right on
        // the next frame.
        let height = measured.get().unwrap_or(200.);
        let placed = placement::place(
            self.anchor.bounds(),
            skaero::size(px(self.width), px(height)),
            placement::area(window),
            self.align,
            self.anchor.gap(),
        );
        let close = {
            let state = state.clone();
            let on_close = self.on_close.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if let Some(restore) = state.update(cx, |state, _| state.restore.take()) {
                    window.focus(&restore);
                }
                if let Some(close) = &on_close {
                    close(window, cx);
                }
            })
        };
        let leaving = !open;
        let keys_close = close.clone();
        let own = focus.clone();
        let selector = self.id.clone();
        let card = div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .role(skaero::Role::Dialog)
            .when_some(self.label.clone(), |card, label| card.aria_label(label))
            .track_focus(&focus)
            .occlude()
            .relative()
            .w(placed.bounds.size.width)
            .max_h(px(
                f32::from(placement::area(window).size.height) - 2. * placement::MARGIN
            ))
            .p(px(PADDING))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .rounded(px(CARD_RADIUS))
            .text_color(style.text)
            .font_family(style.font.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(text::BODY.px())
            .line_height(text::BODY.line_px())
            .shadow(shadows(&style))
            .map(|card| {
                if self.frosted {
                    card.glass(style.main)
                } else {
                    card.bg(style.surface).border_1().border_color(style.edge)
                }
            })
            .on_key_down(
                move |event, window, cx| match event.keystroke.key.as_str() {
                    "escape" => {
                        cx.stop_propagation();
                        keys_close(window, cx);
                    }
                    "tab"
                        if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt =>
                    {
                        cx.stop_propagation();
                        cycle_focus(&own, event.keystroke.modifiers.shift, window, cx);
                    }
                    _ => {}
                },
            )
            .child(
                canvas(
                    move |bounds, window, _| {
                        let now = f32::from(bounds.size.height);
                        if measured.get() != Some(now) {
                            measured.set(Some(now));
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(!leaving, |card| {
                let close = close.clone();
                card.child(outside_closes(close))
            })
            .children(self.children);
        skaero::deferred(
            skaero::anchored()
                .position(placed.bounds.origin)
                .child(Phase { t, leaving }.panel(card)),
        )
        .with_priority(1)
        .into_any_element()
    }
}
