//! A button that opens a menu or a popover: an icon alone (a header's main
//! menu), or a label with a chevron (a sort menu). It keeps its fill while
//! what it opens is open.
//!
//! It keeps whether it's open itself, unless the app says
//! ([`MenuButton::open`]), when the app keeps it and is told of each
//! change ([`MenuButton::on_toggle`]). Opened from the keyboard, the menu's
//! chosen or first item has the focus as it opens.
//!
//! Screen readers hear a button named by its label, that opens a menu (or
//! a dialog, for a popover) and whether it's open. It's a Tab stop; Enter
//! and Space open it, Escape closes it and gives it the focus back.

use super::placement::Align;
use super::{Menu, Popover, PopoverMenu};
use crate::button::{Button, ButtonRole, ButtonSize};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, HasPopup, Pixels,
    SharedString, Stateful, Window, canvas, div,
};
use std::cell::Cell;
use std::rc::Rc;

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type Wrap = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

/// What the button opens.
enum Content {
    None,
    Menu(Menu),
    Popover(Popover),
}

/// What it keeps between frames.
struct MenuButtonState {
    open: bool,
    /// Whether the keyboard opened it.
    keyboard: bool,
    /// Where it was last drawn, for what it opens to open from.
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The button's focus, which a press on it takes.
    focus: FocusHandle,
}

/// A button opening a menu or popover:
/// `MenuButton::new(id).icon("open-menu").label("Menu").menu(menu)`.
///
/// Its element id and debug selector are `id`; its menu's are `{id}-menu`
/// and its popover's are the popover's own. It keeps its state under `id`,
/// which must be unique in the window.
#[derive(IntoElement)]
pub struct MenuButton {
    id: SharedString,
    icon: Option<SharedString>,
    picture: Option<skaera::ImageSource>,
    label: Option<SharedString>,
    menu_label: Option<SharedString>,
    content: Content,
    open: Option<bool>,
    on_toggle: Option<ToggleHandler>,
    role: Option<ButtonRole>,
    align: Align,
    disabled: bool,
    touch: bool,
    min_width: Option<f32>,
    palette: Option<Style>,
    custom: Option<AnyElement>,
    wrap: Option<Wrap>,
    ring: Option<crate::focus::Ring>,
    circular: Option<ButtonSize>,
    pill: bool,
    in_pill: bool,
    floating: bool,
    mobile_header: bool,
    indicator: Option<skaera::Hsla>,
}

