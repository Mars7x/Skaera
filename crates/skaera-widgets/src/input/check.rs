//! Check boxes and radio buttons, and the rows that hold them: [`CheckRow`]
//! and [`RadioRow`], rows with a check or radio before the title.
//!
//! A check is a 20-point rounded square (6-point corners); a radio is a
//! circle. Unchecked, each is the plain fill with an edge; checked, the
//! accent holds a white tick (a dash, mixed) or a white dot. The fill
//! lightens under the pointer and shrinks a little on a press, and a
//! change fades in place: nothing slides.
//!
//! Screen readers hear a check box (or radio button) named by its label,
//! checked, unchecked or mixed, a radio with its place in its group, disabled
//! when it is. Each is a Tab stop; Space and Enter toggle a check and choose a
//! radio. In a row, the whole row is the control. The arrows, on a radio, move
//! the keyboard to the next radio in its group or back; past either end they
//! go on to what's beside the group, as every arrow not taken does. A group's
//! radios are Tab stops one after another; a disabled one in a group stays one
//! (heard as disabled, choosing nothing), as ARIA allows in a group, so the
//! arrows can count their way along it.
//!
//! Over a picture (selection mode on a photo, [`CheckButton::over_picture`])
//! a check is a circle with a white ring and a soft shadow, barely
//! filled, so it reads on a light photo and a dark one; checked, the
//! accent with a white tick. This replaces Jellyfiche's own select-mode circles.

use crate::focus::Ring;
use crate::icons::icon;
use crate::preferences::rows::{end, frame, title_block};
use crate::preferences::{INSET_ROW_HEIGHT, INSET_ROW_PADDING, INSET_ROW_RADIUS};
use crate::press::{Drawn, Fill, ROUND, Within, drawn_press_fill, press_fill, within};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{AnyElement, App, Div, FontWeight, Haptic, Hsla, SharedString, Stateful, Window, div, px};
use std::rc::Rc;

/// How large a check or radio is drawn.
pub const SIZE: f32 = 20.;
/// A check's corners.
pub const CHECK_RADIUS: f32 = 6.;

/// Whether a check is ticked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckState {
    #[default]
    Unchecked,
    Checked,
    /// Some of what it stands for is ticked, some not: a "select all" over
    /// a partly chosen list. Toggling it ticks it.
    Mixed,
}

impl From<bool> for CheckState {
    fn from(checked: bool) -> Self {
        if checked {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        }
    }
}

impl CheckState {
    /// What toggling it makes it: a mixed or unchecked one is checked.
    pub fn toggled(self) -> bool {
        self != CheckState::Checked
    }

    fn spoken(self) -> skaera::Toggled {
        match self {
            CheckState::Unchecked => skaera::Toggled::False,
            CheckState::Checked => skaera::Toggled::True,
            CheckState::Mixed => skaera::Toggled::Mixed,
        }
    }
}

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
type ActivateHandler = Rc<dyn Fn(&skaera::ClickEvent, &mut Window, &mut App) + 'static>;

/// A check's mark, fading in and out with its fill as `state` changes. One
/// ticked when it's first drawn simply is: in a sidebar sliding out, which
/// moves as it was first drawn, the ticks were missing until it stopped.
fn fading(id: &SharedString, state: CheckState, mark: impl IntoElement) -> crate::motion::Reveal {
    let id = SharedString::from(format!("{id}-ticked"));
    crate::motion::reveal_still(id, state != CheckState::Unchecked, mark)
}

/// The box (or circle) alone, `id` its fill's: drawn by a check button and
/// the rows.
fn indicator(
    id: &SharedString,
    state: CheckState,
    radio: bool,
    disabled: bool,
    within: Option<Within>,
    style: &Style,
) -> Div {
    indicator_sized(id, state, radio, disabled, false, SIZE, within, style)
}

