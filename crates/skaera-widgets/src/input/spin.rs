//! Numbers, and the [`Adjustment`] they and the [`crate::Scale`] share.
//!
//! A spin button is a filled pill: minus, the number, plus. The buttons
//! are flat circles, lit under the pointer, faded at the limits. Typing a
//! number while it has the keyboard edits it in place (underlined), Enter
//! or Tab setting it, Escape leaving it as it was.
//!
//! Keys, while it has the keyboard: Up and Down a step, Page Up and Page
//! Down a page, Home and End the least and most, digits (and `.` and `-`)
//! to type a number, Backspace to take one back. The mouse wheel steps it
//! once it's been pressed or Tabbed to, so scrolling a page past it never
//! changes it.
//!
//! Screen readers hear a spin button named by its label, with its number,
//! least, most and step, and the number as words ("20 MB/s"). They can step
//! it (increment, decrement) and set it.

use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::preferences::rows::{end, frame, title_block};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    App, Div, FocusDirection, FocusHandle, FontWeight, KeyDownEvent, Pixels, ScrollDelta,
    ScrollWheelEvent, SharedString, Stateful, Window, div, px,
};
use std::rc::Rc;

/// A number's range and steps: where it is between `lower` and `upper`, how
/// far a step and a page move it, and how many decimal places it keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjustment {
    pub value: f64,
    pub lower: f64,
    pub upper: f64,
    pub step: f64,
    pub page: f64,
    pub digits: usize,
}

impl Adjustment {
    /// `value` between `lower` and `upper`, stepping by 1 and paging by 10,
    /// in whole numbers.
    pub fn new(value: f64, lower: f64, upper: f64) -> Self {
        Adjustment {
            value,
            lower,
            upper: upper.max(lower),
            step: 1.,
            page: 10.,
            digits: 0,
        }
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    pub fn page(mut self, page: f64) -> Self {
        self.page = page;
        self
    }

    /// How many decimal places it keeps and shows.
    pub fn digits(mut self, digits: usize) -> Self {
        self.digits = digits;
        self
    }

    /// `value` kept between the limits and rounded to its places.
    pub fn clamp(&self, value: f64) -> f64 {
        let scale = 10f64.powi(self.digits as i32);
        let rounded = (value.clamp(self.lower, self.upper) * scale).round() / scale;
        // Rounding can step just past a limit that isn't on a place.
        rounded.clamp(self.lower, self.upper)
    }

    /// The value moved by `by`, kept in range.
    pub fn moved(&self, by: f64) -> f64 {
        self.clamp(self.value + by)
    }

    /// Where the value sits between the limits, 0 to 1.
    pub fn fraction(&self) -> f32 {
        if self.upper <= self.lower {
            return 0.;
        }
        ((self.value - self.lower) / (self.upper - self.lower)).clamp(0., 1.) as f32
    }

    /// The value at `fraction` of the way between the limits, on a step.
    pub fn at_fraction(&self, fraction: f32) -> f64 {
        let raw = self.lower + (self.upper - self.lower) * f64::from(fraction.clamp(0., 1.));
        let stepped = if self.step > 0. {
            self.lower + ((raw - self.lower) / self.step).round() * self.step
        } else {
            raw
        };
        self.clamp(stepped)
    }

    /// The value `key` moves it to, if it's one of the keys that do:
    /// `arrows` takes Left and Right too (a scale's).
    pub fn for_key(&self, key: &str, arrows: bool) -> Option<f64> {
        match key {
            "up" => Some(self.moved(self.step)),
            "down" => Some(self.moved(-self.step)),
            "right" if arrows => Some(self.moved(self.step)),
            "left" if arrows => Some(self.moved(-self.step)),
            "pageup" => Some(self.moved(self.page)),
            "pagedown" => Some(self.moved(-self.page)),
            "home" => Some(self.lower),
            "end" => Some(self.upper),
            _ => None,
        }
    }

    /// The arrow `key` leading to `to`, the value it has already: at its
    /// end, which the focus ring shows.
    pub(crate) fn stop_at_end(&self, key: &str, to: f64, window: &mut Window) {
        if let Some(direction) = FocusDirection::from_key(key)
            && (to - self.value).abs() < f64::EPSILON
        {
            window.stop_focus(direction);
        }
    }

    /// The value as a number with its places: "3", "0.25".
    pub fn format(&self, value: f64) -> String {
        format!("{value:.*}", self.digits)
    }
}

/// What a changed value does.
pub(crate) type ChangeHandler = Rc<dyn Fn(&f64, &mut Window, &mut App) + 'static>;
/// How a value is written, where it isn't just the number.
pub(crate) type Formatter = Rc<dyn Fn(f64) -> SharedString + 'static>;

/// A spin button's state between frames: its focus, a number being
/// typed (and whether Enter found it no number), and a wheel's part-steps.
struct SpinState {
    focus: FocusHandle,
    typing: Option<String>,
    invalid: bool,
    wheel: f32,
}

/// What typed text sets a spin button to: `None` when it isn't a number.
fn typed_number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|number| number.is_finite())
}

