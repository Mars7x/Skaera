//! The rows a [`super::PreferencesGroup`] holds.
//!
//! Every row is at least [`ROW_HEIGHT`] tall, its title in medium weight
//! over an optional muted subtitle in small print, and what it holds at its
//! end. In a row too narrow for both, what it holds wraps under the title,
//! keeping to the end. Each row's element id and debug selector are the id
//! it's given.

use super::{
    CARD_PADDING, INSET_ROW_HEIGHT, INSET_ROW_PADDING, INSET_ROW_RADIUS, ROW_GAP, ROW_HEIGHT,
    ROW_PADDING, caption,
};
use crate::button::{Button, ButtonRole, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::input::entry::{
    CAPS_LOCK, Field, caps_lock_icon, caps_lock_warns, error_under, follow_caps_lock, name_field,
    note_under, reveal_button,
};
use crate::press::{Fill, Within, press_fill, within};
use crate::style::{Style, space, text};
use crate::switch::{Switch, SwitchHover, hover_probe};
use crate::text_input::TextInput;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, ClickEvent, Div, Entity, FontWeight, Haptic, Hsla, Pixels,
    SharedString, Stateful, Window, canvas, div, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
type OpenHandler = Rc<dyn Fn(&Bounds<Pixels>, &mut Window, &mut App) + 'static>;

/// Where a chooser was last drawn, for the app to open its menu from: set
/// by a [`ComboRow`] each frame it's drawn ([`ComboRow::anchor`]).
pub type Anchor = Rc<Cell<Option<Bounds<Pixels>>>>;

/// A row's frame: its least height, the room above and below, and its parts
/// in one line. It never wraps what it holds under its title: a wrapped
/// line was placed under the title without the row growing for it, over
/// the hairline below. The title's own text wraps instead.
pub(crate) fn frame() -> Div {
    div()
        .w_full()
        .min_h(px(ROW_HEIGHT))
        .py(px(ROW_PADDING))
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
}

/// What lights a pressable row, edge to edge across its card: put it first
/// in the row, which must be `relative`. For an app's own row in a
/// [`super::PreferencesGroup`].
pub fn row_fill(id: impl Into<String>, style: &Style) -> Div {
    // On a card, not the page.
    let style = &style.on(style.card);
    lit_place()
        .child(press_fill(
            id,
            Fill {
                rest: style.hover.opacity(0.),
                hover: style.hover,
                pressed: style.pressed,
                radius: LIT_RADIUS,
                spring: false,
            },
        ))
        .child(ring_fills())
}

/// In what lights a row edge to edge, or would ([`lit_place`]): the focus
/// ring goes round that, not round the row's words.
pub(crate) fn ring_fills() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| window.focused_tab_stop_fills(bounds, px(LIT_RADIUS)),
    )
    .absolute()
    .inset_0()
}

/// Where a row on a card lights: [`LIT_INSET`] clear of the card's edges and
/// of the lines between rows.
pub(crate) fn lit_place() -> Div {
    div()
        .absolute()
        .top(px(LIT_GAP))
        .bottom(px(LIT_GAP))
        .left(px(LIT_INSET - CARD_PADDING))
        .right(px(LIT_INSET - CARD_PADDING))
}

/// How far what lights stays from the card's sides, and from the row's top
/// and foot.
pub(crate) const LIT_INSET: f32 = super::INSET_CARD_PADDING;
pub(crate) const LIT_GAP: f32 = LIT_INSET;
/// Its corners.
pub(crate) const LIT_RADIUS: f32 = INSET_ROW_RADIUS;

/// A row's title, in medium weight, over its subtitle in `colour`. It takes
/// the room what the row holds at its end leaves, its text wrapping in it.
pub(crate) fn title_block(
    title: SharedString,
    subtitle: Option<SharedString>,
    colour: Hsla,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(text::BODY.px())
                .line_height(text::BODY.line_px())
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .children(
            subtitle
                .filter(|subtitle| !subtitle.is_empty())
                .map(|subtitle| caption(subtitle, colour)),
        )
}

/// What a row holds at its end, in a line.
pub(crate) fn end() -> Div {
    div()
        .ml_auto()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
}