/// [`indicator`] `edge` points across, and `over_picture` drawn to read on
/// a photo.
#[allow(clippy::too_many_arguments)]
fn indicator_sized(
    id: &SharedString,
    state: CheckState,
    radio: bool,
    disabled: bool,
    over_picture: bool,
    edge: f32,
    // Where else a press on it counts: its label, or its row.
    within: Option<Within>,
    style: &Style,
) -> Div {
    let on = state != CheckState::Unchecked;
    if over_picture {
        return picture_indicator(id, on, edge, within, style);
    }
    let radius = if radio { ROUND } else { CHECK_RADIUS };
    let fill = if on {
        Fill {
            rest: style.accent,
            hover: style.accent_hover,
            pressed: style.accent_pressed(),
            radius,
            spring: !disabled,
        }
    } else {
        Fill {
            rest: style.fill,
            hover: style.window_button_hover,
            pressed: style.window_button_pressed,
            radius,
            spring: !disabled,
        }
    };
    let fill = if disabled {
        Fill {
            hover: fill.rest,
            pressed: fill.rest,
            ..fill
        }
    } else {
        fill
    };
    // Unticked, its last mark fades away.
    let mark = match (radio, state) {
        (true, _) => div()
                .relative()
                .size(px(8.))
                .rounded_full()
                .bg(style.on_accent),
        (false, CheckState::Mixed) => icon("list-remove", 16.)
            .relative()
            .text_color(style.on_accent),
        (false, _) => icon("object-select", 16.)
            .relative()
            .text_color(style.on_accent),
    };
    let shape = |indicator: Div| {
        if radio {
            indicator.rounded_full()
        } else {
            indicator.rounded(px(CHECK_RADIUS))
        }
    };
    let selector = format!("{id}-box");
    shape(div())
        .debug_selector(move || selector)
        .relative()
        .size(px(SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // The one fill goes from empty to the accent and back.
        .child(drawn_press_fill(
            format!("{id}-fill"),
            fill,
            Drawn {
                within,
                unfelt: true,
                ..Drawn::default()
            },
        ))
        // An edge on the empty box, so it shows on any surface.
        .child(crate::motion::reveal_still(
            SharedString::from(format!("{id}-edge")),
            !on,
            shape(div().absolute().inset_0())
                .border_1()
                .border_color(style.control_edge),
        ))
        .child(fading(id, state, mark))
        .when(disabled, |indicator| indicator.opacity(0.5))
}

/// A check over a picture: a circle with a white ring, barely filled, and
/// a soft shadow, so it shows on a light photo and a dark one (filled
/// dark, Jellyfiche found it read as a hole punched in a folder); checked, the
/// accent with a white tick, fading in place.
fn picture_indicator(
    id: &SharedString,
    on: bool,
    edge: f32,
    within: Option<Within>,
    style: &Style,
) -> Div {
    let white = skaera::white();
    let fill = Fill {
        rest: if on {
            style.accent
        } else {
            white.opacity(0.12)
        },
        hover: if on {
            style.accent_hover
        } else {
            white.opacity(0.24)
        },
        pressed: if on {
            style.accent_pressed()
        } else {
            white.opacity(0.3)
        },
        radius: ROUND,
        spring: true,
    };
    div()
        .relative()
        .size(px(edge))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .shadow(vec![skaera::BoxShadow {
            color: skaera::black().opacity(0.35),
            offset: skaera::point(px(0.), px(0.5)),
            blur_radius: px(2.),
            spread_radius: px(0.),
        }])
        .when(!on, |circle| {
            circle.border(px(1.5)).border_color(white.opacity(0.9))
        })
        .child(drawn_press_fill(
            format!("{id}-fill"),
            fill,
            Drawn {
                within,
                unfelt: true,
                ..Drawn::default()
            },
        ))
        .child(crate::motion::reveal_still(
            SharedString::from(format!("{id}-ticked")),
            on,
            icon("object-select", (edge * 0.64).round())
                .relative()
                .text_color(style.on_accent),
        ))
}

/// Moves the keyboard to the next radio in its group (or back) on an arrow
/// key, past either end going on to what's beside the group
/// (`Window::focus_toward`): only within the group (`place`, its position from
/// 1 of its size), whose radios are Tab stops one after another. A radio
/// without a place in a group stays put.
fn radio_arrows(element: Stateful<Div>, place: Option<(usize, usize)>) -> Stateful<Div> {
    let Some((position, size)) = place.filter(|(position, size)| *size > 1 && *position >= 1)
    else {
        return element;
    };
    let from = (position - 1).min(size - 1);
    element.on_key_down(move |event, window, cx| {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        let to = match keys.key.as_str() {
            "down" | "right" if from + 1 < size => from + 1,
            "up" | "left" if from > 0 => from - 1,
            _ => return,
        };
        cx.stop_propagation();
        crate::navigation::move_focus(from, to, window);
    })
}

/// A [`CheckButton::flat`]'s row: its circle, then its label.
fn flat_row(
    id: SharedString,
    state: CheckState,
    label: Option<SharedString>,
    (colour, trail): (skaera::Hsla, f32),
    disabled: bool,
    style: &Style,
) -> Stateful<Div> {
    let selector = id.clone();
    let clear = style.hover.opacity(0.);
    let mark = match state {
        CheckState::Unchecked => None,
        CheckState::Mixed => Some("list-remove"),
        CheckState::Checked => Some("object-select"),
    };
    // Filled over the ring, fading in as a check's box does.
    let filled = {
        let mark = mark.unwrap_or("object-select");
        div()
            .absolute()
            .inset_0()
            .rounded_full()
            .bg(colour)
            .flex()
            .items_center()
            .justify_center()
            // The page's own colour reads on any seen against the page.
            .child(icon(mark, 14.).text_color(skaera::rgb(crate::style::Colours::of(style.light).main)))
    };
    let filled = fading(&id, state, filled);
    let ring = div().absolute().inset_0().rounded_full().border_2().border_color(colour);
    let circle = crate::pixels::snapped(
        div()
            .relative()
            .flex_none()
            .size(px(SIZE))
            .child(ring)
            .child(filled),
    );
    div()
        .id(id.clone())
        .debug_selector(move || selector.to_string())
        .relative()
        .w_full()
        .h(px(crate::style::size::control_height(false)))
        .pl(px(crate::style::space::M))
        .pr(px(trail))
        .flex()
        .items_center()
        .gap(px(crate::style::space::M))
        .text_size(text::BODY.px())
        .text_color(style.text)
        .when(disabled, |row| row.opacity(0.5))
        .child(crate::press::press_fill(
            format!("{id}-fill"),
            crate::press::Fill {
                rest: clear,
                hover: if disabled { clear } else { style.hover },
                pressed: if disabled { clear } else { style.pressed },
                radius: crate::style::radius::ROW,
                spring: false,
            },
        ))
        .child(circle)
        .child(div().relative().flex_1().min_w_0().text_fade().children(label))
}

/// A check box or radio button, with its label after it (a press on the
/// label toggles it too).
#[derive(IntoElement)]
pub struct CheckButton {
    id: SharedString,
    state: CheckState,
    radio: bool,
    label: Option<SharedString>,
    detail: Option<SharedString>,
    place: Option<(usize, usize)>,
    disabled: bool,
    spoken_for: bool,
    over_picture: bool,
    size: f32,
    flat: Option<(skaera::Hsla, f32)>,
    touch: bool,
    ring: Option<Ring>,
    on_toggle: Option<ToggleHandler>,
}

impl CheckButton {
    /// A check box called `id`, ticked or not (or [`CheckState::Mixed`]).
    pub fn new(id: impl Into<SharedString>, state: impl Into<CheckState>) -> Self {
        CheckButton {
            id: id.into(),
            state: state.into(),
            radio: false,
            label: None,
            detail: None,
            place: None,
            disabled: false,
            spoken_for: false,
            over_picture: false,
            size: SIZE,
            flat: None,
            touch: false,
            ring: None,
            on_toggle: None,
        }
    }

    /// Drawn to read over a picture: a circle with a white ring and a soft
    /// shadow, the accent once checked (selection mode on a photo or a
    /// file's tile).
    pub fn over_picture(mut self, over: bool) -> Self {
        self.over_picture = over;
        self
    }

    /// Drawn as a row as wide as it's given, its check a circle at the start
    /// in `colour`: filled with a tick while it's on, a ring while it's not.
    /// For what a sidebar shows or hides that has a colour of its own, such
    /// as calendars. Its label ends `trail` points short of the row's end,
    /// for something of the row's own to be laid over that.
    pub fn flat(mut self, colour: skaera::Hsla, trail: f32) -> Self {
        self.flat = Some((colour, trail));
        self
    }

    /// How large it's drawn ([`SIZE`] unless said): 22 on a grid's tile,
    /// 18 on a list row's picture.
    pub fn size(mut self, edge: f32) -> Self {
        self.size = edge;
        self
    }

    /// Sized for a touchscreen: the box is drawn no larger, but the whole line
    /// it's on takes a press.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// A radio button called `id`, the chosen one in its group or not. The app
    /// keeps which is chosen, and says where each is in its group
    /// ([`CheckButton::group`]).
    pub fn radio(id: impl Into<SharedString>, active: bool) -> Self {
        CheckButton {
            radio: true,
            ..CheckButton::new(id, active)
        }
    }

    /// What it says, after it, and what screen readers call it.
    /// A line under the label saying more, quieter: screen readers hear it
    /// as the check's description.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A radio's place in its group: `position` (from 1) of `size`.
    pub fn group(mut self, position: usize, size: usize) -> Self {
        self.place = Some((position, size));
        self
    }

    /// Drawn faded, taking no clicks or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Drawn for a row that speaks for it, takes the focus and toggles it.
    pub fn spoken_for(mut self, spoken_for: bool) -> Self {
        self.spoken_for = spoken_for;
        self
    }

    /// The window's focus ring, round it while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What toggling it does: called with whether it's now checked (a
    /// radio, always `true`: choosing it). Taken by reference, so
    /// `cx.listener` makes one.
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// The check drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let CheckButton {
            id,
            state,
            radio,
            label,
            detail,
            place,
            disabled,
            spoken_for,
            over_picture,
            size,
            flat,
            touch,
            ring,
            on_toggle,
        } = self;
        let selector = id.clone();
        let has_label = label.is_some();
        let place_of = Within::default();
        let boxed = |id: SharedString, selector: SharedString| div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .flex()
            .flex_none()
            // With a detail, the box beside the label's line, the detail
            // under the label.
            .when(detail.is_some(), |check| check.items_start())
            .when(detail.is_none(), |check| check.items_center())
            .when(touch, |check| check.min_h(px(INSET_ROW_HEIGHT)).min_w(px(INSET_ROW_HEIGHT)))
            .gap(px(10.))
            .child(crate::pixels::snapped(indicator_sized(
                &id,
                state,
                radio,
                disabled,
                over_picture,
                size,
                Some(place_of.clone()),
                style,
            )))
            // A press on the label is one on the box.
            .child(within(place_of))
            .children(label.clone().map(|label| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_size(text::BODY.px())
                    .line_height(text::BODY.line_px())
                    .font_weight(FontWeight::NORMAL)
                    .text_color(style.text)
                    .child(label)
                    .children(detail.clone().map(|detail| {
                        div()
                            .text_size(text::SECONDARY.px())
                            .line_height(text::SECONDARY.line_px())
                            .text_color(style.muted)
                            .child(detail)
                    }))
            }));
        let mut check = match flat {
            Some(flat) => flat_row(id.clone(), state, label.clone(), flat, disabled, style)
                .when(touch, |row| row.h(px(crate::style::size::control_height(true)))),
            None => boxed(id.clone(), selector),
        };
        if spoken_for {
            return check;
        }
        check = check
            .role(if radio {
                skaera::Role::RadioButton
            } else {
                skaera::Role::CheckBox
            })
            .aria_toggled(state.spoken())
            .when_some(label, |check, label| check.aria_label(label))
            .when_some(detail, |check, detail| check.aria_description(detail))
            .when_some(place, |check, (position, size)| {
                check.aria_position_in_set(position).aria_size_of_set(size)
            })
            .when(disabled, |check| check.aria_disabled(true));
        // A disabled radio in a group stays a Tab stop, for the arrows.
        if disabled && !(radio && place.is_some()) {
            return check;
        }
        check = check.tab_index(0);
        if radio {
            check = radio_arrows(check, place);
        }
        if disabled {
            return check;
        }
        if let Some(toggle) = on_toggle {
            check = check
                .on_click(move |_, window, cx| {
                    window.haptic(Haptic::Click);
                    toggle(&(radio || state.toggled()), window, cx)
                });
        }
        // The ring round a labelled check is as round as a row's, not the
        // box's: round the label too, the box's corners read as square.
        let ring_radius = if flat.is_some() {
            crate::style::radius::ROW
        } else if over_picture {
            ROUND
        } else if has_label {
            crate::style::radius::ROW
        } else {
            CHECK_RADIUS
        };
        match ring {
            Some(ring) => ring.control(check, id.into(), ring_radius, cx),
            None => check,
        }
    }
}

