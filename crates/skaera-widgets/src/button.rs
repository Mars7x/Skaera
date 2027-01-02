//! A [`Button`] uses a rounded rectangle by default. Its role and size
//! determine the corner radius. Reserve [`Button::pill`] for Play and Launch.
//!
//! Touch enlarges the hit area while keeping these visible sizes:
//!
//! - [`ButtonSize::Large`], 40 points high: a page's or a dialog's main
//!   actions.
//! - [`ButtonSize::Medium`], 32 points: filter chips and tabs.
//! - [`ButtonSize::Small`], 34 points: a button on a settings row, and a
//!   chooser with a chevron.
//! - [`ButtonSize::Icon`] shows a 36-point rounded square in a header or
//!   toolbar. [`Button::chosen`] keeps it lit while its action is active.
//!
//! The fill follows [`crate::press`]. It lightens under the
//! pointer over [`crate::motion::HOVER_IN`] and back over
//! [`crate::motion::HOVER_OUT`], fades a press in and out, and (large and
//! medium) springs: the fill shrinks 6% on a press and overshoots a little
//! as it's let go.
//!
//! A button is built with the palette to draw in ([`Button::build`]), into
//! a plain `Stateful<Div>` an app can go on styling and giving handlers to;
//! or, drawn in the window's palette, used as an element itself.
//!
//! Screen readers hear a button called by its label, pressed or not once it's
//! been told [`Button::chosen`] (a toggle button), busy while its spinner
//! turns, disabled when it is, and opening a menu when it has a chevron. It's
//! a Tab stop unless disabled or [`Button::spoken_for`]; Enter and Space press
//! it. Its focus ring is the app's ([`crate::focus::Ring::control`] round what
//! `build` returns).
//!
//! Two more things a button can show:
//!
//! - **How far its work has got** ([`Button::progress`]): the fill grows
//!   from its start to its end under the label, gliding to each new figure,
//!   or sweeps across while how far isn't known. A game's Install becomes
//!   its download, its label how far it's got ("Downloading 42%"). Screen
//!   readers hear the button with its progress as its value (0 to 100), or
//!   busy while it isn't known. With the desktop's animations off the fill
//!   steps to each figure, and an unknown one's sliver stands still.
//! - **A status dot** before its label ([`Button::indicator`], the
//!   [`crate::feedback::status_indicator`]'s dot): a status button's
//!   "Online". The label says the same in words; the dot isn't heard.

use crate::icons::icon;
use crate::navigation::{BUTTON_PILL_INSET, Give, floating_palette};
use crate::press::{Drawn, Fill, ROUND, Within, drawn_press_fill};
use crate::progress::{Spinner, progress_fill, sweep_fill};
use crate::style::{Style, radius, size, text};
use skaera::prelude::*;
use skaera::{
    App, ClickEvent, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window, div, px,
};

/// What a button does, which sets its colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonRole {
    /// The main action: the accent, with white text. One to a page or dialog.
    Primary,
    /// Cancel and other actions: a plain fill.
    #[default]
    Neutral,
    /// Irreversible actions: tinted red, its label in red.
    Destructive,
    /// No fill until the pointer is over it, or it's [`Button::chosen`]:
    /// chips, tabs and icon buttons.
    Flat,
    /// On a picture, blurring it ([`Button::glass`]).
    Glass,
    /// The main action on a picture ([`Button::white`]).
    White,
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
    /// A 36-point rounded square holding only an icon.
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

    /// How large its icon is drawn: as they are everywhere, so their lines
    /// are as thick.
    pub fn icon_size(self) -> f32 {
        16.
    }

}