/// A value at a row's end, in muted text, cut short with an ellipsis.
pub fn row_value(value: impl Into<SharedString>, style: &Style) -> Div {
    div()
        .flex_none()
        .max_w(px(320.))
        .truncate()
        .text_size(text::BODY.px())
        .text_color(style.muted)
        .font_weight(FontWeight::NORMAL)
        .child(value.into())
}

/// How much of a row its value has before it wraps, or a chooser's is cut
/// short, so that the title is never squeezed.
const VALUE_SHARE: f32 = 0.6;

/// An [`ActionRow`]'s value: a long one wraps, and nothing of it is cut.
fn wrapped_value(value: SharedString, style: &Style) -> Div {
    div()
        .ml_auto()
        .min_w_0()
        .max_w(relative(VALUE_SHARE))
        .text_size(text::BODY.px())
        .line_height(text::BODY.line_px())
        .text_color(style.muted)
        .font_weight(FontWeight::NORMAL)
        .text_right()
        .child(value)
}

/// A row: a title, an optional subtitle, things before the title
/// ([`ActionRow::prefix`]) and at the end ([`ActionRow::value`],
/// [`ActionRow::suffix`]). With [`ActionRow::on_click`] the whole row is a
/// button, lit under the pointer, with a chevron at its end.
#[derive(IntoElement)]
pub struct ActionRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    subtitle_colour: Option<Hsla>,
    detail: Option<AnyElement>,
    prefix: Vec<AnyElement>,
    value: Option<SharedString>,
    suffix: Vec<AnyElement>,
    on_click: Option<ClickHandler>,
    inset: bool,
    selected: bool,
    ticked: Option<bool>,
    outside: bool,
    stacked: bool,
}

impl ActionRow {
    /// A row titled `title`, which is its id too until [`ActionRow::id`].
    pub fn new(title: impl Into<SharedString>) -> Self {
        let title = title.into();
        ActionRow {
            id: title.clone(),
            title,
            subtitle: None,
            subtitle_colour: None,
            detail: None,
            prefix: Vec::new(),
            value: None,
            suffix: Vec::new(),
            on_click: None,
            inset: false,
            selected: false,
            ticked: None,
            outside: false,
            stacked: false,
        }
    }

    /// Passive content below the title and subtitle, such as progress.
    /// Keep the row as the only activation target.
    pub fn detail(mut self, detail: impl IntoElement) -> Self {
        self.detail = Some(detail.into_any_element());
        self
    }

    /// Whether it's the row chosen in its list: filled grey (the fill fading
    /// in where it is), and so heard. For a list whose rows each open
    /// something beside it, the one open (a conversation beside a list of
    /// chats).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Whether it's the one picked of a few in its card: a tick at its end,
    /// where the others have none, and heard as a radio button. A click picks
    /// it, so it has no chevron.
    pub fn ticked(mut self, ticked: bool) -> Self {
        self.ticked = Some(ticked);
        self
    }

    /// Whether a click leaves the app, for a page in the browser: a link's
    /// arrow at its end, not the chevron of a page that's inside.
    pub fn outside(mut self, outside: bool) -> Self {
        self.outside = outside;
        self
    }

    /// A row for an inset group ([`super::PreferencesGroup::inset`]): its
    /// own room at either side, shorter, with a rounded highlight.
    pub fn inset(mut self, inset: bool) -> Self {
        self.inset = inset;
        self
    }