impl RenderOnce for CheckButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// A row in a [`crate::PreferencesGroup`] with a check before its title:
/// the whole row toggles it, lit under the pointer edge to edge.
///
/// Screen readers hear a check box named by its title, its subtitle as its
/// description. The row is a Tab stop; Space and Enter toggle it.
#[derive(IntoElement)]
pub struct CheckRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    subtitle_colour: Option<Hsla>,
    state: CheckState,
    radio: Option<(usize, usize)>,
    prefix: Vec<AnyElement>,
    detail: Vec<AnyElement>,
    suffix: Vec<AnyElement>,
    inset: bool,
    disabled: bool,
    ring: Option<Ring>,
    on_toggle: Option<ToggleHandler>,
    on_activate: Option<ActivateHandler>,
}

impl CheckRow {
    /// The row called `id` (its debug selector too), titled `title`, its
    /// check ticked or not (or [`CheckState::Mixed`]).
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        state: impl Into<CheckState>,
    ) -> Self {
        CheckRow {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            subtitle_colour: None,
            state: state.into(),
            radio: None,
            prefix: Vec::new(),
            detail: Vec::new(),
            suffix: Vec::new(),
            inset: false,
            disabled: false,
            ring: None,
            on_toggle: None,
            on_activate: None,
        }
    }

    /// Something between the check and the title: an icon.
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix.push(prefix.into_any_element());
        self
    }

    /// Something under the title and subtitle: a bar of a drive's room.
    pub fn detail(mut self, detail: impl IntoElement) -> Self {
        self.detail.push(detail.into_any_element());
        self
    }

    /// Something at the row's end: a size. Each one adds another, in order.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    /// A row for a list of its own rather than a group's card (a dialog's
    /// choices): its own room at either side, lit as a rounded pill.
    pub fn inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }

    /// The line under the title. An empty one shows nothing.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The subtitle in `colour`, not muted: a warning.
    pub fn subtitle_colour(mut self, colour: Hsla) -> Self {
        self.subtitle_colour = Some(colour);
        self
    }

    /// Drawn faded, taking no clicks or focus. Its subtitle says why.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The window's focus ring, round the row while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What toggling it does: called with whether it's now checked.
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let CheckRow {
            id,
            title,
            subtitle,
            subtitle_colour,
            state,
            radio,
            prefix,
            detail,
            suffix,
            inset,
            disabled,
            ring,
            on_toggle,
            on_activate,
        } = self;
        let selector = id.clone();
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        // The whole row lights under the pointer, edge to edge across the
        // card as an action row's does (an inset one as a rounded pill);
        // first, so it's under the text.
        let lit = (!disabled).then(|| {
            let style = &style.on(style.card);
            if inset { div().absolute().inset_0() } else { crate::preferences::lit_place() }
                .child(press_fill(
                    format!("{id}-hover"),
                    Fill {
                        rest: style.hover.opacity(0.),
                        hover: style.hover,
                        pressed: style.pressed,
                        radius: INSET_ROW_RADIUS,
                        spring: false,
                    },
                ))
                .when(!inset, |lit| lit.child(crate::preferences::ring_fills()))
        });
        let place_of = Within::default();
        let words = subtitle_colour.unwrap_or(style.muted);
        let text = if detail.is_empty() {
            title_block(title.clone(), subtitle, words)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(title_block(title.clone(), subtitle, words).flex_none())
                .children(detail)
        };
        let mut row = frame()
            .when(inset, |row| {
                row.min_h(px(INSET_ROW_HEIGHT))
                    .px(px(INSET_ROW_PADDING))
                    .rounded(px(INSET_ROW_RADIUS))
            })
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .children(lit)
            .child(crate::pixels::snapped(indicator(
                &id,
                state,
                radio.is_some(),
                false,
                (!disabled).then(|| place_of.clone()),
                style,
            )))
            .child(within(place_of))
            .children(
                prefix
                    .into_iter()
                    .map(|prefix| div().relative().flex_none().child(prefix)),
            )
            .child(text.relative())
            .when(!suffix.is_empty(), |row| {
                row.child(end().relative().children(suffix))
            })
            .role(if radio.is_some() {
                skaera::Role::RadioButton
            } else {
                skaera::Role::CheckBox
            })
            .aria_label(title)
            .aria_toggled(state.spoken())
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            .when_some(radio, |row, (position, size)| {
                row.aria_position_in_set(position).aria_size_of_set(size)
            });
        if disabled {
            row = row.aria_disabled(true).opacity(0.5);
            // A disabled radio in a group stays a Tab stop, for the arrows.
            return match radio {
                Some(place) => radio_arrows(row.tab_index(0), Some(place)),
                None => row,
            };
        }
        row = row.tab_index(0);
        if radio.is_some() {
            row = radio_arrows(row, radio);
        }
        if let Some(toggle) = on_toggle {
            let chooses = radio.is_some();
            row = row
                .on_click(move |_, window, cx| {
                    window.haptic(Haptic::Click);
                    toggle(&(chooses || state.toggled()), window, cx)
                });
        }
        if let Some(activate) = on_activate {
            row = row.on_click(move |event, window, cx| activate(event, window, cx));
        }
        match ring {
            Some(ring) if inset => ring.control(row, id.into(), INSET_ROW_RADIUS, cx),
            Some(ring) => ring.card_row(row, id.into(), cx),
            None => row,
        }
    }
}

