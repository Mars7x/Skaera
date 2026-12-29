//! A slider, drawn as a fat pill with no knob: the accent fills it as far as
//! its value, and the fill is the value.
//!
//! A press on the track sets the value there, and a drag carries on
//! setting it, with the value in a small bubble over the fill's end while
//! the drag lasts. A finger drags it the same way; one that goes up or down
//! scrolls the page instead. Marks (`marks`) put ticks under the track, with words
//! under the ones that have them.
//!
//! Keys, while it has the keyboard: Left a step less, Right a step more,
//! Page Up and Page Down a page, Home and End the least and most. Up and
//! Down go on to what's over and under it.
//!
//! Screen readers hear a slider named by its label, with its number,
//! least, most and step, and the number as words ("62%"); they can step it
//! and set it.

use super::spin::{Adjustment, ChangeHandler, Formatter, a11y_steps, along};
use crate::focus::Ring;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    App, Bounds, Div, FocusHandle, FontWeight, Hitbox, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, SharedString, Stateful, TouchPhase, Window, canvas, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

/// The track's height.
pub const TRACK: f32 = 14.;
/// The height it takes, so it's easy to hit.
pub const HEIGHT: f32 = 28.;

/// A scale's state between frames.
struct ScaleState {
    focus: FocusHandle,
    /// Where the track was last drawn, for presses and drags to place.
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// A drag under way.
    dragging: Rc<Cell<bool>>,
    finger: Rc<Cell<Option<Finger>>>,
}

/// How far a finger goes before it's sliding the value, or scrolling.
const FINGER_START: f32 = 8.;

/// A finger that went down on a scale.
#[derive(Clone, Copy)]
struct Finger {
    from: Point<Pixels>,
    by: Point<Pixels>,
    slides: bool,
}

/// What follows a finger along a scale. Until it's held a moment, a finger
/// on a touchscreen scrolls, and comes as that.
struct Held<F> {
    finger: Rc<Cell<Option<Finger>>>,
    dragging: Rc<Cell<bool>>,
    focus: FocusHandle,
    place: F,
}

impl<F: Fn(Pixels, &mut Window, &mut App) + 'static> Held<F> {
    /// Lets go of the finger.
    fn let_go(&self, window: &mut Window) {
        if let Some(finger) = self.finger.take() {
            if crate::slide::has_finger(finger.from) {
                crate::slide::hold_finger(None);
            }
            if finger.slides {
                self.dragging.set(false);
                window.refresh();
            }
        }
    }

    fn listen(self, reach: Hitbox, window: &mut Window) {
        let held = Rc::new(self);
        // One that's held still, or taken away, isn't heard to lift.
        let gone = held.clone();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| {
            if phase.capture() {
                gone.let_go(window);
            }
        });
        let gone = held.clone();
        window.on_mouse_event(move |event: &MouseExitEvent, phase, window, _| {
            // Each step of a finger's scroll ends with one where the finger went down, so
            // that nothing it passes lights. One anywhere else took the finger away.
            let going = gone.finger.get().is_some_and(|it| it.from == event.position);
            if phase.capture() && !going {
                gone.let_go(window);
            }
        });
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            // Only a touchscreen says a scroll has started.
            if event.touch_phase == TouchPhase::Started {
                held.let_go(window);
                if reach.is_hovered(window) {
                    crate::slide::hold_finger(Some(event.position));
                    held.finger.set(Some(Finger {
                        from: event.position,
                        by: Point::default(),
                        slides: false,
                    }));
                }
                return;
            }
            let Some(mut finger) = held.finger.get().filter(|it| it.from == event.position) else {
                return;
            };
            if event.touch_phase == TouchPhase::Ended {
                if finger.slides {
                    cx.stop_propagation();
                }
                return held.let_go(window);
            }
            let ScrollDelta::Pixels(by) = event.delta else {
                return;
            };
            finger.by = finger.by + by;
            let (along, across) = (f32::from(finger.by.x).abs(), f32::from(finger.by.y).abs());
            if !finger.slides && along.max(across) >= FINGER_START {
                // Up or down, it scrolls the page.
                if across >= along {
                    return held.let_go(window);
                }
                finger.slides = true;
                held.dragging.set(true);
                window.focus(&held.focus);
                window.refresh();
            }
            held.finger.set(Some(finger));
            if finger.slides {
                (held.place)(finger.from.x + finger.by.x, window, cx);
                cx.stop_propagation();
            }
        });
    }
}