    /// Its element id and debug selector, in place of its title.
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
    }

    /// The line under the title. An empty one shows nothing.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The subtitle in `colour`, not muted: the error colour for what went
    /// wrong.
    pub fn subtitle_colour(mut self, colour: Hsla) -> Self {
        self.subtitle_colour = Some(colour);
        self
    }

    /// Something before the title: an icon, a service's mark.
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix.push(prefix.into_any_element());
        self
    }

    /// A value at the end, in muted text, before any suffix. One too long
    /// for its part of the row wraps there.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Something at the end: a button, a check mark. Each one adds another,
    /// in order.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    /// Several things at the end, in order.
    pub fn suffixes(mut self, suffixes: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.suffix
            .extend(suffixes.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// What a click on the row does: the whole row is then a button.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// What it holds at its end on a line of its own under the title, as
    /// wide as the row: for a choice that would leave the title no room
    /// beside it, as at a phone's width.
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let ActionRow {
            id,
            title,
            subtitle,
            subtitle_colour,
            detail,
            prefix,
            value,
            suffix,
            on_click,
            inset,
            selected,
            ticked,
            outside,
            stacked,
        } = self;
        let selector = id.clone();
        let activatable = on_click.is_some();
        let spoken_value = value.clone();
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        let value = value.map(|value| wrapped_value(value, style));
        let mut ends = suffix;
        match ticked {
            Some(true) => {
                ends.push(icon("object-select", 16.).text_color(style.accent).into_any_element())
            }
            None if activatable => {
                let leads = if outside { "external-link" } else { "go-next" };
                ends.push(icon(leads, 16.).text_color(style.muted).into_any_element())
            }
            _ => {}
        }
        // Clickable, the whole row lights under the pointer, rounded and a
        // little clear of the card's edges; an inset row is its own size.
        // The fill goes first, under the text.
        let lit = activatable.then(|| {
            let style = &style.on(style.card);
            if inset { div().absolute().inset_0() } else { lit_place() }
                .child(press_fill(
                    format!("{id}-hover"),
                    Fill {
                        rest: if selected {
                            style.selected
                        } else {
                            style.hover.opacity(0.)
                        },
                        hover: if selected { style.pressed } else { style.hover },
                        pressed: style.pressed,
                        radius: LIT_RADIUS,
                        spring: false,
                    },
                ))
                .when(!inset, |lit| lit.child(ring_fills()))
        });
        let row = frame()
            .when(inset, |row| {
                row.min_h(px(INSET_ROW_HEIGHT))
                    .px(px(INSET_ROW_PADDING))
                    .py(px(8.))
                    .rounded(px(INSET_ROW_RADIUS))
            })
            .id(id)
            .debug_selector(move || selector.to_string())
            .relative()
            .children(lit)
            .map(|row| {
                let start = prefix
                    .into_iter()
                    .map(|prefix| div().flex_none().child(prefix));
                let words = title_block(
                    title.clone(),
                    subtitle,
                    subtitle_colour.unwrap_or(style.muted),
                )
                .children(detail);
                if stacked {
                    let line = || div().w_full().flex().items_center().gap(px(ROW_GAP));
                    row.flex_col()
                        .gap(px(space::S))
                        .child(line().children(start).child(words))
                        .when(value.is_some() || !ends.is_empty(), |row| {
                            let value = value.map(|value| value.ml_0().max_w_full().text_left());
                            row.child(line().children(value).children(ends))
                        })
                } else {
                    row.children(start)
                        .child(words)
                        .children(value.map(|value| value.debug_selector(|| "row-value".into())))
                        .when(!ends.is_empty(), |row| row.child(end().children(ends)))
                }
            })
            .aria_label(title)
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            .when_some(spoken_value, |row, value| row.aria_value(value))
            .when(selected, |row| row.aria_selected(true));
        match on_click {
            None => row.role(skaera::Role::ListItem),
            Some(click) => row
                .tab_index(0)
                .role(match ticked {
                    Some(_) => skaera::Role::RadioButton,
                    None => skaera::Role::Button,
                })
                .when_some(ticked, |row, ticked| {
                    row.aria_toggled(match ticked {
                        true => skaera::Toggled::True,
                        false => skaera::Toggled::False,
                    })
                })
                .on_click(move |event, window, cx| {
                    if ticked.is_some() {
                        window.haptic(Haptic::Click);
                    }
                    click(event, window, cx)
                }),
        }
    }
}

impl RenderOnce for ActionRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// A row with a switch at its end, where a press anywhere on the row
/// toggles it: the row is the control, announced as a switch, and the
/// switch lights while the pointer is anywhere on it.
#[derive(IntoElement)]
pub struct SwitchRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    on: bool,
    keyboard: bool,
    on_toggle: Option<ToggleHandler>,
}

