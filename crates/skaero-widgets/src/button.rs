//! Buttons: one [`Button`] with a role (what it does) and a size (where it
//! sits), drawn as pills.
//!
//! - [`ButtonSize::Large`], 40 points high: a page's or a dialog's main
//!   actions.
//! - [`ButtonSize::Medium`], 32 points: filter chips and tabs.
//! - [`ButtonSize::Small`], 34 points: a button on a settings row, and a
//!   chooser with a chevron.
//! - [`ButtonSize::Icon`], 36 points round: an icon alone, in a header or
//!   toolbar; [`Button::chosen`] keeps it lit while what it toggles is on.
//!
//! Every one paints its fill with [`press_fill`], so it lightens under the
//! pointer over [`crate::motion::HOVER_IN`] and back over
//! [`crate::motion::HOVER_OUT`], fades a press in and out, and (large and
//! medium) springs: the fill shrinks 6% on a press and overshoots a little
//! as it's let go.
//!
//! A button is built with the palette to draw in ([`Button::build`]), into
//! a plain `Stateful<Div>` an app can go on styling and giving handlers to;
//! or, drawn in the window's palette, used as an element itself.
//!
//! As GTK's `GtkButton`: screen readers hear a button called by its label,
//! pressed or not once it's been told [`Button::chosen`] (a toggle button),
//! busy while its spinner turns, disabled when it is, and opening a menu
//! when it has a chevron. It's a Tab stop unless disabled or
//! [`Button::spoken_for`]; Enter and Space press it. Its focus ring is the
//! app's ([`crate::focus::Ring::control`] round what `build` returns).

use crate::icons::icon;
use crate::press::{Fill, ROUND, rimmed_press_fill};
use crate::progress::Spinner;
use crate::style::{Style, size, text};
use skaero::prelude::*;
use skaero::{
    App, ClickEvent, Div, FontWeight, Hsla, SharedString, Stateful, Window, div, px,
    transparent_black,
};

/// What a button does, which sets its colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonRole {
    /// The main action: the accent, with white text. One to a page or dialog.
    Primary,
    /// Cancel and other actions: a plain fill.
    #[default]
    Neutral,
    /// Irreversible actions: tinted GNOME red, its label in red.
    Destructive,
    /// No fill until the pointer is over it, or it's [`Button::chosen`]:
    /// chips, tabs and icon buttons.
    Flat,
}

/// Where a button sits, which sets its height and padding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    /// 40 points: the main actions.
    #[default]
    Large,
    /// 32 points: chips and tabs.
    Medium,
    /// 34 points: a button on a settings row, or a chooser.
    Small,
    /// 36 points round, holding only an icon.
    Icon,
}

impl ButtonSize {
    /// The height, and the padding at either side, for a pointer or (with
    /// `touch`) a finger.
    pub fn metrics(self, touch: bool) -> (f32, f32) {
        // To touch, the large and icon buttons take the controls' touch
        // height; the smaller ones grow less, to stay smaller.
        let small_touch = size::control_height(true) - 8.;
        match (self, touch) {
            (ButtonSize::Large, false) => (40., 28.),
            (ButtonSize::Large, true) => (size::control_height(true), 28.),
            (ButtonSize::Medium, false) => (32., 14.),
            (ButtonSize::Medium, true) => (small_touch, 14.),
            (ButtonSize::Small, false) => (34., 20.),
            (ButtonSize::Small, true) => (small_touch, 20.),
            (ButtonSize::Icon, touch) => (size::control_height(touch), 0.),
        }
    }

    /// How large its icon is drawn.
    pub fn icon_size(self) -> f32 {
        match self {
            ButtonSize::Icon => 18.,
            _ => 16.,
        }
    }

    /// Whether a press springs the fill: the large and medium buttons. The
    /// small ones on settings rows and icon buttons just change colour.
    pub fn springs(self) -> bool {
        matches!(self, ButtonSize::Large | ButtonSize::Medium)
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button: give it a label or an icon (or both), a role and a size, and
/// what a click does.
///
/// ```ignore
/// Button::new("add-game").primary().icon("list-add").label("Add game")
///     .on_click(|_, window, cx| ...)
///     .build(&style)
/// ```
#[derive(IntoElement)]
pub struct Button {
    id: SharedString,
    role: ButtonRole,
    size: ButtonSize,
    icon: Option<SharedString>,
    busy: bool,
    label: Option<SharedString>,
    chevron: bool,
    chosen: bool,
    /// Whether it's been told [`Button::chosen`]: a toggle button.
    toggle: bool,
    /// Whether it opens a popover, and whether that's open.
    popup: Option<(skaero::HasPopup, bool)>,
    disabled: bool,
    touch: bool,
    spoken_for: bool,
    tab_stop: bool,
    circular: bool,
    tooltip: Option<crate::feedback::Tooltip>,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// A neutral large button called `id`, with nothing in it yet.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Button {
            id: id.into(),
            role: ButtonRole::default(),
            size: ButtonSize::default(),
            icon: None,
            busy: false,
            label: None,
            chevron: false,
            chosen: false,
            toggle: false,
            popup: None,
            disabled: false,
            touch: false,
            spoken_for: false,
            tab_stop: true,
            circular: false,
            tooltip: None,
            on_click: None,
        }
    }