/// A fat pill filled as far as its value.
#[derive(IntoElement)]
pub struct Scale {
    palette: Option<Style>,
    id: SharedString,
    adjustment: Adjustment,
    label: Option<SharedString>,
    format: Option<Formatter>,
    marks: Vec<(f64, Option<SharedString>)>,
    disabled: bool,
    ring: Option<Ring>,
    on_change: Option<ChangeHandler>,
}

impl Scale {
    /// Drawn in `style` rather than the window's [`Style`], where it's
    /// used as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The scale called `id`, at `adjustment`'s value. Its steps are where
    /// a drag lands.
    pub fn new(id: impl Into<SharedString>, adjustment: Adjustment) -> Self {
        Scale {
            palette: None,
            id: id.into(),
            adjustment,
            label: None,
            format: None,
            marks: Vec::new(),
            disabled: false,
            ring: None,
            on_change: None,
        }
    }

    /// What screen readers call it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// How the value is written, in its bubble and for screen readers:
    /// "62%".
    pub fn format(mut self, format: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    /// A tick under the track at `value`, with `label` under it if given.
    pub fn mark(mut self, value: f64, label: Option<impl Into<SharedString>>) -> Self {
        self.marks.push((value, label.map(Into::into)));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The window's focus ring, round the track while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What a new value does: called with it, in range and on a step.
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The scale drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let Scale {
            id,
            adjustment,
            label,
            format,
            marks,
            disabled,
            ring,
            on_change,
            ..
        } = self;
        let state =
            window.use_keyed_state(SharedString::from(format!("{id}-scale")), cx, |_, cx| {
                ScaleState {
                    focus: cx.focus_handle().tab_stop(true),
                    track: Rc::default(),
                    dragging: Rc::default(),
                    finger: Rc::default(),
                }
            });
        let (focus, track, dragging, finger) = {
            let state = state.read(cx);
            (
                state.focus.clone(),
                state.track.clone(),
                state.dragging.clone(),
                state.finger.clone(),
            )
        };
        let value = adjustment.clamp(adjustment.value);
        let words: SharedString = match &format {
            Some(format) => format(value),
            None => adjustment.format(value).into(),
        };
        let fraction = Adjustment {
            value,
            ..adjustment
        }
        .fraction();
        let change: ChangeHandler = match on_change {
            Some(handler) => handler,
            None => Rc::new(|_, _, _| {}),
        };
        let fill_colour = if disabled { style.muted } else { style.accent };
        let drag_shows = dragging.get() && !disabled;
        // The value over the fill's end, while a drag lasts, on the menu
        // surface as a tooltip is.
        let bubble = drag_shows.then(|| {
            div()
                .absolute()
                .bottom(px(TRACK + 6.))
                .left(skaera::relative(fraction))
                .child(
                    div()
                        .relative()
                        .left(px(-24.))
                        .w(px(48.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .h(px(24.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .bg(style.menu().surface)
                                .border_1()
                                .border_color(style.edge)
                                .shadow(crate::menu::shadows(style))
                                .text_size(text::CAPTION.px())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(style.text)
                                .whitespace_nowrap()
                                .child(words.clone()),
                        ),
                )
        });
        let noted = track.clone();
        let track_element = div()
            .relative()
            .w_full()
            .h(px(TRACK))
            .rounded_full()
            .bg(style.fill)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(skaera::relative(fraction))
                    .rounded_full()
                    .bg(fill_colour),
            )
            .child(
                canvas(move |bounds, _, _| noted.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(bubble)
            .when_some(ring.filter(|_| !disabled), |track, ring| {
                track.child(ring.marker(
                    SharedString::from(format!("{id}-track")).into(),
                    999.,
                    Some(focus.clone()),
                ))
            });
        let ticks = (!marks.is_empty()).then(|| {
            div()
                .relative()
                .w_full()
                .h(px(if marks.iter().any(|(_, label)| label.is_some()) {
                    24.
                } else {
                    8.
                }))
                .children(marks.into_iter().map(|(at, label)| {
                    let at = Adjustment {
                        value: at,
                        ..adjustment
                    }
                    .fraction();
                    div().absolute().top_0().left(skaera::relative(at)).child(
                        div()
                            .relative()
                            .left(px(-40.))
                            .w(px(80.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.))
                            .child(div().w(px(1.5)).h(px(6.)).bg(style.muted))
                            .children(label.map(|label| {
                                div()
                                    .text_size(text::CAPTION.px())
                                    .text_color(style.muted)
                                    .whitespace_nowrap()
                                    .child(label)
                            })),
                    )
                }))
        });
        let selector = id.clone();
        let scale = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .relative()
            .w_full()
            .min_w(px(80.))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(HEIGHT))
                    .flex()
                    .items_center()
                    .child(track_element),
            )
            .children(ticks)
            .role(skaera::Role::Slider)
            .aria_orientation(skaera::Orientation::Horizontal)
            .when_some(label, |scale, label| scale.aria_label(label))
            .aria_numeric_value(value)
            .aria_min_numeric_value(adjustment.lower)
            .aria_max_numeric_value(adjustment.upper)
            .aria_numeric_value_step(adjustment.step)
            .aria_numeric_value_jump(adjustment.page)
            .aria_value(words);
        if disabled {
            return scale.aria_disabled(true).opacity(0.5);
        }
        let adjustment = Adjustment {
            value,
            ..adjustment
        };
        let scale = a11y_steps(scale.track_focus(&focus), adjustment, change.clone());
        let place = {
            let change = change.clone();
            move |x: Pixels, window: &mut Window, cx: &mut App| {
                if let Some(bounds) = track.get() {
                    let to = adjustment.at_fraction(along(x - bounds.left(), bounds.size.width));
                    if to != adjustment.value {
                        change(&to, window, cx);
                    }
                }
            }
        };
        let pressed = (focus.clone(), dragging.clone(), place.clone());
        let held = Held {
            finger,
            dragging: dragging.clone(),
            focus,
            place: place.clone(),
        };
        let following = (dragging, place);
        let keyed = change;
        scale
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let (focus, dragging, place) = &pressed;
                window.focus(focus);
                dragging.set(true);
                place(event.position.x, window, cx);
                window.refresh();
            })
            .on_key_down(move |event, window, cx| {
                let keys = &event.keystroke;
                // Up and down go on to what's over and under it.
                if keys.modifiers.modified() || matches!(keys.key.as_str(), "up" | "down") {
                    return;
                }
                if let Some(to) = adjustment.for_key(&keys.key, true) {
                    if !event.is_held {
                        adjustment.stop_at_end(&keys.key, to, window);
                    }
                    keyed(&to, window, cx);
                    cx.stop_propagation();
                }
            })
            // While a drag lasts, the pointer sets the value wherever it
            // goes, in the window or out of it, until it's let go.
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, reach: Hitbox, window, _| {
                        held.listen(reach, window);
                        let (dragging, place) = &following;
                        if !dragging.get() {
                            return;
                        }
                        let place = place.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                                place(event.position.x, window, cx);
                            }
                        });
                        let dragging = dragging.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                            if phase.capture() {
                                dragging.set(false);
                                window.refresh();
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(HEIGHT)),
            )
    }
}

impl RenderOnce for Scale {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}