/// How far a touchpad scrolls for one step.
const WHEEL_STEP: f32 = 24.;

/// A number with minus and plus either side of it.
#[derive(IntoElement)]
pub struct SpinButton {
    palette: Option<Style>,
    id: SharedString,
    adjustment: Adjustment,
    label: Option<SharedString>,
    format: Option<Formatter>,
    disabled: bool,
    touch: bool,
    ring: Option<Ring>,
    on_change: Option<ChangeHandler>,
}

impl SpinButton {
    /// Drawn in `style` rather than the window's [`Style`], where it's
    /// used as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The spin button called `id`, at `adjustment`'s value.
    pub fn new(id: impl Into<SharedString>, adjustment: Adjustment) -> Self {
        SpinButton {
            palette: None,
            id: id.into(),
            adjustment,
            label: None,
            format: None,
            disabled: false,
            touch: false,
            ring: None,
            on_change: None,
        }
    }

    /// What screen readers call it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// How the number is written: "20 MB/s". Typing still takes a plain
    /// number.
    pub fn format(mut self, format: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The window's focus ring, round the pill while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What a new value does: called with it, already in range and on its
    /// places. Taken by reference, so `cx.listener` makes one.
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The spin button drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let SpinButton {
            id,
            adjustment,
            label,
            format,
            disabled,
            touch,
            ring,
            on_change,
            ..
        } = self;
        let state =
            window.use_keyed_state(SharedString::from(format!("{id}-spin")), cx, |_, cx| {
                SpinState {
                    focus: cx.focus_handle().tab_stop(true),
                    typing: None,
                    invalid: false,
                    wheel: 0.,
                }
            });
        let focus = state.read(cx).focus.clone();
        let change: ChangeHandler = match on_change {
            Some(handler) => handler,
            None => Rc::new(|_, _, _| {}),
        };
        // A number typed is set once the keyboard goes elsewhere, as on
        // Enter; one that isn't a number goes back to the value, shown.
        if !focus.is_focused(window) && state.read(cx).typing.is_some() {
            let typed = state.update(cx, |state, _| {
                state.invalid = false;
                state.typing.take()
            });
            if let Some(number) = typed.as_deref().and_then(typed_number) {
                let (change, number) = (change.clone(), adjustment.clamp(number));
                window.defer(cx, move |window, cx| change(&number, window, cx));
            }
        }
        let typing = state.read(cx).typing.clone();
        let invalid = typing.is_some() && state.read(cx).invalid;
        let value = adjustment.clamp(adjustment.value);
        let words: SharedString = match &format {
            Some(format) => format(value),
            None => adjustment.format(value).into(),
        };
        let (height, _) = ButtonSize::Icon.metrics(touch);
        let step_button =
            |name: &'static str, icon: &'static str, label: &'static str, by: f64, off: bool| {
                let (change, state) = (change.clone(), state.clone());
                let button_id = SharedString::from(format!("{id}-{name}"));
                let selector = button_id.clone();
                Button::new(button_id)
                    .circular()
                    .size(ButtonSize::Icon)
                    .touch(touch)
                    .icon(icon)
                    .label(label)
                    .disabled(disabled || off)
                    // The pill is the Tab stop.
                    .tab_stop(false)
                    .on_click(move |_, window, cx| {
                        let to = with_typed(adjustment, &state, cx).moved(by);
                        change(&to, window, cx)
                    })
                    // They light on the pill, not the page.
                    .build(&style.on(style.fill))
                    .debug_selector(move || selector.to_string())
            };
        let minus = step_button(
            "down",
            "list-remove",
            "Decrease",
            -adjustment.step,
            value <= adjustment.lower,
        );
        let plus = step_button(
            "up",
            "list-add",
            "Increase",
            adjustment.step,
            value >= adjustment.upper,
        );
        let shown: SharedString = typing.clone().map(Into::into).unwrap_or(words.clone());
        let number = div()
            .min_w(px(44.))
            .px(px(4.))
            .flex()
            .justify_center()
            .text_size(text::BODY.px())
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .when(typing.is_some(), |number| number.underline())
            // Enter found no number in it: in red, until it's mended or
            // left.
            .when(invalid, |number| number.text_color(style.error))
            .child(shown);
        let selector = id.clone();
        let spin = div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(height))
            .rounded(px(crate::style::radius::BUTTON))
            .bg(style.fill)
            .map(|spin| crate::button::rim(spin, style))
            .text_color(style.text)
            .child(minus)
            .child(number)
            .child(plus)
            .role(skaera::Role::SpinButton)
            .when_some(label, |spin, label| spin.aria_label(label))
            .aria_numeric_value(value)
            .aria_min_numeric_value(adjustment.lower)
            .aria_max_numeric_value(adjustment.upper)
            .aria_numeric_value_step(adjustment.step)
            .aria_numeric_value_jump(adjustment.page)
            .aria_value(words)
            .when(invalid, |spin| spin.aria_invalid(true));
        if disabled {
            return spin.aria_disabled(true).opacity(0.5);
        }
        let spin = spin.track_focus(&focus);
        let spin = a11y_steps(spin, adjustment, change.clone());
        let pressed = focus.clone();
        let keys = (state.clone(), change.clone());
        let wheel = (state.clone(), change, focus.clone());
        let spin = spin
            // A press anywhere on it gives it the keyboard (and the wheel).
            .on_mouse_down(skaera::MouseButton::Left, move |_, window, _| {
                window.focus(&pressed);
            })
            .on_key_down(move |event, window, cx| {
                if spin_key(event, adjustment, &keys.0, &keys.1, window, cx) {
                    cx.stop_propagation();
                }
            })
            .on_scroll_wheel(move |event, window, cx| {
                let (state, change, focus) = &wheel;
                if !focus.is_focused(window) {
                    return;
                }
                if let Some(to) = wheel_step(event, adjustment, state, window, cx) {
                    change(&to, window, cx);
                }
                cx.stop_propagation();
            });
        match ring {
            Some(ring) => spin.child(ring.marker(id.into(), crate::style::radius::BUTTON, Some(focus))),
            None => spin,
        }
    }
}

