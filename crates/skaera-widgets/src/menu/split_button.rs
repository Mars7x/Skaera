//! A main action with a menu of its choices beside it: one pill, a hairline
//! between its halves. The main half does the action; the arrow half opens the
//! menu, and keeps its fill while it's open.
//!
//! Screen readers hear two buttons: the action, named by its label, and
//! the arrow, named by `menu_label` ("Install options"), saying it opens a
//! menu and whether it's open. Each is a Tab stop that Enter and Space
//! press; Escape closes the menu and gives the arrow the focus back.

use super::placement::Align;
use super::{Menu, PopoverMenu};
use crate::icons::icon;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    App, Bounds, ClickEvent, Div, ElementId, FocusHandle, FontWeight, Hsla, Pixels, SharedString,
    Stateful, Window, canvas, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// How tall it is, to a pointer and to touch.
fn height(touch: bool) -> f32 {
    if touch { 48. } else { 40. }
}

struct SplitState {
    open: bool,
    keyboard: bool,
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The button's focus, which a press on it takes.
    focus: FocusHandle,
}

/// A split button: `SplitButton::new(id).label("Install").on_click(..)
/// .menu(menu).menu_label("Install options")`.
///
/// Its halves' element ids and debug selectors are `{id}-main` and
/// `{id}-arrow`, its menu's `{id}-menu`. It keeps whether its menu is open
/// itself, unless the app says ([`SplitButton::open`]).
#[derive(IntoElement)]
pub struct SplitButton {
    id: SharedString,
    label: Option<SharedString>,
    icon: Option<SharedString>,
    menu: Menu,
    menu_label: Option<SharedString>,
    primary: bool,
    open: Option<bool>,
    disabled: bool,
    touch: bool,
    on_click: Option<ClickHandler>,
    on_toggle: Option<ToggleHandler>,
    palette: Option<Style>,
}