impl SwitchRow {
    /// The row called `id` (its switch keeps its slide under that id too),
    /// titled `title`, its switch on or off.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, on: bool) -> Self {
        SwitchRow {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            on,
            keyboard: true,
            on_toggle: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Whether Enter and Space on the focused row toggle it, as they do
    /// unless an app's own keys already handle its focused controls.
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// What toggling it does: called with whether it's now on.
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let SwitchRow {
            id,
            title,
            subtitle,
            on,
            keyboard,
            on_toggle,
        } = self;
        let selector = id.clone();
        let hover = SwitchHover::default();
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        let mut switch = Switch::new(id.clone(), on).row_hover(hover.clone());
        if let Some(toggle) = &on_toggle {
            let toggle = toggle.clone();
            switch = switch.on_slide(move |on, window, cx| toggle(on, window, cx));
        }
        let row = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .relative()
            .w_full()
            // First, so it paints before the switch: the row lights the
            // switch, not itself.
            .child(hover_probe(hover))
            // It has nothing that lights across it to say so.
            .child(lit_place().child(ring_fills()))
            .role(skaera::Role::Switch)
            .aria_label(title.clone())
            .aria_toggled(if on {
                skaera::Toggled::True
            } else {
                skaera::Toggled::False
            })
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            .child(
                frame()
                    .child(title_block(title, subtitle, style.muted))
                    .child(end().child(switch.build(style))),
            );
        match on_toggle {
            None => row,
            Some(toggle) => row.tab_index(0).on_click(move |event, window, cx| {
                if keyboard || !event.is_keyboard() {
                    window.haptic(Haptic::Click);
                    toggle(&!on, window, cx)
                }
            }),
        }
    }
}

impl RenderOnce for SwitchRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// A row choosing one of several: a small chooser at its end says what's
/// chosen, and a press anywhere on the row opens the app's menu of choices
/// at the chooser ([`ComboRow::on_open`]).
///
/// Menus are the app's own, so the row says where to open one rather than
/// opening it: `on_open` is given the chooser's bounds in the window, as
/// they were last drawn. An app that opens the menu from its own keys too
/// can have the bounds noted each frame ([`ComboRow::anchor`]).
///
/// The chooser's debug selector is `{id}-button`.
#[derive(IntoElement)]
pub struct ComboRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    value: SharedString,
    open: bool,
    touch: bool,
    keyboard: bool,
    anchor: Option<Anchor>,
    on_open: Option<OpenHandler>,
}