impl RenderOnce for SpinButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}

/// Lets screen readers step a number and set it.
pub(crate) fn a11y_steps(
    element: Stateful<Div>,
    adjustment: Adjustment,
    change: ChangeHandler,
) -> Stateful<Div> {
    let (up, down) = (change.clone(), change.clone());
    element
        .on_a11y_action(skaera::AccessibleAction::Increment, move |_, window, cx| {
            up(&adjustment.moved(adjustment.step), window, cx)
        })
        .on_a11y_action(skaera::AccessibleAction::Decrement, move |_, window, cx| {
            down(&adjustment.moved(-adjustment.step), window, cx)
        })
        .on_a11y_action(
            skaera::AccessibleAction::SetValue,
            move |data, window, cx| {
                if let Some(skaera::accesskit::ActionData::NumericValue(to)) = data {
                    change(&adjustment.clamp(*to), window, cx)
                }
            },
        )
}

/// `adjustment` at the number being typed, if there is one, which steps go on
/// from; it's no longer being typed.
fn with_typed(
    adjustment: Adjustment,
    state: &skaera::Entity<SpinState>,
    cx: &mut App,
) -> Adjustment {
    let typed = state.update(cx, |state, cx| {
        cx.notify();
        state.invalid = false;
        state.typing.take()
    });
    match typed.as_deref().and_then(typed_number) {
        Some(number) => Adjustment {
            value: adjustment.clamp(number),
            ..adjustment
        },
        None => adjustment,
    }
}

