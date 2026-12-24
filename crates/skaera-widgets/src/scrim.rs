//! The dimmed layer under a dialog: [`Scrim`].

use crate::motion::{self, Phase};
use crate::style::{Style, size};
use skaera::prelude::*;
use skaera::{App, Div, Float, MouseButton, SharedString, Stateful, Window, div};
use std::rc::Rc;

type OnPress = Rc<dyn Fn(&mut Window, &mut App)>;

/// The window dimmed in [`Style::scrim`] under a dialog, filling the element
/// it's put in (it's absolutely placed, inset 0). It takes every press, so
/// nothing under it answers one, and a press with the main button calls
/// [`Scrim::on_press`]: a dialog closes.
///
/// A floating window's surface is rounded ([`Scrim::floating`]): the scrim
/// rounds with it, so it doesn't darken the corners outside.
///
/// ```ignore
/// Scrim::new("confirm-scrim").phase(phase)
///     .on_press(|window, cx| ...)
///     .build(&style)
///     .child(panel)
/// ```
#[derive(IntoElement)]
pub struct Scrim {
    id: SharedString,
    opacity: f32,
    now: Option<Rc<dyn Fn() -> Float>>,
    floating: bool,
    on_press: Option<OnPress>,
}

impl Scrim {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Scrim {
            id: id.into(),
            opacity: 1.,
            now: None,
            floating: false,
            on_press: None,
        }
    }

    /// How much of the dim shows, 0 to 1: it fades with what's on it.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Coming and going with `phase`, by itself if that does
    /// ([`Phase::along`]).
    pub fn phase(self, phase: Phase) -> Self {
        self.carried(Rc::new(move || {
            let now = phase.now();
            Float {
                opacity: now.opacity(),
                moving: now.moving(),
                ..Float::REST
            }
        }))
    }

    pub(crate) fn carried(mut self, now: Rc<dyn Fn() -> Float>) -> Self {
        self.now = Some(now);
        self
    }

    /// Rounded at the window's corners, for a floating window whose surface
    /// doesn't clip it.
    pub fn floating(mut self, floating: bool) -> Self {
        self.floating = floating;
        self
    }

    /// What a press on the scrim (not on what's on it) does.
    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// The scrim drawn in `style`, as a `Stateful<Div>` to put the dialog in.
    /// Its debug selector is its id.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let id = self.id.clone();
        let on_press = self.on_press;
        let dim = {
            let (floating, colour) = (self.floating, style.scrim.opacity(self.opacity));
            move |dim: Div| {
                dim.bg(colour)
                    .when(floating, |dim| dim.rounded(size::WINDOW_RADIUS))
            }
        };
        let scrim = match self.now {
            // Its colour on its own, under what's on it, which moves
            // otherwise.
            Some(now) => div().child(motion::layer(dim(div().absolute().inset_0())).carried(now)),
            None => dim(div()),
        };
        scrim
            .id(self.id)
            .debug_selector(move || id.to_string())
            .absolute()
            .inset_0()
            // Hover, scrolling and presses stop here.
            .occlude()
            .on_any_mouse_down(move |event, window, cx| {
                cx.stop_propagation();
                if event.button == MouseButton::Left
                    && let Some(on_press) = &on_press
                {
                    on_press(window, cx);
                }
            })
    }
}

impl RenderOnce for Scrim {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// Keeps a press inside a dialog's panel from reaching the [`Scrim`] behind
/// it, which would close it.
pub fn keep_presses<E: InteractiveElement>(panel: E) -> E {
    panel.on_any_mouse_down(|_, _, cx| cx.stop_propagation())
}