impl ComboRow {
    /// The row called `id`, titled `title`, its chooser saying `value`.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        ComboRow {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            value: value.into(),
            open: false,
            touch: false,
            keyboard: true,
            anchor: None,
            on_open: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Whether its menu is open, for screen readers.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The chooser sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Whether Enter and Space on the focused row open the menu, as they do
    /// unless an app's own keys already handle its focused controls.
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// Notes where the chooser is drawn into `anchor`, each frame.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = Some(anchor);
        self
    }

    /// What opening the menu does, given the chooser's bounds in the
    /// window: the app opens its menu there. Called as the pointer goes
    /// down, as native menus open (a popup's grab needs a button still
    /// down), or on Enter or Space.
    pub fn on_open(
        mut self,
        handler: impl Fn(&Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let ComboRow {
            id,
            title,
            subtitle,
            value,
            open,
            touch,
            keyboard,
            anchor,
            on_open,
        } = self;
        // Where the chooser is drawn this frame, for the presses that come
        // after it.
        let drawn: Anchor = Rc::default();
        let noted = drawn.clone();
        let row = Within::default();
        let chooser_id = SharedString::from(format!("{id}-button"));
        let chooser_selector = chooser_id.clone();
        let chooser = Button::new(chooser_id)
            .size(ButtonSize::Small)
            .label(value.clone())
            .chevron(true)
            .touch(touch)
            // The row is what takes the focus, and says what's chosen.
            .spoken_for(true)
            .popup(skaera::HasPopup::Listbox, open)
            .when(on_open.is_some(), |chooser| chooser.within(row.clone()))
            .build(&style.on_card_button())
            .debug_selector(move || chooser_selector.to_string())
            .child(
                canvas(
                    move |bounds, _, _| {
                        noted.set(Some(bounds));
                        if let Some(anchor) = &anchor {
                            anchor.set(Some(bounds));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        let selector = id.clone();
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        let place = within(row);
        let row = frame()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::ComboBox)
            .aria_label(title.clone())
            .aria_value(value)
            .aria_expanded(open)
            .aria_has_popup(skaera::HasPopup::Listbox)
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            // A press anywhere on it opens the menu, from the chooser: that lights.
            .relative()
            .child(place)
            .children(on_open.is_some().then(|| lit_place().child(ring_fills())))
            .child(title_block(title, subtitle, style.muted).relative())
            .child(
                end()
                    .relative()
                    .flex_initial()
                    .min_w_0()
                    .max_w(relative(VALUE_SHARE))
                    .child(chooser),
            );
        match on_open {
            None => row,
            Some(open_menu) => {
                // Opened as it's let go, as every menu.
                row.tab_index(0).on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    if (keyboard || !event.is_keyboard())
                        && let Some(bounds) = drawn.get()
                    {
                        open_menu(&bounds, window, cx);
                    }
                })
            }
        }
    }
}

impl RenderOnce for ComboRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// A row with a text field across it, under its title: the field is the
/// app's [`TextInput`], in the same rounded field as an [`crate::Entry`], and
/// a press anywhere on the pill puts the caret in it. Without a title, the
/// subtitle alone says what the field is for. An error rings the pill in
/// red, its message under it.
///
/// Screen readers hear a group named by the title round the field, which
/// is named by the title too, its error as its description.
///
/// The field's debug selector is `{id}-field`.
#[derive(IntoElement)]
pub struct EntryRow {
    id: SharedString,
    title: Option<SharedString>,
    subtitle: Option<SharedString>,
    input: Entity<TextInput>,
    error: Option<SharedString>,
    disabled: bool,
    password: bool,
    touch: bool,
    ring: Option<Ring>,
}

impl EntryRow {
    /// The row called `id`, showing `input`.
    pub fn new(id: impl Into<SharedString>, input: Entity<TextInput>) -> Self {
        EntryRow {
            id: id.into(),
            title: None,
            subtitle: None,
            input,
            error: None,
            disabled: false,
            password: false,
            touch: false,
            ring: None,
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// What's wrong with what's typed, or `None`.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    /// Drawn faded, its text as it stands, taking no input or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The window's focus ring, round the field while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The row drawn in `style`, with `warning` (Caps Lock) under the field
    /// when there's no error, and `ends` at the field's end.
    fn build_with(
        self,
        style: &Style,
        ends: Vec<AnyElement>,
        warning: Option<SharedString>,
        cx: &mut App,
    ) -> Stateful<Div> {
        let EntryRow {
            id,
            title,
            subtitle,
            input,
            error,
            disabled,
            password: _,
            touch,
            ring,
        } = self;
        let selector = id.clone();
        // Screen readers hear a group round the field, named by the title
        // (or the subtitle alone), so the field's purpose is said as the
        // focus comes into it; the field is named so too.
        let (name, description) = match (&title, &subtitle) {
            (Some(title), subtitle) => (Some(title.clone()), subtitle.clone()),
            (None, subtitle) => (subtitle.clone(), None),
        };
        name_field(
            &input,
            name.clone(),
            error.clone(),
            warning.clone(),
            disabled,
            cx,
        );
        let text = match title {
            Some(title) => Some(title_block(title, subtitle, style.muted)),
            None => subtitle.map(|subtitle| div().child(caption(subtitle, style.muted))),
        };
        let mut field = Field::new(id.clone(), input);
        field.suffix = ends;
        field.error = error.is_some();
        field.disabled = disabled;
        field.touch = touch;
        field.ring = ring;
        let under = match error {
            Some(error) => Some(error_under(error, style).into_any_element()),
            None => warning.map(|warning| {
                note_under(warning, crate::feedback::warning(style)).into_any_element()
            }),
        };
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Group)
            .when_some(name, |row, name| row.aria_label(name))
            .when_some(description, |row, description| {
                row.aria_description(description)
            })
            .w_full()
            .py(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(text)
            .child(field.build(style, cx).w_full())
            .children(under)
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, cx: &mut App) -> Stateful<Div> {
        self.build_with(style, Vec::new(), None, cx)
    }
}

impl RenderOnce for EntryRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// An [`EntryRow`] for a password ([`TextInput::secret`]): with an eye at the
/// field's end to show and hide it, and a warning while Caps Lock is on and
/// the field has the keyboard, as a [`crate::PasswordEntry`] has.
#[derive(IntoElement)]
pub struct PasswordEntryRow(EntryRow);

impl PasswordEntryRow {
    /// The row called `id`, showing `input`.
    pub fn new(id: impl Into<SharedString>, input: Entity<TextInput>) -> Self {
        let mut row = EntryRow::new(id, input);
        row.password = true;
        PasswordEntryRow(row)
    }

    pub fn title(self, title: impl Into<SharedString>) -> Self {
        PasswordEntryRow(self.0.title(title))
    }

    pub fn subtitle(self, subtitle: impl Into<SharedString>) -> Self {
        PasswordEntryRow(self.0.subtitle(subtitle))
    }

    pub fn error(self, error: Option<impl Into<SharedString>>) -> Self {
        PasswordEntryRow(self.0.error(error))
    }

    pub fn disabled(self, disabled: bool) -> Self {
        PasswordEntryRow(self.0.disabled(disabled))
    }

    /// Sized for a touchscreen.
    pub fn touch(self, touch: bool) -> Self {
        PasswordEntryRow(self.0.touch(touch))
    }

    pub fn focus_ring(self, ring: &Ring) -> Self {
        PasswordEntryRow(self.0.focus_ring(ring))
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, window: &Window, cx: &mut App) -> Stateful<Div> {
        let row = self.0;
        let warns = !row.disabled && caps_lock_warns(&row.input, window, cx);
        let mut ends = Vec::new();
        if warns {
            ends.push(caps_lock_icon(style));
        }
        if !row.disabled {
            ends.push(reveal_button(&row.id, &row.input, style, cx).into_any_element());
        }
        let warning = warns.then(|| SharedString::from(CAPS_LOCK));
        follow_caps_lock(row.build_with(style, ends, warning, cx), warns)
    }
}

impl RenderOnce for PasswordEntryRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window, cx)
    }
}