impl RenderOnce for CheckRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// A row in a [`crate::PreferencesGroup`] with a radio before its title,
/// one of a group of choices: the whole row chooses it. As [`CheckRow`],
/// heard as a radio button with its place in its group.
#[derive(IntoElement)]
pub struct RadioRow(CheckRow);

impl RadioRow {
    /// The row called `id`, titled `title`, the chosen one or not, at
    /// `position` (from 1) of `size` in its group.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        active: bool,
        position: usize,
        size: usize,
    ) -> Self {
        let mut row = CheckRow::new(id, title, active);
        row.radio = Some((position, size));
        RadioRow(row)
    }

    pub fn subtitle(self, subtitle: impl Into<SharedString>) -> Self {
        RadioRow(self.0.subtitle(subtitle))
    }

    pub fn subtitle_colour(self, colour: Hsla) -> Self {
        RadioRow(self.0.subtitle_colour(colour))
    }

    pub fn disabled(self, disabled: bool) -> Self {
        RadioRow(self.0.disabled(disabled))
    }

    pub fn prefix(self, prefix: impl IntoElement) -> Self {
        RadioRow(self.0.prefix(prefix))
    }

    pub fn detail(self, detail: impl IntoElement) -> Self {
        RadioRow(self.0.detail(detail))
    }

    pub fn suffix(self, suffix: impl IntoElement) -> Self {
        RadioRow(self.0.suffix(suffix))
    }

    pub fn inset(self, inset: bool) -> Self {
        RadioRow(self.0.inset(inset))
    }

    pub fn focus_ring(self, ring: &Ring) -> Self {
        RadioRow(self.0.focus_ring(ring))
    }

    /// What choosing it does. Given the click (or key) that chose it, so
    /// `cx.listener` makes one.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&skaera::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.0.on_activate = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        self.0.build(style, cx)
    }
}

impl RenderOnce for RadioRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}