impl SplitButton {
    /// A split button called `id`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        SplitButton {
            id: id.into(),
            label: None,
            icon: None,
            menu: Menu::new(),
            menu_label: None,
            primary: false,
            open: None,
            disabled: false,
            touch: false,
            on_click: None,
            on_toggle: None,
            palette: None,
        }
    }

    /// What its main half says.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The icon before its label.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// The menu its arrow opens.
    pub fn menu(mut self, menu: Menu) -> Self {
        self.menu = menu;
        self
    }

    /// What screen readers call its arrow, and its menu: "Install options".
    pub fn menu_label(mut self, label: impl Into<SharedString>) -> Self {
        self.menu_label = Some(label.into());
        self
    }

    /// In the accent, as a page's main action.
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = primary;
        self
    }

    /// Whether its menu is open, kept by the app.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Drawn faded, taking no clicks or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// What its main half does.
    pub fn on_click(
        mut self,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(click));
        self
    }

    /// Told when its menu opens (`true`) or closes.
    pub fn on_toggle(mut self, toggle: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(toggle));
        self
    }

    /// Drawn in `style` rather than the window's [`Style`], as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// Drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.build_with(style, window, cx, |_, half| half)
    }

    /// Drawn in `style`, each half passed through `each` (with its element
    /// id) on its way in: for an app to give it a focus ring.
    pub fn build_with(
        self,
        style: &Style,
        window: &mut Window,
        cx: &mut App,
        mut each: impl FnMut(&ElementId, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| SplitState {
            open: false,
            keyboard: false,
            anchor: Rc::default(),
            focus: cx.focus_handle().tab_stop(true),
        });
        let (kept, keyboard, anchor, focus) = {
            let state = state.read(cx);
            (
                state.open,
                state.keyboard,
                state.anchor.clone(),
                state.focus.clone(),
            )
        };
        let controlled = self.open.is_some();
        let open = self.open.unwrap_or(kept) && !self.disabled;
        let (rest, hover, pressed, ink, hairline): (Hsla, Hsla, Hsla, Hsla, Hsla) = if self.primary
        {
            (
                style.accent,
                style.accent_hover,
                style.accent_pressed(),
                style.on_accent,
                style.on_accent.opacity(0.28),
            )
        } else {
            (
                style.fill,
                style.window_button_hover,
                style.window_button_pressed,
                style.text,
                style.window_button_hover,
            )
        };
        let tall = height(self.touch);
        let set = {
            let toggle = self.on_toggle.clone();
            Rc::new(
                move |to: bool, keyboard: bool, window: &mut Window, cx: &mut App| {
                    state.update(cx, |state, cx| {
                        if !controlled {
                            state.open = to;
                        }
                        state.keyboard = keyboard;
                        cx.notify();
                    });
                    if let Some(toggle) = &toggle {
                        toggle(&to, window, cx);
                    }
                },
            )
        };
        // Each half's fill is the whole button's shape, cut off where the
        // halves meet, so only its outer corners are round.
        let fill_of = |id: &SharedString, open: bool| {
            let round = crate::style::radius::BUTTON;
            let first = id.ends_with("-main");
            div().absolute().inset_0().overflow_hidden().child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(if first { 0. } else { -round }))
                    .right(px(if first { -round } else { 0. }))
                    .child(crate::press::press_fill(
                        format!("{id}-fill"),
                        crate::press::Fill {
                            rest: if open { pressed } else { hover.opacity(0.) },
                            hover: if open { pressed } else { hover },
                            pressed,
                            radius: round,
                            spring: false,
                        },
                    )),
            )
        };
        let half = |id: SharedString| {
            let selector = id.clone();
            div()
                .id(id)
                .debug_selector(move || selector.to_string())
                .role(skaera::Role::Button)
                .h_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .relative()
                .when(!self.disabled, |half| half.tab_index(0))
        };
        let main_id = SharedString::from(format!("{}-main", self.id));
        let mut main = half(main_id.clone())
            .children((!self.disabled).then(|| fill_of(&main_id, false)))
            .rounded_l(px(crate::style::radius::BUTTON))
            .pl(px(18.))
            .pr(px(14.))
            .when_some(self.label.clone(), |main, label| main.aria_label(label))
            .children(
                self.icon
                    .clone()
                    .map(|name| icon(name, 16.).relative().text_color(ink)),
            )
            .children(
                self.label
                    .clone()
                    .map(|label| div().relative().whitespace_nowrap().child(label)),
            );
        if let Some(click) = self.on_click.clone().filter(|_| !self.disabled) {
            main = main.on_click(move |event, window, cx| click(event, window, cx));
        }
        let arrow_id = SharedString::from(format!("{}-arrow", self.id));
        let menu_label = self.menu_label.clone().or_else(|| {
            self.label
                .clone()
                .map(|label| format!("{label} options").into())
        });
        let mut arrow = half(arrow_id.clone())
            .children((!self.disabled).then(|| fill_of(&arrow_id, open)))
            .rounded_r(px(crate::style::radius::BUTTON))
            .pl(px(10.))
            .pr(px(12.))
            .border_l_1()
            .border_color(hairline)
            .when_some(menu_label.clone(), |arrow, label| arrow.aria_label(label))
            .aria_has_popup(skaera::HasPopup::Menu)
            .aria_expanded(open)
            .child(icon("pan-down", 14.).relative().text_color(ink));
        if !self.disabled {
            arrow = super::menu_button::opens(arrow, focus, open, set.clone());
        }
        if let Some(label) = menu_label.clone().filter(|_| !self.disabled) {
            arrow = crate::feedback::Tooltip::new(label).held(open).attach(arrow);
        }
        let main = each(&ElementId::Name(main_id), main);
        let arrow = each(&ElementId::Name(arrow_id), arrow);
        let close = move |window: &mut Window, cx: &mut App| set(false, false, window, cx);
        let menu = anchor.get().map(|at| {
            let mut menu = PopoverMenu::new(format!("{}-menu", self.id), self.menu)
                .anchor(at)
                .align(Align::End)
                .open(open)
                .keyboard(keyboard)
                .touch(self.touch)
                .palette(style)
                .on_close(close);
            if let Some(label) = menu_label {
                menu = menu.label(label);
            }
            div().absolute().child(menu)
        });
        let noted = anchor;
        div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .h(px(tall))
            .rounded(px(crate::style::radius::BUTTON))
            .bg(rest)
            .text_color(ink)
            .text_size(text::BODY.px())
            .font_weight(FontWeight::MEDIUM)
            .map(|split| crate::button::rim(split, style))
            .when(self.disabled, |split| {
                split.opacity(0.5).aria_disabled(true)
            })
            .child(main)
            .child(arrow)
            .child(
                canvas(move |bounds, _, _| noted.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(menu)
    }
}

impl RenderOnce for SplitButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}