/// A row with one button at its end, called `id` (its debug selector too).
/// The row's own id is `{id}-row`.
#[derive(IntoElement)]
pub struct ButtonRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    label: SharedString,
    role: ButtonRole,
    size: ButtonSize,
    busy: bool,
    disabled: bool,
    touch: bool,
    on_click: Option<ClickHandler>,
}

impl ButtonRow {
    /// The row titled `title`, its button called `id` saying `label`: a
    /// small neutral one, until told otherwise.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> Self {
        ButtonRow {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            label: label.into(),
            role: ButtonRole::Neutral,
            size: ButtonSize::Small,
            busy: false,
            disabled: false,
            touch: false,
            on_click: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The button's role.
    pub fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    /// The button's size.
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// A spinner in the button while what it does is under way.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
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

    /// What a click on the button does.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`, its button passed through `button` first:
    /// for an app that wraps its controls (in a focus ring, say).
    pub fn build_with(
        self,
        style: &Style,
        button: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        self.render_button(style, |built| button(built.build(&style.on_card_button())))
    }

    /// Bind the suffix to its own focus stop using its actual corners.
    pub fn build_with_ring(self, style: &Style, ring: &crate::focus::Ring, cx: &App) -> Stateful<Div> {
        self.render_button(style, |built| built.build_with_ring(&style.on_card_button(), ring, cx))
    }

    fn render_button(self, style: &Style, draw: impl FnOnce(Button) -> Stateful<Div>) -> Stateful<Div> {
        let ButtonRow {
            id,
            title,
            subtitle,
            label,
            role,
            size,
            busy,
            disabled,
            touch,
            on_click,
        } = self;
        let selector = id.clone();
        let mut built = Button::new(id.clone())
            .role(role)
            .size(size)
            .label(label)
            .busy(busy)
            .disabled(disabled)
            .touch(touch);
        if let Some(click) = on_click {
            built = built.on_click(move |event, window, cx| click(event, window, cx));
        }
        // The button says which row it's on: its title (and subtitle) are
        // read after its own label.
        let context = match &subtitle {
            Some(subtitle) if !subtitle.is_empty() => format!("{title}, {subtitle}"),
            _ => title.to_string(),
        };
        let built = draw(built)
            .debug_selector(move || selector.to_string())
            .aria_description(context);
        frame()
            .id(SharedString::from(format!("{id}-row")))
            .role(skaera::Role::ListItem)
            .aria_label(title.clone())
            .child(title_block(title, subtitle, style.muted))
            .child(end().child(built))
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |button| button)
    }
}

impl RenderOnce for ButtonRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}