impl MenuButton {
    /// A menu button called `id`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        MenuButton {
            id: id.into(),
            icon: None,
            picture: None,
            label: None,
            menu_label: None,
            content: Content::None,
            open: None,
            on_toggle: None,
            role: None,
            align: Align::End,
            disabled: false,
            touch: false,
            min_width: None,
            palette: None,
            custom: None,
            wrap: None,
            ring: None,
            circular: None,
            pill: false,
            in_pill: false,
            floating: false,
            mobile_header: false,
            indicator: None,
        }
    }

    /// Square, as [`Button::circular`], at `size`: an icon menu button among
    /// other such buttons (a game's More beside its favourite).
    pub fn circular(mut self, size: ButtonSize) -> Self {
        self.circular = Some(size);
        self
    }

    /// Round at its ends, as [`Button::pill`]: a circle with an icon alone.
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    /// One of those in a [`crate::ButtonPill`], as [`Button::in_pill`].
    pub fn in_pill(mut self) -> Self {
        self.in_pill = true;
        self
    }

    /// A flat mobile header action, lit while its menu is open.
    pub fn mobile_header(mut self) -> Self {
        self.mobile_header = true;
        self.floating = false;
        self
    }

    /// One floating over a phone's page by itself, as [`Button::floating`]: a main menu alone
    /// at a header's end. Build it in the page's style.
    pub fn floating(mut self) -> Self {
        self.mobile_header = false;
        self.floating = true;
        self
    }

    /// An icon alone on a round button: its label is its tooltip, and what
    /// screen readers say.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A small square picture before its label, as [`Button::picture`]: whose
    /// account it is.
    pub fn picture(mut self, picture: impl Into<skaera::ImageSource>) -> Self {
        self.picture = Some(picture.into());
        self
    }

    /// Something of the app's in the round button in place of an icon: a
    /// portrait. Give it a `label` too, as an icon's.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.custom = Some(child.into_any_element());
        self
    }

    /// What it says, with a chevron after it; on an icon button, its
    /// tooltip and what screen readers say for it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A status dot in `colour` before its label, as
    /// [`Button::indicator`]: a status button's presence ("Online"), its
    /// label saying the same in words.
    pub fn indicator(mut self, colour: skaera::Hsla) -> Self {
        self.indicator = Some(colour);
        self
    }

    /// The menu it opens.
    pub fn menu(mut self, menu: Menu) -> Self {
        self.content = Content::Menu(menu);
        self
    }

    /// What screen readers call its menu; its own label by default.
    pub fn menu_label(mut self, label: impl Into<SharedString>) -> Self {
        self.menu_label = Some(label.into());
        self
    }

    /// The popover it opens: its anchor, whether it's open and its
    /// `on_close` are the button's.
    pub fn popover(mut self, popover: Popover) -> Self {
        self.content = Content::Popover(popover);
        self
    }

    /// Whether what it opens is open, kept by the app. Without it, the
    /// button keeps it.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Told when it opens (`true`) or closes.
    pub fn on_toggle(mut self, toggle: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(toggle));
        self
    }

    /// Its role: flat for an icon (the default), neutral for a label.
    pub fn role(mut self, role: ButtonRole) -> Self {
        self.role = Some(role);
        self
    }

    /// Which edges its menu lines up with along it: the end (the default),
    /// for a header's end.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Drawn faded, taking no clicks or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sized for a touchscreen, its menu's rows too.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Its menu at least this wide ([`PopoverMenu::min_width`]).
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = Some(width);
        self
    }

    /// Drawn in `style` rather than the window's [`Style`], as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The window's focus ring, round the button while it has the focus.
    pub fn focus_ring(mut self, ring: &crate::focus::Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The button passed through `wrap` before what it opens is added: for
    /// an app's debug selector or handlers. Its focus ring is
    /// [`MenuButton::focus_ring`]'s (`wrap` mustn't track another focus).
    pub fn wrap(mut self, wrap: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static) -> Self {
        self.wrap = Some(Box::new(wrap));
        self
    }

    /// The button drawn in `style`, with what it opens.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| MenuButtonState {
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
        // With the window's ring, the button's focus is the ring's, so the
        // ring knows it.
        let focus = match &self.ring {
            Some(ring) => ring.handle(ElementId::Name(self.id.clone()), cx),
            None => focus,
        };
        let controlled = self.open.is_some();
        let open = self.open.unwrap_or(kept) && !self.disabled;
        let popup = match self.content {
            Content::Popover(_) => HasPopup::Dialog,
            _ => HasPopup::Menu,
        };
        let icon_only = self.icon.is_some() || self.custom.is_some();
        let role = self.role.unwrap_or(if icon_only {
            ButtonRole::Flat
        } else {
            ButtonRole::Neutral
        });
        let mut button = Button::new(self.id.clone())
            .role(role)
            .size(if icon_only {
                ButtonSize::Icon
            } else {
                ButtonSize::Small
            })
            .touch(self.touch)
            .disabled(self.disabled)
            .popup(popup, open);
        if let Some(size) = self.circular {
            button = button.circular().size(size);
        }
        if self.mobile_header {
            button = button.mobile_header();
        } else if self.floating {
            button = button.floating();
        } else if self.in_pill {
            button = button.in_pill();
        } else if self.pill {
            button = button.pill();
        }
        if let Some(icon) = self.icon.clone() {
            button = button.icon(icon);
        }
        if let Some(picture) = self.picture.clone() {
            button = button.picture(picture);
        }
        // An icon alone goes by its menu's name, if it has no other.
        let name = self.label.clone().or_else(|| self.menu_label.clone().filter(|_| icon_only));
        if let Some(label) = name {
            button = button.label(label);
        }
        if !icon_only {
            button = button.chevron(true);
        }
        if let Some(colour) = self.indicator {
            button = button.indicator(colour);
        }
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
        let corners = button.radius();
        let selector = self.id.clone();
        let mut button = button
            .build(style)
            .debug_selector(move || selector.to_string())
            .children(self.custom.map(|custom| div().relative().child(custom)));
        if let Some(ring) = &self.ring {
            button = button.child(ring.marker(
                ElementId::Name(self.id.clone()),
                corners,
                Some(focus.clone()),
            ));
        }
        if !self.disabled {
            button = opens(button, focus, open, set.clone());
        }
        if let Some(wrap) = self.wrap {
            button = wrap(button);
        }
        let noted = anchor.clone();
        let close = move |window: &mut Window, cx: &mut App| set(false, false, window, cx);
        let at = anchor.get();
        let content = match (self.content, at) {
            (Content::Menu(menu), Some(at)) => {
                let mut popover = PopoverMenu::new(format!("{}-menu", self.id), menu)
                    .anchor(at)
                    .align(self.align)
                    .open(open)
                    .keyboard(keyboard)
                    .touch(self.touch)
                    .palette(style)
                    .on_close(close);
                if let Some(label) = self.menu_label.or(self.label.clone()) {
                    popover = popover.label(label);
                }
                if self.mobile_header && (self.icon.is_some() || self.picture.is_some()) {
                    if let Some(icon) = self.icon {
                        popover = popover.header_icon(icon);
                    } else if let Some(picture) = self.picture {
                        popover = popover.header_picture(picture, self.label.unwrap_or_default());
                    }
                    button = button.opacity(super::header_trigger_opacity(&self.id, open, window, cx));
                }
                if self.mobile_header {
                    popover = popover.touch(true);
                }
                if let Some(width) = self.min_width {
                    popover = popover.min_width(width);
                }
                Some(popover.into_any_element())
            }
            (Content::Popover(popover), Some(at)) => Some(
                popover
                    .anchor(at)
                    .align(self.align)
                    .open(open)
                    .on_close(close)
                    .into_any_element(),
            ),
            _ => None,
        };
        button
            .child(
                canvas(
                    move |bounds, window, _| {
                        if noted.get() != Some(bounds) {
                            // Moved while open: what it opens follows.
                            if noted.get().is_some() && open {
                                crate::motion::next_frame(window);
                            }
                            noted.set(Some(bounds));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(content.map(|content| div().absolute().child(content)))
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}

/// What opens a popover: a click, as with any button, so a press that goes
/// on to drag moves the window from here too; from the keyboard, Enter or
/// Space as they're let go. The press that closes an open one never gets
/// here: the popover takes it.
///
/// The click takes the focus to the button (`focus`), so Escape gives it
/// back there.
pub(crate) fn opens(
    button: Stateful<Div>,
    focus: FocusHandle,
    open: bool,
    set: Rc<dyn Fn(bool, bool, &mut Window, &mut App)>,
) -> Stateful<Div> {
    button
        .track_focus(&focus.clone())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let keyboard = event.is_keyboard();
            if !keyboard {
                window.focus(&focus);
            }
            set(!open, keyboard, window, cx);
        })
}