/// A key on a focused spin button: steps, or typing. Whether it took it.
fn spin_key(
    event: &KeyDownEvent,
    adjustment: Adjustment,
    state: &skaera::Entity<SpinState>,
    change: &ChangeHandler,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let keys = &event.keystroke;
    let modifiers = keys.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return false;
    }
    let key = keys.key.as_str();
    let typing = state.read(cx).typing.clone();
    let set = |text: Option<String>, cx: &mut App| {
        state.update(cx, |state, cx| {
            state.typing = text;
            state.invalid = false;
            cx.notify();
        })
    };
    match (key, typing) {
        // Enter on what isn't a number keeps it, shown in red, to mend or
        // leave with Escape.
        ("enter", Some(text)) if typed_number(&text).is_none() && !text.trim().is_empty() => {
            state.update(cx, |state, cx| {
                state.invalid = true;
                cx.notify();
            });
            true
        }
        ("enter" | "tab", Some(text)) => {
            set(None, cx);
            if let Some(number) = typed_number(&text) {
                change(&adjustment.clamp(number), window, cx);
            }
            // Tab goes on to the next control once the number is set.
            key == "enter"
        }
        ("escape", Some(_)) => {
            set(None, cx);
            true
        }
        ("backspace", Some(mut text)) => {
            text.pop();
            set(Some(text), cx);
            true
        }
        _ => {
            if adjustment.for_key(key, false).is_some()
                && let Some(to) = with_typed(adjustment, state, cx).for_key(key, false)
            {
                if !event.is_held {
                    adjustment.stop_at_end(key, to, window);
                }
                change(&to, window, cx);
                return true;
            }
            let typed = keys.key_char.as_deref().unwrap_or(keys.key.as_str());
            let number_key = typed.len() == 1
                && typed
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
            if number_key {
                let mut text = state.read(cx).typing.clone().unwrap_or_default();
                text.push_str(typed);
                set(Some(text), cx);
                return true;
            }
            false
        }
    }
}

/// The value a wheel turn moves a number to: a step a notch, or a step
/// every [`WHEEL_STEP`] of a touchpad's scroll. Up is more.
fn wheel_step(
    event: &ScrollWheelEvent,
    adjustment: Adjustment,
    state: &skaera::Entity<SpinState>,
    _window: &mut Window,
    cx: &mut App,
) -> Option<f64> {
    let steps = match event.delta {
        ScrollDelta::Lines(lines) if lines.y > 0. => 1.,
        ScrollDelta::Lines(lines) if lines.y < 0. => -1.,
        ScrollDelta::Lines(_) => 0.,
        ScrollDelta::Pixels(pixels) => state.update(cx, |state, _| {
            state.wheel += f32::from(pixels.y);
            let whole = (state.wheel / WHEEL_STEP).trunc();
            state.wheel -= whole * WHEEL_STEP;
            whole
        }),
    };
    (steps != 0.).then(|| {
        with_typed(adjustment, state, cx).moved(f64::from(steps) * adjustment.step)
    })
}

/// A row in a [`crate::PreferencesGroup`] with a [`SpinButton`] at its end.
/// The spin button is named by the row's title, its subtitle its description.
#[derive(IntoElement)]
pub struct SpinRow {
    palette: Option<Style>,
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    spin: SpinButton,
}

impl SpinRow {
    /// The row called `id` (its spin button is `{id}-spin`), titled
    /// `title`, at `adjustment`'s value.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        adjustment: Adjustment,
    ) -> Self {
        let id = id.into();
        let title = title.into();
        SpinRow {
            palette: None,
            spin: SpinButton::new(format!("{id}-spin"), adjustment).label(title.clone()),
            id,
            title,
            subtitle: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Drawn in `style` rather than the window's [`Style`], where it's
    /// used as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// How the number is written.
    pub fn format(mut self, format: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.spin = self.spin.format(format);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.spin = self.spin.disabled(disabled);
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.spin = self.spin.touch(touch);
        self
    }

    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.spin = self.spin.focus_ring(ring);
        self
    }

    /// What a new value does.
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.spin = self.spin.on_change(handler);
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let SpinRow {
            id,
            title,
            subtitle,
            spin,
            ..
        } = self;
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        let spin = spin
            .build(style, window, cx)
            .when_some(description, |spin, description| {
                spin.aria_description(description)
            });
        let selector = id.clone();
        frame()
            .id(id)
            .debug_selector(move || selector.to_string())
            .child(title_block(title, subtitle, style.muted))
            .child(end().child(spin))
    }
}

impl RenderOnce for SpinRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}

/// How far `pixels` is along `width` from its start, 0 to 1.
pub(crate) fn along(pixels: Pixels, width: Pixels) -> f32 {
    if width <= px(0.) {
        return 0.;
    }
    (f32::from(pixels) / f32::from(width)).clamp(0., 1.)
}