    pub fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    /// The main action, in the accent.
    pub fn primary(self) -> Self {
        self.role(ButtonRole::Primary)
    }

    /// An irreversible action.
    pub fn destructive(self) -> Self {
        self.role(ButtonRole::Destructive)
    }

    /// Unfilled until the pointer is over it or it's chosen.
    pub fn flat(self) -> Self {
        self.role(ButtonRole::Flat)
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// The icon before its label, or the icon alone on an icon button.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A spinner in the icon's place, while what the button does is under
    /// way.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// What it says; on an icon button, what screen readers say for it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A chevron after the label: the button opens a list to choose from.
    pub fn chevron(mut self, chevron: bool) -> Self {
        self.chevron = chevron;
        self
    }

    /// A flat button that's chosen: a chip or tab that's the one shown, or
    /// an icon button whose panel is open. It's filled, and the change
    /// fades.
    ///
    /// Screen readers hear a button told this, either way, as a toggle
    /// button, pressed while it's chosen.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self.toggle = true;
        self
    }

    /// It opens a popover (`kind`: a menu, a dialog), open or not, as a
    /// `GtkMenuButton`: screen readers hear that it opens one and whether
    /// it's open (not a toggle button), and it keeps its fill while it is.
    pub fn popup(mut self, kind: skaero::HasPopup, open: bool) -> Self {
        self.popup = Some((kind, open));
        self
    }