/// A picture on a button ([`Button::picture`]), and how round its corners are.
pub(crate) const PICTURE: f32 = 22.;
pub(crate) const PICTURE_RADIUS: f32 = 6.;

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
    picture: Option<skaera::ImageSource>,
    busy: bool,
    label: Option<SharedString>,
    chevron: bool,
    quiet: bool,
    chosen: bool,
    /// Whether it's been told [`Button::chosen`]: a toggle button.
    toggle: bool,
    /// Whether it opens a popover, and whether that's open.
    popup: Option<(skaera::HasPopup, bool)>,
    disabled: bool,
    touch: bool,
    spoken_for: bool,
    within: Option<Within>,
    tab_stop: bool,
    circular: bool,
    /// It springs under a press though it's flat ([`Button::in_pill`]).
    springs: bool,
    mobile_header: bool,
    outlined: bool,
    form_header: bool,
    compact_label: bool,
    /// It's a pill over the page by itself ([`Button::floating`]).
    floats: bool,
    tooltip: Option<crate::feedback::Tooltip>,
    shortcut: Option<SharedString>,
    /// How far its work has got (`Some(None)`: not known), drawn as its
    /// fill.
    progress: Option<Option<f32>>,
    /// A status dot's colour, before its label.
    indicator: Option<Hsla>,
    /// Its corner radius, where it isn't a pill ([`Button::corners`]).
    corners: Option<f32>,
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
            picture: None,
            busy: false,
            label: None,
            chevron: false,
            quiet: false,
            chosen: false,
            toggle: false,
            popup: None,
            disabled: false,
            touch: false,
            spoken_for: false,
            within: None,
            tab_stop: true,
            circular: false,
            springs: false,
            mobile_header: false,
            outlined: false,
            form_header: false,
            compact_label: false,
            floats: false,
            tooltip: None,
            shortcut: None,
            progress: None,
            indicator: None,
            corners: None,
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

    /// Leading Cancel in a form header. Supply the translated label separately.
    pub fn form_cancel(self) -> Self {
        self.form_action().flat()
    }

    /// Trailing form action. Set the role afterwards for a destructive response.
    pub fn form_action(mut self) -> Self {
        self.form_header = true;
        self.primary().size(ButtonSize::Small).corners(radius::HIGHLIGHT)
    }

    /// An irreversible action.
    pub fn destructive(self) -> Self {
        self.role(ButtonRole::Destructive)
    }

    /// Lies on a picture, which shows through it blurred. Its words are white
    /// in either style, as what's written on a picture is.
    pub fn glass(self) -> Self {
        self.role(ButtonRole::Glass)
    }

    /// The main action on a picture: white in either style, with black text.
    /// The accent could be a colour the picture has too.
    pub fn white(self) -> Self {
        self.role(ButtonRole::White)
    }

    /// Unfilled until the pointer is over it or it's chosen.
    pub fn flat(self) -> Self {
        self.role(ButtonRole::Flat)
    }

    /// A compact optional action with a rim that follows the press.
    pub fn outlined(mut self) -> Self {
        self.outlined = true;
        self.springs = true;
        self.flat()
            .quiet()
            .size(ButtonSize::Small)
            .corners(radius::COMPACT)
    }

    /// Tighter sides for labelled choices in a dense row. Height stays unchanged.
    pub fn compact_label(mut self) -> Self {
        self.compact_label = true;
        self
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

    /// A small square picture before its label, its corners a little round,
    /// such as an account's face.
    pub fn picture(mut self, picture: impl Into<skaera::ImageSource>) -> Self {
        self.picture = Some(picture.into());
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

    /// It opens a popover (`kind`: a menu, a dialog), open or not: screen
    /// readers hear that it opens one and whether it's open (not a toggle
    /// button), and it keeps its fill while it is.
    pub fn popup(mut self, kind: skaera::HasPopup, open: bool) -> Self {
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

    /// Receive presses and keyboard focus from the enclosing row, but hover locally.
    pub(crate) fn within(mut self, place: Within) -> Self {
        self.within = Some(place);
        self
    }

    /// Whether Tab stops on it, as it does unless it's disabled. A button
    /// inside another control (a password entry's eye) isn't one: screen
    /// readers still find and press it.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Override the default radius to align a button with a surrounding corner.
    pub fn corners(mut self, radius: f32) -> Self {
        self.corners = Some(radius);
        self
    }

    /// Give the main Play or Launch action fully rounded ends. A Play tab keeps its
    /// tab highlight. Use the default corners for Install, Update, Retry and Stop.
    /// For a button inside floating navigation, use [`Button::in_pill`].
    pub fn pill(self) -> Self {
        self.corners(ROUND)
    }

    /// Flat actions and icon buttons use 12-point corners. Filled buttons
    /// use 10 points at small and medium sizes and 12 points at large sizes.
    /// Use this value for the focus ring so it follows explicit corners too.
    pub fn radius(&self) -> f32 {
        self.corners.unwrap_or(match self.role {
            ButtonRole::Flat => radius::HIGHLIGHT,
            _ => match self.size {
                ButtonSize::Large => radius::BUTTON,
                ButtonSize::Icon => radius::HIGHLIGHT,
                ButtonSize::Small | ButtonSize::Medium => radius::COMPACT,
            },
        })
    }

    /// Show the icon alone in a rounded square with a flat highlight.
    /// The label supplies the tooltip and accessible name. Set another role
    /// afterwards to change the fill, or use [`Button::floating`] for a
    /// standalone floating control.
    pub fn circular(mut self) -> Self {
        self.circular = true;
        self.role = ButtonRole::Flat;
        self
    }

    /// One of those in a [`crate::ButtonPill`]: round, flat until it's pressed or the pointer
    /// is over it, and springing then, as the tabs in a bar along the foot do.
    pub fn in_pill(mut self) -> Self {
        self = self.pill();
        self.role = ButtonRole::Flat;
        self.springs = true;
        self
    }

    /// A flat action on the mobile header. Only the highlight springs.
    /// Use the page palette for both standalone and grouped actions.
    pub fn mobile_header(mut self) -> Self {
        self.corners = None;
        self.role = ButtonRole::Flat;
        self.springs = true;
        self.floats = false;
        self.mobile_header = true;
        self
    }

    /// One floating over a phone's page by itself, a circle beside a [`crate::ButtonPill`]
    /// and as high. The whole of it lights and springs under a press, edge too:
    /// in a pill of its own it was a button inside a button. Build it in the page's style.
    pub fn floating(mut self) -> Self {
        self = self.in_pill();
        self.mobile_header = false;
        self.floats = true;
        self
    }

    /// The keys that do the same ("ctrl-f"), said after its words in its
    /// tooltip. Give it every icon-only button that has any.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// Other words for its tooltip ([`crate::feedback::Tooltip`]) than its
    /// label: a sidebar button named "Sidebar" says "Hide sidebar" while
    /// it's out. An icon-only button has a tooltip without this, its label;
    /// one whose label shows never has one.
    pub fn tooltip(mut self, tooltip: impl Into<crate::feedback::Tooltip>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// How far the work it stands for has got, `0.` to `1.`, or `None`
    /// while that isn't known: the fill grows under its label from its
    /// start, gliding to each new figure over [`crate::progress::GLIDE`]
    /// (or sweeps across, not known), as Cubby's game page shows a
    /// download on its Install. The label is the app's ("Downloading
    /// 42%"), and a press still does what [`Button::on_click`] says
    /// (opening Downloads).
    ///
    /// It doesn't spring on a press, so the fill and its progress stay
    /// together. Screen readers hear the button with how far it's got as
    /// its value, 0 to 100, or busy while that isn't known. With the
    /// desktop's animations off, it steps to each figure, and an unknown
    /// one's sliver stands still a third of the way in.
    pub fn progress(mut self, fraction: Option<f32>) -> Self {
        self.progress = Some(fraction.map(|fraction| fraction.clamp(0., 1.)));
        self
    }

    /// Its symbol and words in the muted colour: for one that only goes on to
    /// another page, as the arrow of a row does.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// A status dot in `colour` before its label
    /// ([`crate::feedback::status_dot`]): a status button's presence. The
    /// label must say the same in words; screen readers hear only it.
    pub fn indicator(mut self, colour: Hsla) -> Self {
        self.indicator = Some(colour);
        self
    }

    /// The colour the progress fill is drawn in, over the button's own
    /// fill: the accent at 55% on a neutral or flat button (Cubby's
    /// chosen look, option CS), a lighter veil on the accent, a deeper red
    /// on a destructive one.
    fn progress_colour(&self, style: &Style) -> Hsla {
        match self.role {
            ButtonRole::Primary => style.on_accent.opacity(0.25),
            ButtonRole::Destructive => style.destructive.opacity(0.35),
            ButtonRole::White => skaera::black().opacity(0.2),
            ButtonRole::Neutral | ButtonRole::Glass | ButtonRole::Flat => {
                style.accent.opacity(0.55)
            }
        }
    }

    /// What a click does, unless the button's [`Button::disabled`].
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Its fill at rest, under the pointer and pressed, and its text colour,
    /// in `style`.
    fn colours(&self, style: &Style) -> (Fill, Hsla) {
        // A progress fill doesn't shrink with a press, so neither does the
        // button's.
        // One with a shape at rest springs, at every size; a flat one, whose
        // shape only shows under the pointer, changes colour.
        let shaped = !matches!(self.role, ButtonRole::Flat | ButtonRole::Glass);
        let spring = (shaped || self.springs) && self.progress.is_none();
        let (rest, hover, pressed, ink) = match self.role {
            ButtonRole::Primary => (
                style.accent,
                style.accent_hover,
                style.accent_pressed(),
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
            ButtonRole::Glass => {
                let white = skaera::white();
                (white.opacity(0.), white.opacity(0.1), white.opacity(0.18), white)
            }
            ButtonRole::White => (
                skaera::white(),
                skaera::rgb(0xe8e8e8).into(),
                skaera::rgb(0xd4d4d4).into(),
                skaera::rgb(0x141414).into(),
            ),
            // High contrast keeps the solid red: nothing is translucent.
            ButtonRole::Destructive if style.high_contrast => (
                style.destructive,
                style.destructive_hover,
                style.destructive_hover,
                crate::style::ink_on(style.destructive),
            ),
            // Tinted red, its words in red in a dialog: it stands out without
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
                } else if self.floats {
                    style.menu_over_dialog
                } else {
                    style.hover.opacity(0.)
                };
                let hover = if lit { style.pressed } else { style.hover };
                // A chip or tab that isn't chosen reads quieter than the one
                // that is; an icon stays in the text colour.
                let ink = if lit || self.size != ButtonSize::Medium {
                    style.text
                } else {
                    style.muted
                };
                if self.floats && !style.high_contrast {
                    let base = style.menu_over_dialog;
                    let rest = if lit { base.blend(style.selected) } else { base };
                    (rest, base.blend(hover), base.blend(style.pressed), ink)
                } else {
                    (rest, hover, style.pressed, ink)
                }
            }
        };
        let fill = if self.disabled {
            Fill {
                rest,
                hover: rest,
                pressed: rest,
                radius: self.radius(),
                spring: false,
            }
        } else {
            Fill {
                rest,
                hover,
                pressed,
                radius: self.radius(),
                spring,
            }
        };
        (fill, if self.quiet { style.muted } else { ink })
    }

    // Layout supplies the hitbox and popover anchor. Paint the desktop
    // control inside it, including the rim and the press animation.
    fn painted_height(&self) -> Option<f32> {
        if self.role == ButtonRole::Glass || self.corners == Some(ROUND) && self.springs {
            return None;
        }
        (self.touch || self.mobile_header).then(|| self.size.metrics(false).0)
    }

    fn highlight_width(&self) -> Option<f32> {
        if self.size == ButtonSize::Icon || self.circular {
            self.painted_height()
        } else {
            None
        }
    }

    fn metrics(&self) -> (f32, f32) {
        if self.form_header {
            let visible = ButtonSize::Small.metrics(false).0;
            (if self.touch { 44. } else { visible }, crate::style::space::L)
        } else {
            let (height, padding) = self.size.metrics(self.touch);
            (
                height,
                if self.compact_label {
                    padding.min(crate::style::space::M)
                } else {
                    padding
                },
            )
        }
    }

    /// Bind the focus ring to the same identity and contour as the button.
    pub fn build_with_ring(self, style: &Style, ring: &crate::focus::Ring, cx: &App) -> Stateful<Div> {
        let id = ElementId::Name(self.id.clone());
        let radius = self.radius();
        ring.control(self.build(style), id, radius, cx)
    }

    /// The button drawn in `style`, as a `Stateful<Div>` to go on with.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let floating = self.floats.then(|| floating_palette(style));
        let style = floating.as_ref().unwrap_or(style);
        let (fill, ink) = self.colours(style);
        let (mut height, padding) = self.metrics();
        if self.mobile_header {
            // Keep the larger touch target even without a backing surface.
            height = (size::control_height(self.touch) + 2. * BUTTON_PILL_INSET).max(44.);
        } else if self.floats {
            // As high with words on it as with an icon alone, and as the pill beside it.
            height = ButtonSize::Icon.metrics(self.touch).0 + 2. * BUTTON_PILL_INSET;
        }
        let icon_only = self.size == ButtonSize::Icon || self.circular;
        let icon_size = if self.circular && self.size == ButtonSize::Large {
            18.
        } else {
            self.size.icon_size()
        };
        let across = self.highlight_width();
        let max_height = self.painted_height();
        let id = self.id.clone();
        let corners = self.radius();
        let mut button = div()
            .id(id.clone())
            .relative()
            .flex()
            .map(|button| match self.chevron {
                // What's chosen can be any words: they're cut short where there's no room.
                true => button.flex_initial().min_w_0(),
                false => button.flex_none(),
            })
            .items_center()
            .justify_center()
            .gap(px(8.))
            .h(px(height))
            .map(|button| match corners {
                ROUND => button.rounded_full(),
                corners => button.rounded(px(corners)),
            })
            .text_color(ink)
            .text_size(text::BODY.px())
            .font_weight(FontWeight::MEDIUM);
        button = if icon_only {
            button.w(px(height))
        } else {
            // A picture has as much room at its side as over it, or nearly.
            let before = self.picture.as_ref().map(|_| (height - PICTURE) / 2. + 2.);
            button.pl(px(before.unwrap_or(padding))).pr(px(padding))
        };
        let picture = self.picture.clone().map(|picture| {
            skaera::img(picture)
                .debug_selector(|| "button-picture".into())
                .relative()
                .flex_none()
                .size(px(PICTURE))
                .rounded(px(PICTURE_RADIUS))
                .object_fit(skaera::ObjectFit::Cover)
        });
        // A rim in high contrast: round every filled button (neutral,
        // accent or destructive, alike, so answers side by side match), and
        // round a flat one while chosen. Icon buttons have none. It's drawn
        // with the fill, so a press shrinks both together.
        if self.role == ButtonRole::Glass {
            // Solid in high contrast: nothing is translucent.
            let solid = style.high_contrast;
            let glass: Hsla = skaera::rgb(0x1c1c1e).into();
            button = button
                .when(!solid, |button| crate::style::frost(button, 1.))
                .bg(glass.opacity(if solid { 1. } else { 0.45 }));
        }
        let glass = (self.role == ButtonRole::Glass).then(|| skaera::white().opacity(0.14));
        let rim = style.rim.or(glass).and_then(|rim| match self.role {
            ButtonRole::Flat if self.floats => None,
            ButtonRole::Flat if !icon_only && self.lit() => Some(rim),
            ButtonRole::Flat => None,
            _ => Some(rim),
        });
        let rim = rim.or(self.floats.then_some(style.border)).or(self.outlined.then_some(style.rim.unwrap_or(style.edge)));
        if !self.spoken_for {
            // Its label is drawn as plain text, which screen readers don't
            // hear, so the button carries it.
            button = button
                .role(skaera::Role::Button)
                .when_some(self.label.clone(), |button, label| button.aria_label(label))
                .when(self.toggle, |button| {
                    button.aria_toggled(if self.chosen {
                        skaera::Toggled::True
                    } else {
                        skaera::Toggled::False
                    })
                })
                .when(self.busy, |button| button.aria_busy(true))
                .when_some(self.progress, |button, progress| match progress {
                    Some(fraction) => button
                        .aria_min_numeric_value(0.)
                        .aria_max_numeric_value(100.)
                        .aria_numeric_value((fraction * 100.).round() as f64),
                    None => button.aria_busy(true),
                })
                .when(self.disabled, |button| button.aria_disabled(true))
                .when(self.chevron, |button| {
                    button.aria_has_popup(skaera::HasPopup::Menu)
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
        let progress_colour = self.progress_colour(style);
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
        // The progress fill lies over the button's own, under its label,
        // clipped to the button's own corners.
        let progress = self.progress.map(|progress| {
            let colour = progress_colour;
            let fill_id = ElementId::Name(format!("{id}-progress").into());
            let inset = (height - max_height.unwrap_or(height)).max(0.) / 2.;
            div().absolute().inset_0().top(px(inset)).bottom(px(inset)).child(match progress {
                Some(fraction) => progress_fill(Some(fill_id), fraction, corners, colour),
                None => sweep_fill(fill_id, corners, colour),
            })
        });
        // The status dot goes before the icon and label; the label says it
        // in words.
        let dot = self.indicator.map(|colour| {
            crate::feedback::status_dot(SharedString::from(format!("{id}-indicator")), colour)
        });
        button = button
            .child(drawn_press_fill(
                id.to_string(),
                fill,
                Drawn {
                    rim,
                    give: self.floats.then(Give::default),
                    local_hover: self.within.is_some(),
                    within: self.within,
                    across,
                    max_height,
                    ..Drawn::default()
                },
            ))
            .children(progress)
            .children(dot)
            .children(picture)
            .children(leading)
            .when(!icon_only, |button| {
                button.children(
                    self.label
                        .clone()
                        .map(|label| div().relative().whitespace_nowrap().child(label))
                        .map(|label| match self.chevron {
                            true => label.min_w_0().truncate(),
                            false => label,
                        }),
                )
            })
            .when(self.chevron, |button| {
                button.child(icon("pan-down", 14.).flex_none().text_color(ink))
            });
        let button = match self.on_click {
            Some(handler) if !self.disabled => button.on_click(handler),
            _ => button,
        };
        // An icon alone says what it does, and its keys, in its tooltip. Words
        // that show are never said again.
        let tooltip = self
            .tooltip
            .or(self.label.map(crate::feedback::Tooltip::new))
            .filter(|_| icon_only)
            .map(|tooltip| tooltip.held(self.popup.is_some_and(|(_, open)| open)))
            .map(|tooltip| match self.shortcut {
                Some(keys) => tooltip.shortcut(keys),
                None => tooltip,
            });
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

/// A rim round a control in high contrast ([`Style::rim`]), as the neutral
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
    use skaera::{
        Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn a_white_button_is_the_same_in_either_style() {
        for light in [true, false] {
            let appearance = match light {
                true => skaera::WindowAppearance::Light,
                false => skaera::WindowAppearance::Dark,
            };
            let style = Style::new("Inter".into(), appearance, 0x3584e4);
            let (fill, ink) = Button::new("on-picture").white().colours(&style);
            assert_eq!(fill.rest, skaera::white());
            assert!(fill.pressed.l < fill.hover.l && fill.hover.l < fill.rest.l);
            assert!(ink.l < 0.1);
        }
    }

    #[test]
    fn a_glass_button_is_white_on_the_picture() {
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, 0x3584e4);
            let (fill, ink) = Button::new("on-picture").glass().colours(&style);
            assert_eq!(ink, skaera::white());
            assert!(fill.rest.a == 0. && fill.hover.a > 0. && fill.pressed.a > fill.hover.a);
            assert!(!fill.spring);
        }
    }

    #[test]
    fn icon_highlights_keep_touch_padding_clear() {
        for touch in [true, false] {
            let icon = || Button::new("menu").size(ButtonSize::Icon).touch(touch);
            let open = icon().mobile_header().popup(skaera::HasPopup::Menu, true);
            assert_eq!(open.highlight_width(), Some(size::control_height(false)));
            assert_eq!(icon().mobile_header().highlight_width(), open.highlight_width());
            assert_eq!(icon().floating().highlight_width(), None);
            assert_eq!(icon().flat().highlight_width(), touch.then_some(36.));
            assert_eq!(Button::new("label").mobile_header().highlight_width(), None);
        }
    }

    #[test]
    fn form_actions_share_their_shape_and_only_the_target_grows() {
        let style = Style::for_scheme("Inter".into(), false, 0x3584e4);
        for touch in [false, true] {
            let cancel = Button::new("cancel").form_cancel().touch(touch);
            let save = Button::new("save").form_action().touch(touch);
            assert_eq!(cancel.colours(&style).0.rest.a, 0.);
            assert_eq!(save.colours(&style).0.rest, style.accent);
            for button in [cancel, save] {
                assert_eq!(button.metrics(), (if touch { 44. } else { 34. }, 16.));
                assert_eq!(button.painted_height().unwrap_or(button.metrics().0), 34.);
                assert_eq!(button.colours(&style).0.radius, 12.);
                assert_eq!(button.radius(), button.colours(&style).0.radius);
            }
        }
    }

    #[test]
    fn larger_touch_targets_preserve_the_desktop_highlight() {
        let style = Style::for_scheme("Inter".into(), true, 0x3584e4);
        for (touch, width) in [(false, 36.), (true, 48.)] {
            for open in [false, true] {
                let action = Button::new("sort")
                    .size(ButtonSize::Icon)
                    .mobile_header()
                    .touch(touch)
                    .popup(skaera::HasPopup::Menu, open);
                assert_eq!(action.size.metrics(touch).0, width);
                assert_eq!(action.highlight_width(), Some(36.));
                assert_eq!(action.colours(&style).0.radius, 12.);
                assert_eq!(action.radius(), radius::TAB);
            }
        }
    }

    #[test]
    fn filled_actions_keep_straight_edges_and_launch_is_explicit() {
        for touch in [false, true] {
            for (size, corners) in [
                (ButtonSize::Small, 10.), (ButtonSize::Medium, 10.),
                (ButtonSize::Large, 12.), (ButtonSize::Icon, 12.),
            ] {
                let button = Button::new("save").primary().size(size).touch(touch);
                assert_eq!(button.radius(), corners);
                let height = button.painted_height().unwrap_or(size.metrics(touch).0);
                assert_eq!(height, size.metrics(false).0);
                assert!(height - 2. * corners >= 8.);
            }
            assert_eq!(Button::new("launch").primary().pill().radius(), ROUND);
            assert_eq!(Button::new("floating").floating().painted_height(), None);
        }
    }

    #[test]
    fn mobile_actions_share_the_page_highlights() {
        for light in [false, true] {
            for contrast in [false, true] {
                let style = Style::for_scheme("Inter".into(), light, 0x3584e4)
                    .with_high_contrast(contrast);
                let action = || Button::new("add").size(ButtonSize::Icon).mobile_header();
                let (fill, ink) = action().colours(&style);
                assert_eq!(ink, style.text);
                let desktop = Button::new("add").flat().size(ButtonSize::Icon).colours(&style).0;
                assert_eq!(desktop.radius, radius::TAB);
                assert_eq!(fill.radius, desktop.radius);
                assert_eq!(action().touch(true).radius(), radius::TAB);
                assert_eq!(action().popup(skaera::HasPopup::Menu, true).radius(), radius::TAB);
                assert_eq!(Button::new("save").primary().radius(), radius::BUTTON);
                assert_eq!(action().in_pill().radius(), ROUND);
                assert_eq!(action().corners(7.).radius(), 7.);
                assert!(fill.spring && fill.rest.a == 0.);
                assert_eq!((fill.hover, fill.pressed), (style.hover, style.pressed));
                let open = action().popup(skaera::HasPopup::Menu, true).colours(&style).0;
                assert_eq!(open.rest, style.selected);
                assert_eq!(open.pressed, fill.pressed);
                let disabled = action().disabled(true).colours(&style).0;
                assert!(!disabled.spring && disabled.pressed.a == 0.);
            }
        }
    }

    /// Flat, but springing: the pill round it is its shape at rest.
    #[test]
    fn one_in_a_pill_springs() {
        let style = Style::for_scheme("Inter".into(), true, 0x3584e4);
        let (fill, _) = Button::new("x").in_pill().size(ButtonSize::Icon).colours(&style);
        assert!(fill.spring && fill.rest.a == 0. && fill.radius == ROUND);
    }

    /// By itself it is the pill: filled at rest, for a press to darken and shrink all of it.
    #[test]
    fn a_floating_one_is_the_pill() {
        for light in [true, false] {
            let style = floating_palette(&Style::for_scheme("Inter".into(), light, 0x3584e4));
            let (fill, _) = Button::new("x").floating().size(ButtonSize::Icon).colours(&style);
            assert!(fill.spring && fill.radius == ROUND);
            assert_eq!(fill.rest, style.menu_over_dialog);
            assert!(fill.rest.a == 1. && fill.pressed != fill.rest);
            assert_eq!(fill.hover.a, fill.rest.a);
            assert_eq!(fill.pressed.a, fill.rest.a);
        }
    }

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

    fn click(window: &mut skaera::VisualTestContext, selector: &'static str) {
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

    #[skaera::test]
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
    fn compact_labels_preserve_height_and_corners() {
        for touch in [false, true] {
            let button = || Button::new("choice").size(ButtonSize::Small).touch(touch);
            let dense = button().compact_label();
            assert_eq!(
                dense.metrics(),
                (button().metrics().0, crate::style::space::M)
            );
            assert_eq!(dense.radius(), button().radius());
        }
    }
    #[test]
    fn sizes_are_cubbys_pills() {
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
        let (fill, ink) = Button::new("x")
            .flat()
            .size(ButtonSize::Medium)
            .colours(&style);
        assert_eq!(fill.rest, style.hover.opacity(0.));
        assert_eq!(ink, style.muted);
        // One in a row is as bright as its words, unless it's a quiet one.
        let arrow = || Button::new("x").flat().size(ButtonSize::Icon);
        assert_eq!(arrow().colours(&style).1, style.text);
        assert_eq!(arrow().quiet().colours(&style).1, style.muted);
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

    #[skaera::test]
    fn screen_readers_hear_each_kind_of_button(cx: &mut TestAppContext) {
        use crate::a11y_tests::{all, find};
        use skaera::{HasPopup, Role, Toggled};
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

    #[skaera::test]
    fn the_keyboard_presses_a_button_and_passes_a_disabled_one(cx: &mut TestAppContext) {
        use crate::a11y_tests::focused;
        use skaera::Role;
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
        window.simulate_keystrokes("enter");
        window.simulate_keystrokes("space");
        assert_eq!(clicks.get(), 2);
        // Tab goes past the disabled button to the next.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Button, "Search".into())));
    }

    struct Downloads {
        progress: Option<f32>,
    }

    impl Render for Downloads {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let words = match self.progress {
                Some(fraction) => format!("Downloading {}%", (fraction * 100.).round()),
                None => "Preparing".into(),
            };
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(
                    Button::new("plain")
                        .label("Install")
                        .build(&style)
                        .w(px(200.))
                        .debug_selector(|| "plain".into()),
                )
                .child(
                    Button::new("job")
                        .label(words)
                        .progress(self.progress)
                        .build(&style)
                        .w(px(200.))
                        .debug_selector(|| "job".into()),
                )
                .child(
                    Button::new("status")
                        .size(ButtonSize::Small)
                        .label("Online")
                        .indicator(style.success)
                        .chevron(true)
                        .build(&style)
                        .debug_selector(|| "status".into()),
                )
        }
    }

    fn style_with(cx: &mut TestAppContext, animate: bool) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
            cx.set_animations_enabled(animate);
        });
    }

    #[skaera::test]
    fn a_progress_button_keeps_its_size_and_a_dot_leads_its_label(cx: &mut TestAppContext) {
        style_with(cx, false);
        let (_, window) = cx.add_window_view(|_, _| Downloads {
            progress: Some(0.42),
        });
        window.run_until_parked();
        let plain = window.debug_bounds("plain").unwrap();
        let job = window.debug_bounds("job").unwrap();
        assert_eq!(plain.size, job.size, "the progress fill changes no size");
        let status = window.debug_bounds("status").unwrap();
        let dot = window.debug_bounds("status-indicator").unwrap();
        assert_eq!(dot.size.width, px(crate::feedback::status_indicator::DOT));
        assert_eq!(dot.origin.x, status.origin.x + px(20.), "after the padding");
        let centre = |b: skaera::Bounds<skaera::Pixels>| b.origin.y + b.size.height / 2.;
        assert!((centre(status) - centre(dot)).abs() < px(0.5));
        // It doesn't spring, so its fill and progress stay together.
        let style = cx.update(|cx| cx.global::<Style>().clone());
        let (fill, _) = Button::new("x").progress(Some(0.5)).colours(&style);
        assert!(!fill.spring);
    }

    #[skaera::test]
    fn screen_readers_hear_a_progress_buttons_value(cx: &mut TestAppContext) {
        use crate::a11y_tests::{all, find};
        use skaera::Role;
        style_with(cx, false);
        let (view, window) = cx.add_window_view(|_, _| Downloads {
            progress: Some(0.426),
        });
        let nodes = window.a11y_tree();
        let job = find(&nodes, Role::Button, "Downloading 43%");
        assert_eq!(job.numeric_value(), Some(43.));
        assert_eq!(job.min_numeric_value(), Some(0.));
        assert_eq!(job.max_numeric_value(), Some(100.));
        assert!(!job.is_busy());
        // The dot isn't heard: the status button is its words.
        find(&nodes, Role::Button, "Online");
        assert!(all(&nodes, Role::Label).is_empty());
        // Not known, it's busy, with no value.
        view.update(window, |downloads, cx| {
            downloads.progress = None;
            cx.notify();
        });
        window.run_until_parked();
        let nodes = window.a11y_tree();
        let job = find(&nodes, Role::Button, "Preparing");
        assert!(job.is_busy());
        assert_eq!(job.numeric_value(), None);
    }

    #[skaera::test]
    fn a_progress_fill_moves_only_with_animations_on(cx: &mut TestAppContext) {
        for animate in [false, true] {
            style_with(cx, animate);
            let (view, window) = cx.add_window_view(|_, _| Downloads {
                progress: Some(0.2),
            });
            window.run_until_parked();
            // A new figure: it glides there, or steps.
            let before = crate::motion::frames_requested();
            view.update(window, |downloads, cx| {
                downloads.progress = Some(0.6);
                cx.notify();
            });
            window.run_until_parked();
            let asked = crate::motion::frames_requested() - before;
            assert_eq!(asked > 0, animate, "gliding, animate {animate}");
            // Not known: it sweeps, or stands still.
            let before = crate::motion::frames_requested();
            view.update(window, |downloads, cx| {
                downloads.progress = None;
                cx.notify();
            });
            window.run_until_parked();
            let asked = crate::motion::frames_requested() - before;
            assert_eq!(asked > 0, animate, "sweeping, animate {animate}");
        }
    }
}