    /// Whether it's filled as chosen: told so, or its popover is open.
    fn lit(&self) -> bool {
        self.chosen || self.popup.is_some_and(|(_, open)| open)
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

    /// Drawn for a control that speaks for it, such as a settings row
    /// whose whole width is the button: it isn't announced or focused on
    /// its own.
    pub fn spoken_for(mut self, spoken_for: bool) -> Self {
        self.spoken_for = spoken_for;
        self
    }

    /// Whether Tab stops on it, as it does unless it's disabled. A button
    /// inside another control (a password entry's eye) isn't one, as
    /// GTK's aren't: screen readers still find and press it.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// libadwaita's `.circular` style: a circle as high as its size
    /// (34, 36 or 40 points), holding its icon alone, flat until the
    /// pointer is over it (give it another role after, such as
    /// [`Button::primary`], for one main action beside a game's art). Its
    /// label is what screen readers say and its tooltip, unless it's given
    /// a tooltip of its own.
    pub fn circular(mut self) -> Self {
        self.circular = true;
        self.role = ButtonRole::Flat;
        self
    }

    /// A tooltip saying what it does, for an icon button: shown on hover
    /// and keyboard focus ([`crate::feedback::Tooltip`]). Not for a button
    /// whose label shows: a tooltip never repeats what's on screen.
    pub fn tooltip(mut self, tooltip: impl Into<crate::feedback::Tooltip>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// What a click does, unless the button's [`Button::disabled`].
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Its fill at rest, under the pointer and pressed, and its text colour,
    /// in `style`.
    fn colours(&self, style: &Style) -> (Fill, Hsla) {
        let spring = self.size.springs();
        let (rest, hover, pressed, ink) = match self.role {
            ButtonRole::Primary => (
                style.accent,
                style.accent_hover,
                style.accent_hover,
                style.on_accent,
            ),
            ButtonRole::Neutral if self.lit() => (
                style.window_button_pressed,
                style.window_button_pressed,
                style.window_button_pressed,
                style.text,
            ),
            ButtonRole::Neutral => (
                style.fill,
                style.window_button_hover,
                style.window_button_pressed,
                style.text,
            ),
            // High contrast keeps the solid red: nothing is translucent.
            ButtonRole::Destructive if style.high_contrast => (
                style.destructive,
                style.destructive_hover,
                style.destructive_hover,
                style.on_accent,
            ),
            // Tinted red, its words in red, as libadwaita's
            // `.destructive-action` in a dialog: it stands out without
            // shouting louder than the way back.
            ButtonRole::Destructive => {
                let tint = |light: f32, dark: f32| {
                    style
                        .destructive
                        .opacity(if style.light { light } else { dark })
                };
                (
                    tint(0.13, 0.32),
                    tint(0.2, 0.42),
                    tint(0.27, 0.5),
                    style.error,
                )
            }
            ButtonRole::Flat => {
                let lit = self.lit();
                let rest = if lit {
                    style.selected
                } else {
                    transparent_black()
                };
                let hover = if lit { style.selected } else { style.fill };
                // A chip or tab that isn't chosen reads quieter than the one
                // that is; an icon stays in the text colour.
                let ink = if lit || self.size != ButtonSize::Medium {
                    style.text
                } else {
                    style.muted
                };
                (rest, hover, style.window_button_hover, ink)
            }
        };
        let fill = if self.disabled {
            Fill {
                rest,
                hover: rest,
                pressed: rest,
                radius: ROUND,
                spring: false,
            }
        } else {
            Fill {
                rest,
                hover,
                pressed,
                radius: ROUND,
                spring,
            }
        };
        (fill, ink)
    }

    /// The button drawn in `style`, as a `Stateful<Div>` to go on with.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let (fill, ink) = self.colours(style);
        let (height, padding) = self.size.metrics(self.touch);
        let icon_only = self.size == ButtonSize::Icon || self.circular;
        let icon_size = if self.circular && self.size == ButtonSize::Large {
            18.
        } else {
            self.size.icon_size()
        };
        let id = self.id.clone();
        let mut button = div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .h(px(height))
            .rounded_full()
            .text_color(ink)
            .text_size(text::BODY.px())
            .font_weight(FontWeight::MEDIUM);
        button = if icon_only {
            button.w(px(height))
        } else {
            button.px(px(padding))
        };
        // A rim on frosted glass: round a neutral button always, round a
        // flat one while chosen. Icon buttons have none. It's drawn with the
        // fill, so a press shrinks both together.
        let rim = style.rim.and_then(|rim| match self.role {
            ButtonRole::Neutral => Some(rim),
            ButtonRole::Flat if !icon_only && self.lit() => Some(rim),
            _ => None,
        });
        if !self.spoken_for {
            // Its label is drawn as plain text, which screen readers don't
            // hear, so the button carries it.
            button = button
                .role(skaero::Role::Button)
                .when_some(self.label.clone(), |button, label| button.aria_label(label))
                .when(self.toggle, |button| {
                    button.aria_toggled(if self.chosen {
                        skaero::Toggled::True
                    } else {
                        skaero::Toggled::False
                    })
                })
                .when(self.busy, |button| button.aria_busy(true))
                .when(self.disabled, |button| button.aria_disabled(true))
                .when(self.chevron, |button| {
                    button.aria_has_popup(skaero::HasPopup::Menu)
                })
                .when_some(self.popup, |button, (kind, open)| {
                    button.aria_has_popup(kind).aria_expanded(open)
                });
        }
        if self.disabled {
            button = button.opacity(0.5);
        } else if !self.spoken_for && self.tab_stop {
            button = button.tab_index(0);
        }
        let leading = if self.busy {
            Some(
                Spinner::new(SharedString::from(format!("{id}-spinner")), icon_size, ink)
                    .decorative()
                    .into_any_element(),
            )
        } else {
            self.icon
                .map(|name| icon(name, icon_size).text_color(ink).into_any_element())
        };
        button = button
            .child(rimmed_press_fill(id.to_string(), fill, rim))
            .children(leading)
            .when(!icon_only, |button| {
                button.children(
                    self.label
                        .clone()
                        .map(|label| div().relative().whitespace_nowrap().child(label)),
                )
            })
            .when(self.chevron, |button| {
                button.child(icon("pan-down", 14.).text_color(ink))
            });
        let button = match self.on_click {
            Some(handler) if !self.disabled => button.on_click(handler),
            _ => button,
        };
        // A circular button is an icon alone: its label is its tooltip,
        // unless it has one of its own.
        let tooltip = match (self.tooltip, self.circular, self.label) {
            (Some(tooltip), _, _) => Some(tooltip),
            (None, true, Some(label)) => Some(crate::feedback::Tooltip::new(label)),
            (None, _, _) => None,
        };
        match tooltip {
            Some(tooltip) if !self.disabled && !self.spoken_for => tooltip.attach(button),
            _ => button,
        }
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// A rim round a control on frosted glass ([`Style::rim`]), as the neutral
/// buttons have; nothing elsewhere.
pub fn rim<E: Styled>(element: E, style: &Style) -> E {
    match style.rim {
        Some(rim) => element.border_1().border_color(rim),
        None => element,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaero::{Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext};
    use std::cell::Cell;
    use std::rc::Rc;

    struct Buttons {
        clicks: Rc<Cell<usize>>,
    }

    impl Render for Buttons {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let button = |id: &'static str, disabled: bool| {
                let clicks = self.clicks.clone();
                Button::new(id)
                    .label("Go")
                    .disabled(disabled)
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                    .build(&style)
                    .debug_selector(move || id.into())
            };
            div()
                .flex()
                .gap(px(8.))
                .child(button("enabled", false))
                .child(button("disabled", true))
        }
    }

    fn click(window: &mut skaero::VisualTestContext, selector: &'static str) {
        let at = window.debug_bounds(selector).unwrap().center();
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        window.run_until_parked();
    }

    #[skaero::test]
    fn a_disabled_button_takes_no_click(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let clicks = Rc::new(Cell::new(0));
        let (_, window) = cx.add_window_view(|_, _| Buttons {
            clicks: clicks.clone(),
        });
        window.run_until_parked();
        click(window, "enabled");
        assert_eq!(clicks.get(), 1);
        click(window, "disabled");
        assert_eq!(clicks.get(), 1, "the disabled button clicked");
    }

    #[test]
    fn sizes_are_skiffs_pills() {
        assert_eq!(ButtonSize::Large.metrics(false), (40., 28.));
        assert_eq!(ButtonSize::Medium.metrics(false), (32., 14.));
        assert_eq!(ButtonSize::Small.metrics(false), (34., 20.));
        assert_eq!(ButtonSize::Icon.metrics(false).0, 36.);
        assert_eq!(ButtonSize::Icon.metrics(true).0, 48.);
        assert_eq!(ButtonSize::Large.metrics(true).0, 48.);
    }

    #[test]
    fn a_disabled_button_stays_at_rest() {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        let (fill, _) = Button::new("x").primary().disabled(true).colours(&style);
        assert_eq!((fill.hover, fill.pressed), (fill.rest, fill.rest));
        assert!(!fill.spring);
        let (fill, ink) = Button::new("x").flat().size(ButtonSize::Medium).colours(&style);
        assert_eq!(fill.rest, transparent_black());
        assert_eq!(ink, style.muted);
    }

    struct Kinds {
        clicks: Rc<Cell<usize>>,
    }

    impl Render for Kinds {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let clicks = self.clicks.clone();
            div()
                .flex()
                .child(
                    Button::new("save")
                        .primary()
                        .label("Save")
                        .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                        .build(&style),
                )
                .child(
                    Button::new("off")
                        .label("Unavailable")
                        .disabled(true)
                        .build(&style),
                )
                .child(
                    Button::new("search")
                        .flat()
                        .size(ButtonSize::Icon)
                        .icon("system-search")
                        .label("Search")
                        .chosen(true)
                        .build(&style),
                )
                .child(
                    Button::new("syncing")
                        .label("Syncing")
                        .busy(true)
                        .build(&style),
                )
                .child(
                    Button::new("sort")
                        .label("Sort")
                        .chevron(true)
                        .build(&style),
                )
                .child(
                    Button::new("inside")
                        .label("Spoken for")
                        .spoken_for(true)
                        .build(&style),
                )
        }
    }

    #[skaero::test]
    fn screen_readers_hear_each_kind_of_button(cx: &mut TestAppContext) {
        use crate::a11y_tests::{all, find};
        use skaero::{HasPopup, Role, Toggled};
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (_, window) = cx.add_window_view(|_, _| Kinds {
            clicks: Rc::default(),
        });
        let nodes = window.a11y_tree();
        // Every button is named, the spoken-for one left out, and the busy
        // one's spinner not heard on its own.
        assert_eq!(all(&nodes, Role::Button).len(), 5);
        assert!(all(&nodes, Role::ProgressIndicator).is_empty());
        let save = find(&nodes, Role::Button, "Save");
        assert!(!save.is_disabled() && save.toggled().is_none());
        assert!(find(&nodes, Role::Button, "Unavailable").is_disabled());
        assert_eq!(
            find(&nodes, Role::Button, "Search").toggled(),
            Some(Toggled::True)
        );
        assert!(find(&nodes, Role::Button, "Syncing").is_busy());
        assert_eq!(
            find(&nodes, Role::Button, "Sort").has_popup(),
            Some(HasPopup::Menu)
        );
    }

    #[skaero::test]
    fn the_keyboard_presses_a_button_and_passes_a_disabled_one(cx: &mut TestAppContext) {
        use crate::a11y_tests::{focused, press};
        use skaero::Role;
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let clicks = Rc::new(Cell::new(0));
        let (_, window) = cx.add_window_view(|_, _| Kinds {
            clicks: clicks.clone(),
        });
        window.run_until_parked();
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Button, "Save".into())));
        press(window, "enter");
        press(window, "space");
        assert_eq!(clicks.get(), 2);
        // Tab goes past the disabled button to the next.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Button, "Search".into())));
    }
}
