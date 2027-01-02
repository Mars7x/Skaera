//! The design tokens: colours, type, shapes, spacing and sizes, the same in
//! every app built on these widgets.
//!
//! [`Style`] is a Skaera global holding the palette for the desktop's colour
//! scheme and accent (`cx.global::<Style>()`), kept current by
//! [`crate::init`]. Code drawing without a `cx` to hand reads the same
//! palette through [`Style::current`] (or [`Style::with_current`]), which
//! follows the global once it's set with [`Style::install`]. The palette's
//! values are in [`Colours`], one table for the dark scheme and one for the
//! light. The scales that don't change with the
//! scheme (type, radii, spacing, control sizes) are constants in the
//! [`text`], [`radius`], [`space`] and [`size`] modules.
//!
//! Anything drawn from values that aren't on these scales is a bug, not a
//! variant.

use skaera::{App, Global, Hsla, Rgba, SharedString, WindowAppearance, rgb};
use std::cell::RefCell;

/// Shared by moving and stationary glass, in points.
pub const FROST_BLUR: f32 = 16.;
pub(crate) const FROST_SATURATION: f32 = 0.7;

/// Frost behind a tinted surface. As the tint fades, ease the blur and
/// colour away too. Without backdrop support the tint alone is solid.
pub fn frost<E: skaera::Styled>(element: E, shown: f32) -> E {
    let shown = shown.clamp(0., 1.);
    let mut element = element.backdrop_blur(skaera::px(FROST_BLUR * shown));
    element.style().backdrop_filter = Some((1. - (1. - FROST_SATURATION) * shown, shown));
    element
}

/// The default blue, used until (or unless) the desktop gives an accent.
pub const DEFAULT_ACCENT: u32 = 0x3584e4;

/// The palette's colours for one colour scheme, as 0xRRGGBB. [`Style`] holds
/// them as [`Hsla`]; these are for code that draws without a `cx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colours {
    /// The window's page.
    pub main: u32,
    /// The sidebar.
    pub sidebar: u32,
    /// A pane between the sidebar and the page, a shade between theirs.
    pub pane: u32,
    /// Floating surfaces: menus and dialogs.
    pub surface: u32,
    /// Inset cards and groups.
    pub inset: u32,
    /// Filled boxes: badges, buttons at rest, placeholders.
    pub fill: u32,
    /// Hover and press fills over [`Colours::main`].
    pub hover: u32,
    pub pressed: u32,
    /// A chosen control: the sidebar's place, a filter pill.
    pub selected: u32,
    /// Text.
    pub text: u32,
    /// Secondary text, and icons at rest.
    pub muted: u32,
    /// Errors.
    pub error: u32,
    /// Lines between rows in a card, on a page of cards.
    pub rule: u32,
    /// Window control fills for hover and press, relative to [`Colours::fill`].
    pub window_button_hover: u32,
    pub window_button_pressed: u32,
    /// A switch's track when off.
    pub switch_off: u32,
    /// A switch's knob when off.
    pub knob_off: u32,
    /// The edge around floating controls.
    pub border: u32,
    /// The hairline between rows of a group.
    pub divider: u32,
    /// The hairlines between rows on a settings page's own background.
    pub settings_divider: u32,
    /// The edge round a control on a settings page: with its own fill, it
    /// stands off the page at rest and when highlighted.
    pub control_edge: u32,
    /// A settings group's heading, and a row's description.
    pub settings_heading: u32,
    pub settings_description: u32,
    /// A small button on a settings row, such as a menu or Reset, at rest
    /// and under the pointer.
    pub row_button: u32,
    pub row_button_hover: u32,
    /// A dialog's Cancel and other secondary buttons, at rest and under the
    /// pointer.
    pub button_neutral: u32,
    pub button_neutral_hover: u32,
    /// Irreversible actions, at rest and under the pointer.
    pub destructive: u32,
    pub destructive_hover: u32,
    /// Something done: green.
    pub success: u32,
    /// A menu over a dialog: a step above the dialog, so it floats.
    pub menu_over_dialog: u32,
}

impl Colours {
    /// The dark scheme's colours: OLED black, a true-black page and header
    /// with charcoal sidebars. What floats over it (menus, popovers,
    /// dialogs) is a dark grey, never black ([`Style::raised`]).
    pub const DARK: Colours = Colours {
        main: 0x000000,
        sidebar: 0x0c0c0c,
        pane: 0x070707,
        surface: 0x131313,
        inset: 0x0f0f0f,
        fill: 0x1a1a1a,
        hover: 0x181818,
        pressed: 0x282828,
        selected: 0x1f1f1f,
        text: 0xf0f0f0,
        muted: 0x9a9a9a,
        error: 0xf28b82,
        rule: 0x141414,
        window_button_hover: 0x2a2a2a,
        window_button_pressed: 0x3c3c3c,
        switch_off: 0x3b3b3b,
        knob_off: 0xbdbdbd,
        border: 0x262626,
        divider: 0x1a1a1a,
        settings_divider: 0x1a1a1a,
        control_edge: 0x474747,
        settings_heading: 0xbdbdbd,
        settings_description: 0xa3a3a3,
        row_button: 0x2c2c2c,
        row_button_hover: 0x3e3e3e,
        button_neutral: 0x1c1c1c,
        button_neutral_hover: 0x2d2d2d,
        destructive: 0xb3261e,
        destructive_hover: 0xc03228,
        success: 0x26a269,
        menu_over_dialog: 0x1c1c1c,
    };

    /// The light scheme's colours.
    pub const LIGHT: Colours = Colours {
        main: 0xfafafa,
        sidebar: 0xefefef,
        pane: 0xf5f5f5,
        surface: 0xf6f6f6,
        inset: 0xf0f0f0,
        fill: 0xe6e6e6,
        hover: 0xe3e3e3,
        pressed: 0xcdcdcd,
        selected: 0xd8d8d8,
        text: 0x1f1f1f,
        muted: 0x6b6b6b,
        error: 0xc62828,
        rule: 0xe4e4e4,
        window_button_hover: 0xcfcfcf,
        window_button_pressed: 0xb9b9b9,
        switch_off: 0xd0d0d0,
        knob_off: 0xffffff,
        border: 0xdcdcdc,
        divider: 0xe2e2e2,
        settings_divider: 0xe6e6e6,
        control_edge: 0xcdcdcd,
        settings_heading: 0x4a4a4a,
        settings_description: 0x6b6b6b,
        row_button: 0xd5d5d5,
        row_button_hover: 0xbfbfbf,
        button_neutral: 0xe4e4e4,
        button_neutral_hover: 0xcecece,
        destructive: 0xc0392b,
        destructive_hover: 0xa93226,
        success: 0x26a269,
        menu_over_dialog: 0xffffff,
    };

    /// The colours for the light scheme, or the dark.
    pub const fn of(light: bool) -> &'static Colours {
        if light {
            &Colours::LIGHT
        } else {
            &Colours::DARK
        }
    }

    /// How dark the dim behind a dialog is, over the window.
    pub const fn scrim_opacity(light: bool) -> f32 {
        if light { 0.25 } else { 0.44 }
    }

    /// The window's one-pixel outline when floating, and the edge every
    /// floating surface shares with it: 7% white, or 12% black in the light
    /// scheme, as (colour, opacity).
    pub const fn edge(light: bool) -> (u32, f32) {
        if light {
            (0x000000, 0.12)
        } else {
            (0xffffff, 0.07)
        }
    }

    /// How dark a floating surface's shadow is.
    pub const fn shadow_opacity(light: bool) -> f32 {
        if light { 0.12 } else { 0.18 }
    }
}

/// The palette, as a Skaera global (`cx.global::<Style>()`): every colour a
/// widget draws in, for the desktop's colour scheme and accent.
///
/// Variants for part of a window ([`Style::raised`], [`Style::over_art`],
/// [`Style::shop`]) and between two palettes ([`Style::mix`]) are made from
/// one, for an app to draw a subtree in.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// The typeface.
    pub font: SharedString,
    /// The page.
    pub main: Hsla,
    /// The sidebar.
    pub sidebar: Hsla,
    /// The surface behind grouped settings rows, including file chooser groups.
    pub card: Hsla,
    /// A pane between the sidebar and the page, a shade between theirs.
    pub pane: Hsla,
    /// Behind a dialog, over the window.
    pub scrim: Hsla,
    /// Floating surfaces: menus and dialogs.
    pub surface: Hsla,
    /// Inset cards.
    pub inset: Hsla,
    /// Filled boxes: badges, buttons at rest, placeholders, a switch that's off.
    pub fill: Hsla,
    /// What lights under the pointer on the page ([`Style::on`] another
    /// surface, on that), and while it's pressed.
    pub hover: Hsla,
    pub pressed: Hsla,
    /// A chosen control: the sidebar's place, a filter pill.
    pub selected: Hsla,
    /// Text.
    pub text: Hsla,
    /// Secondary text, and icons at rest.
    pub muted: Hsla,
    /// Errors.
    pub error: Hsla,
    /// Lines between rows in a card.
    pub rule: Hsla,
    /// The window's one-pixel outline when floating ([`Colours::edge`]).
    /// Translucent, so over art it's a shade of the art, not a grey line.
    pub edge: Hsla,
    /// A floating surface's shadow colour.
    pub shadow: Hsla,
    /// The accent: a primary button, progress, a switch that's on. The
    /// desktop's hue, softened, in a shade that shows on this palette
    /// ([`muted_accent`]).
    pub accent: Hsla,
    /// The desktop's accent as it gave it, 0xRRGGBB, kept to choose the
    /// accent again when the palette changes.
    desktop_accent: u32,
    /// Whether this is the light palette.
    pub light: bool,
    /// Window control fills for hover and press.
    pub window_button_hover: Hsla,
    pub window_button_pressed: Hsla,
    /// The accent under the pointer: 12% toward white.
    pub accent_hover: Hsla,
    /// Text on the accent.
    pub on_accent: Hsla,
    /// Behind a badge or button laid over art. Dark in both palettes, since
    /// art can be any colour.
    pub badge: Hsla,
    /// Text and icons on [`Style::badge`].
    pub on_badge: Hsla,
    /// A switch's knob when on: white with a little of the accent.
    pub knob_on: Hsla,
    /// A switch's track when off.
    pub switch_off: Hsla,
    /// A switch's knob when off.
    pub knob_off: Hsla,
    /// A thin edge round controls in high contrast; none elsewhere.
    pub rim: Option<Hsla>,
    /// The edge around floating controls.
    pub border: Hsla,
    /// The hairline between rows of a group.
    pub divider: Hsla,
    /// The hairlines between rows on a settings page's own background.
    pub settings_divider: Hsla,
    /// The edge round a control on a settings page.
    pub control_edge: Hsla,
    /// A settings group's heading, and a row's description.
    pub settings_heading: Hsla,
    pub settings_description: Hsla,
    /// A small button on a settings row, at rest and under the pointer.
    pub row_button: Hsla,
    pub row_button_hover: Hsla,
    /// A dialog's secondary buttons, at rest and under the pointer.
    pub button_neutral: Hsla,
    pub button_neutral_hover: Hsla,
    /// Irreversible actions, at rest and under the pointer.
    pub destructive: Hsla,
    pub destructive_hover: Hsla,
    /// Something done.
    pub success: Hsla,
    /// A menu over a dialog.
    pub menu_over_dialog: Hsla,
    /// Selected text in fields.
    pub text_selection: Hsla,
    /// The selected text itself: a tone of the accent that reads on the wash.
    pub selected_text: Hsla,
    /// Whether this is the high-contrast palette ([`Style::with_high_contrast`]),
    /// for the desktop's High Contrast setting.
    pub high_contrast: bool,
}

impl Global for Style {}

thread_local! {
    /// The [`Style`] global as last set, for [`Style::current`]: kept for
    /// the thread the app's windows draw on (so each test thread has its
    /// own), and `None` until [`Style::install`] first runs there.
    static CURRENT: RefCell<Option<Style>> = const { RefCell::new(None) };
}

/// Marks an app whose [`Style`] global [`Style::current`] follows.
struct Followed;

impl Global for Followed {}

/// `colour` (`0xRRGGBB`) lighter by about `lift` levels a channel, its
/// tint kept: a channel above the darkest rises a little more, as the
/// darkest's share of the colour shrinks.
fn lifted(colour: u32, lift: u32) -> u32 {
    let channels = [(colour >> 16) & 0xff, (colour >> 8) & 0xff, colour & 0xff];
    let darkest = channels.into_iter().min().unwrap_or(0);
    let [r, g, b] = channels.map(|channel| {
        let extra = lift * (channel - darkest) / 32;
        (channel + lift + extra).min(0xff)
    });
    (r << 16) | (g << 8) | b
}

/// Whether Skaera's `appearance` is a light one. "No preference" counts as
/// light.
pub fn is_light(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Light | WindowAppearance::VibrantLight
    )
}

/// How much lighter what the pointer is on is than what's behind it (darker
/// in the light scheme), in CIE L*, by which equal steps look equal.
pub const HOVER_STEP: f32 = 8.;
/// And what's chosen.
pub const CHOSEN_STEP: f32 = 12.;
/// And what's pressed, or chosen with the pointer on it.
pub const PRESSED_STEP: f32 = 16.;

impl Style {
    /// The accent while it's pressed: a step darker than at rest, where
    /// [`Style::accent_hover`] is a step lighter.
    pub fn accent_pressed(&self) -> Hsla {
        crate::motion::mix(self.accent, skaera::black(), 0.16)
    }

    /// The palette on `surface` rather than the page: what lights there,
    /// what's chosen and what's pressed are each as clear a step from it as
    /// they are from the page ([`HOVER_STEP`], [`CHOSEN_STEP`],
    /// [`PRESSED_STEP`]) on neutral fills. Tinted or translucent surfaces
    /// use [`Self::translucent_highlights`] to preserve the backdrop.
    pub fn on(&self, surface: Hsla) -> Style {
        if self.hover.a < 1. {
            return self.clone();
        }
        if surface.a < 1. {
            return self.translucent_highlights();
        }
        if surface.s > 0. && !self.high_contrast {
            return Style { main: surface, ..self.translucent_highlights() };
        }
        Style {
            main: surface,
            hover: self.step(surface, HOVER_STEP),
            pressed: self.step(surface, PRESSED_STEP),
            // High contrast's is stronger than any step.
            selected: match self.high_contrast {
                true => self.selected,
                false => self.step(surface, CHOSEN_STEP),
            },
            ..self.clone()
        }
    }

    /// `from` made `by` lighter to the eye, or darker in the light scheme,
    /// in CIE L* (0 black to 100 white): so a step looks the same on every
    /// surface, where the same shade over each would not.
    fn step(&self, from: Hsla, by: f32) -> Hsla {
        let from = Rgba::from(from);
        let linear = [from.r, from.g, from.b].map(|c| {
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        let light = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
        let seen = if light > 0.008856 { 116. * light.cbrt() - 16. } else { 903.3 * light };
        let seen = (if self.light { seen - by } else { seen + by }).clamp(0., 100.);
        let wanted = if seen > 8. { ((seen + 16.) / 116.).powi(3) } else { seen / 903.3 };
        // Toward white, or black, keeping its tint.
        let [r, g, b] = linear.map(|c| {
            let c = if wanted >= light {
                c + (1. - c) * (wanted - light) / (1. - light).max(f32::EPSILON)
            } else {
                c * wanted / light.max(f32::EPSILON)
            };
            if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1. / 2.4) - 0.055 }
        });
        Rgba { r, g, b, a: from.a }.into()
    }

    /// Makes this the app's palette: sets the [`Style`] global, and from
    /// then on keeps [`Style::current`] in step with it, however the global
    /// is set or changed later (`cx.set_global`, [`Style::follow_window`],
    /// the desktop's accent and contrast), and draws every window again as it
    /// changes. [`crate::init`] calls it; an app
    /// that sets up its palette itself calls it instead of `set_global`.
    pub fn install(self, cx: &mut App) {
        if !cx.has_global::<Followed>() {
            cx.set_global(Followed);
            cx.observe_global::<Style>(|cx| {
                let style = cx.global::<Style>().clone();
                style.make_current(cx);
            })
            .detach();
        }
        self.clone().make_current(cx);
        cx.set_global(self);
    }

    /// Makes this [`Style::current`]. Pages that keep still would go on
    /// showing the one before, so if it's another, they're drawn again.
    fn make_current(self, cx: &mut App) {
        let changed = CURRENT.with(|current| {
            let mut current = current.borrow_mut();
            let changed = current.as_ref() != Some(&self);
            *current = Some(self);
            changed
        });
        if changed {
            cx.refresh_windows();
        }
    }

    /// The app's palette, the [`Style`] global, for code with no `cx` to
    /// read it from: a view's helpers that only draw. Read on the thread
    /// the app's windows draw on; before [`Style::install`] has run there,
    /// it's the dark palette with the default accent.
    /// [`Style::with_current`] reads it without a copy.
    pub fn current() -> Style {
        Style::with_current(Style::clone)
    }

    /// `read` given the app's palette, as [`Style::current`] has it.
    pub fn with_current<R>(read: impl FnOnce(&Style) -> R) -> R {
        CURRENT.with(|current| {
            if current.borrow().is_none() {
                let usual = Style::for_scheme("Inter".into(), false, DEFAULT_ACCENT);
                *current.borrow_mut() = Some(usual);
            }
            // Borrowed only to read, so `read` may read it again itself.
            read(current.borrow().as_ref().expect("set above"))
        })
    }

    /// The palette for the window's `appearance`, with the desktop's
    /// `accent` as 0xRRGGBB.
    pub fn new(font: SharedString, appearance: WindowAppearance, accent: u32) -> Style {
        Style::for_scheme(font, is_light(appearance), accent)
    }

    /// The palette for the light scheme or the dark, with the desktop's
    /// `accent` as 0xRRGGBB.
    pub fn for_scheme(font: SharedString, light: bool, accent: u32) -> Style {
        let c = Colours::of(light);
        let hsla = |colour: u32| -> Hsla { rgb(colour).into() };
        let chosen = muted_accent(accent, light);
        // Skaera's own black and white, as `Colours::edge` names them.
        let edge = if light {
            skaera::black()
        } else {
            skaera::white()
        };
        Style {
            font,
            main: hsla(c.main),
            sidebar: hsla(c.sidebar),
            card: hsla(if light { 0xededed } else { 0x151515 }),
            pane: hsla(c.pane),
            scrim: skaera::black().opacity(Colours::scrim_opacity(light)),
            surface: hsla(c.surface),
            inset: hsla(c.inset),
            fill: hsla(c.fill),
            hover: hsla(c.hover),
            pressed: hsla(c.pressed),
            selected: hsla(c.selected),
            text: hsla(c.text),
            muted: hsla(c.muted),
            error: hsla(c.error),
            rule: hsla(c.rule),
            edge: edge.opacity(Colours::edge(light).1),
            shadow: skaera::black().opacity(Colours::shadow_opacity(light)),
            accent: hsla(chosen),
            accent_hover: hsla(blend(chosen, 0xffffff, 0.12)),
            desktop_accent: accent,
            light,
            window_button_hover: hsla(c.window_button_hover),
            window_button_pressed: hsla(c.window_button_pressed),
            on_accent: on_accent(chosen),
            badge: hsla(Colours::DARK.main).opacity(0.72),
            on_badge: hsla(Colours::DARK.text),
            knob_on: hsla(blend(0xffffff, chosen, 0.14)),
            switch_off: hsla(c.switch_off),
            knob_off: hsla(c.knob_off),
            rim: None,
            border: hsla(c.border),
            divider: hsla(c.divider),
            settings_divider: hsla(c.settings_divider),
            control_edge: hsla(c.control_edge),
            settings_heading: hsla(c.settings_heading),
            settings_description: hsla(c.settings_description),
            row_button: hsla(c.row_button),
            row_button_hover: hsla(c.row_button_hover),
            button_neutral: hsla(c.button_neutral),
            button_neutral_hover: hsla(c.button_neutral_hover),
            destructive: hsla(c.destructive),
            destructive_hover: hsla(c.destructive_hover),
            success: hsla(c.success),
            menu_over_dialog: hsla(c.menu_over_dialog),
            text_selection: selection(chosen, light),
            selected_text: selected_text(rgb(chosen).into(), light),
            high_contrast: false,
        }
    }

    /// This palette for the desktop's High Contrast setting (`on`), or the
    /// usual one: secondary text reads nearly as strong as text, lines and
    /// edges are drawn at half the text colour, chosen fills are stronger, and
    /// controls on a fill get an outline ([`Style::rim`]) so their shape shows
    /// without relying on shade alone. Nothing is translucent:
    /// [`Style::over_art`] keeps it as it is.
    pub fn with_high_contrast(&self, on: bool) -> Style {
        if on == self.high_contrast {
            return self.clone();
        }
        if !on {
            return Style::for_scheme(self.font.clone(), self.light, self.desktop_accent);
        }
        let c = Colours::of(self.light);
        let hsla = |colour: u32| -> Hsla { rgb(colour).into() };
        // Toward the text from the page: a tenth for secondary text (its
        // contrast stays near the text's), half for lines (3:1 or more
        // against the page, as WCAG asks of a control's edge).
        let toward_text = |t: f32| hsla(blend(c.main, c.text, t));
        let line = toward_text(0.5);
        Style {
            muted: toward_text(0.85),
            settings_heading: toward_text(0.9),
            settings_description: toward_text(0.85),
            rule: line,
            border: line,
            divider: line,
            settings_divider: line,
            control_edge: line,
            edge: line,
            rim: Some(line),
            selected: toward_text(0.25),
            switch_off: toward_text(0.45),
            knob_off: hsla(c.text),
            selected_text: hsla(c.text),
            high_contrast: true,
            ..self.clone()
        }
    }

    /// The same palette for `window`'s colour scheme now: what to set the
    /// global to when Skaera says the scheme changed
    /// (`cx.observe_window_appearance`).
    pub fn follow_window(window: &skaera::Window, cx: &mut skaera::App) {
        let style = cx.global::<Style>();
        let contrast = style.high_contrast;
        let style = Style::new(style.font.clone(), window.appearance(), style.accent_rgb())
            .with_high_contrast(contrast);
        cx.set_global(style);
    }

    /// The palette of a menu, which opens over dialogs as often as pages: in the dark scheme
    /// a step above a dialog's own ([`Style::raised`]), so it's seen to float with no shadow.
    pub fn menu(&self) -> Style {
        let raised = self.raised();
        let own = self.menu_over_dialog == rgb(Colours::DARK.menu_over_dialog).into();
        if !own || self.light || self.high_contrast {
            return raised;
        }
        Style {
            surface: self.menu_over_dialog,
            ..raised.on(self.menu_over_dialog)
        }
    }

    /// The palette on a solid floating surface (a popover or dialog):
    /// its page is [`Style::surface`], and in the dark scheme its cards,
    /// fills and lines go up with it, each as clear a step as on the black
    /// page. A palette coloured by an app, and high contrast's, keep theirs.
    pub fn raised(&self) -> Style {
        let raised = self.on(self.surface);
        let hsla = |colour: u32| -> Hsla { rgb(colour).into() };
        let own = self.main == hsla(Colours::DARK.main) && !self.light;
        if !own || self.high_contrast {
            return raised;
        }
        Style {
            sidebar: hsla(0x1b1b1b),
            card: hsla(0x1f1f1f),
            pane: hsla(0x171717),
            inset: hsla(0x1b1b1b),
            fill: hsla(0x232323),
            rule: hsla(0x222222),
            border: hsla(0x2b2b2b),
            divider: hsla(0x242424),
            settings_divider: hsla(0x242424),
            control_edge: hsla(0x4c4c4c),
            window_button_hover: hsla(0x343434),
            window_button_pressed: hsla(0x464646),
            switch_off: hsla(0x424242),
            row_button: hsla(0x363636),
            row_button_hover: hsla(0x484848),
            button_neutral: hsla(0x232323),
            button_neutral_hover: hsla(0x343434),
            ..raised
        }
    }

    /// Neutral buttons in a group sit one step above the card. Preserve the
    /// surface-specific colours of tinted or translucent palettes.
    pub fn on_card_button(&self) -> Style {
        if self.card.a < 1. || self.card.s > 0. {
            return self.clone();
        }
        Style {
            fill: self.row_button,
            window_button_hover: self.row_button_hover,
            window_button_pressed: self.step(self.row_button, PRESSED_STEP),
            ..self.clone()
        }
    }

    /// A quiet line between rows, composited over the card itself.
    pub fn card_rule(&self) -> Hsla {
        if self.high_contrast || self.rule.a < 1. {
            self.rule
        } else {
            self.text.opacity(0.06)
        }
    }

    /// A section divider that lets the surface beneath show through,
    /// including where a menu spans different colours of a picture.
    pub fn separator(&self) -> Hsla {
        if self.high_contrast {
            self.divider
        } else {
            self.text.opacity(0.12)
        }
    }

    /// Keep the surface and text palette intact. Use neutral overlays for
    /// flat controls and hairlines over imagery, glass or a tinted background.
    pub fn translucent_highlights(&self) -> Style {
        if self.high_contrast {
            return self.clone();
        }
        Style {
            rule: self.text.opacity(0.08),
            divider: self.separator(),
            settings_divider: self.separator(),
            hover: self.text.opacity(0.09),
            selected: self.text.opacity(0.13),
            pressed: self.text.opacity(0.17),
            ..self.clone()
        }
    }

    /// The palette over art's ambient colour: cards, fills and lines are
    /// translucent shades of the text colour, so they take on the colour
    /// beneath rather than sitting on it as grey.
    pub fn over_art(&self) -> Style {
        // High contrast keeps its solid fills and lines.
        if self.high_contrast {
            return self.clone();
        }
        let shade = |amount: f32| self.text.opacity(amount);
        Style {
            sidebar: shade(0.06),
            card: shade(0.09),
            inset: shade(0.06),
            fill: shade(0.1),
            window_button_hover: shade(0.18),
            window_button_pressed: shade(0.26),
            switch_off: shade(0.24),
            ..self.translucent_highlights()
        }
    }

    /// The palette on glass over a picture ([`crate::Popover::glass`]): the
    /// floating one, its fills taking on the colour beneath, and the quieter
    /// words stronger, to read on whatever the picture is. High contrast has
    /// no glass.
    pub fn on_glass(&self) -> Style {
        let raised = self.raised();
        if self.high_contrast {
            return raised;
        }
        Style {
            muted: crate::motion::mix(raised.muted, raised.text, 0.45),
            ..raised.over_art()
        }
    }

    /// What lights a picture under the pointer, over it all.
    pub fn picture_light(&self) -> Hsla {
        self.text.opacity(0.09)
    }

    /// The palette beside a web page's own colours: always dark, as sites
    /// are, the page and header in the site's top bar's colour (`page`,
    /// `0xRRGGBB`), the sidebar in the colour the site gives it (`behind`)
    /// or a lighter shade, and highlights, hovers and fills lighter shades
    /// of the bar's, so nothing grey sits beside it.
    pub fn shop(&self, page: u32, behind: Option<u32>) -> Style {
        let dark = Style::for_scheme(self.font.clone(), false, self.desktop_accent)
            .with_high_contrast(self.high_contrast);
        if self.high_contrast {
            // High contrast keeps its own palette beside the site's.
            return Style {
                main: rgb(page).into(),
                ..dark
            };
        }
        let shade = |lift: u32| rgb(lifted(page, lift)).into();
        Style {
            main: rgb(page).into(),
            card: shade(20),
            sidebar: behind.map_or_else(|| shade(10), |behind| rgb(behind).into()),
            inset: shade(15),
            fill: shade(20),
            rule: shade(18),
            window_button_hover: shade(32),
            window_button_pressed: shade(41),
            ..dark
        }
        .on(rgb(page).into())
    }

    /// The palette `t` of the way from this one to `to`, every colour mixed
    /// ([`crate::motion::mix`]): how a window's colours change from one
    /// palette to another.
    pub fn mix(&self, to: &Style, t: f32) -> Style {
        if t <= 0. {
            return self.clone();
        }
        if t >= 1. {
            return to.clone();
        }
        let mix = |a: Hsla, b: Hsla| crate::motion::mix(a, b, t);
        Style {
            font: to.font.clone(),
            main: mix(self.main, to.main),
            sidebar: mix(self.sidebar, to.sidebar),
            card: mix(self.card, to.card),
            pane: mix(self.pane, to.pane),
            scrim: mix(self.scrim, to.scrim),
            surface: mix(self.surface, to.surface),
            inset: mix(self.inset, to.inset),
            fill: mix(self.fill, to.fill),
            hover: mix(self.hover, to.hover),
            pressed: mix(self.pressed, to.pressed),
            selected: mix(self.selected, to.selected),
            text: mix(self.text, to.text),
            muted: mix(self.muted, to.muted),
            error: mix(self.error, to.error),
            rule: mix(self.rule, to.rule),
            edge: mix(self.edge, to.edge),
            shadow: mix(self.shadow, to.shadow),
            accent: mix(self.accent, to.accent),
            desktop_accent: to.desktop_accent,
            light: if t < 0.5 { self.light } else { to.light },
            window_button_hover: mix(self.window_button_hover, to.window_button_hover),
            window_button_pressed: mix(self.window_button_pressed, to.window_button_pressed),
            accent_hover: mix(self.accent_hover, to.accent_hover),
            on_accent: mix(self.on_accent, to.on_accent),
            badge: mix(self.badge, to.badge),
            on_badge: mix(self.on_badge, to.on_badge),
            knob_on: mix(self.knob_on, to.knob_on),
            switch_off: mix(self.switch_off, to.switch_off),
            knob_off: mix(self.knob_off, to.knob_off),
            // A rim comes and goes with high contrast, fading as it does.
            rim: match (self.rim, to.rim) {
                (Some(a), Some(b)) => Some(mix(a, b)),
                (Some(a), None) => Some(a.opacity(1. - t)),
                (None, Some(b)) => Some(b.opacity(t)),
                (None, None) => None,
            },
            border: mix(self.border, to.border),
            divider: mix(self.divider, to.divider),
            settings_divider: mix(self.settings_divider, to.settings_divider),
            control_edge: mix(self.control_edge, to.control_edge),
            settings_heading: mix(self.settings_heading, to.settings_heading),
            settings_description: mix(self.settings_description, to.settings_description),
            row_button: mix(self.row_button, to.row_button),
            row_button_hover: mix(self.row_button_hover, to.row_button_hover),
            button_neutral: mix(self.button_neutral, to.button_neutral),
            button_neutral_hover: mix(self.button_neutral_hover, to.button_neutral_hover),
            destructive: mix(self.destructive, to.destructive),
            destructive_hover: mix(self.destructive_hover, to.destructive_hover),
            success: mix(self.success, to.success),
            menu_over_dialog: mix(self.menu_over_dialog, to.menu_over_dialog),
            text_selection: mix(self.text_selection, to.text_selection),
            selected_text: mix(self.selected_text, to.selected_text),
            high_contrast: if t < 0.5 {
                self.high_contrast
            } else {
                to.high_contrast
            },
        }
    }

    /// The same palette with another desktop accent.
    pub fn with_accent(&self, accent: u32) -> Style {
        self.accent_palette(accent, muted_accent(accent, self.light))
    }

    /// Use a colour already adjusted for this surface without muting it again.
    pub fn with_resolved_accent(&self, chosen: u32) -> Style {
        self.accent_palette(chosen, chosen)
    }

    fn accent_palette(&self, accent: u32, chosen: u32) -> Style {
        Style {
            accent: rgb(chosen).into(),
            accent_hover: rgb(blend(chosen, 0xffffff, 0.12)).into(),
            desktop_accent: accent,
            on_accent: on_accent(chosen),
            knob_on: rgb(blend(0xffffff, chosen, 0.14)).into(),
            text_selection: selection(chosen, self.light),
            selected_text: match self.high_contrast {
                true => self.text,
                false => selected_text(rgb(chosen).into(), self.light),
            },
            ..self.clone()
        }
    }

    /// The desktop's accent as 0xRRGGBB, as it gave it: to carry over to a
    /// new palette.
    pub fn accent_rgb(&self) -> u32 {
        self.desktop_accent
    }

    /// Selected text over another accent of a view's own (a game's colour),
    /// washed as [`Style::text_selection`] is over the desktop's.
    pub fn selection_of(&self, accent: Hsla) -> Hsla {
        accent.opacity(selection_wash(self.light))
    }

    /// The selected text over that wash, as [`Style::selected_text`] is.
    pub fn selected_text_of(&self, accent: Hsla) -> Hsla {
        selected_text(accent, self.light)
    }
}

/// Selected text: a wash of the accent, and the caret's colour; light enough
/// that the text on it keeps its contrast.
fn selection(accent: u32, light: bool) -> Hsla {
    Hsla::from(rgb(accent)).opacity(selection_wash(light))
}

/// How much of the accent selected text is washed with.
fn selection_wash(light: bool) -> f32 {
    if light { 0.22 } else { 0.32 }
}

/// Selected text: the accent most of the way to white on dark, and to black
/// on light. The words change colour with what's behind them, so the wash can
/// be quiet and still be seen.
fn selected_text(accent: Hsla, light: bool) -> Hsla {
    let (to, share) = if light { (0., 0.55) } else { (1., 0.72) };
    let accent = skaera::Rgba::from(accent);
    let mix = |from: f32| from + (to - from) * share;
    skaera::Rgba {
        r: mix(accent.r),
        g: mix(accent.g),
        b: mix(accent.b),
        a: 1.,
    }
    .into()
}

/// One of the accent colours: the colour in the dark palette and in the
/// light one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentFamily {
    pub dark: u32,
    pub light: u32,
}

/// The accents: distinctive named colours, each where the xkcd colour
/// survey's name for it sits (the colour is among the three nearest of its
/// 400 most used names), at its hue's natural lightness and the least
/// chroma that keeps the name; every one stands out from its page (APCA Lc
/// 40 on black, 55 on white, Graphite a little less as the quiet choice)
/// and takes a label ([`on_accent`]). Picked as the set whose closest pair
/// is furthest apart, for normal vision and for deuteranopia. The light
/// shades are dark enough for WCAG's 3:1 for graphics against the page and
/// a selected tile, as folders need; all but Amber's, which past ochre
/// turns brown, and keeps 3:1 against the page only.
///
/// They are for telling things apart, such as calendars and people. Controls
/// take the desktop's own hue instead ([`muted_accent`]). Lime and Amber are
/// too light to show on a white page, so their light shades are their darker
/// namesakes, grass green and ochre.
pub const ACCENTS: [AccentFamily; 10] = [
    family(0x469cdf, 0x3b7db1), // Cerulean
    family(0x7a87c9, 0x616fc3), // Cornflower
    family(0xa388bf, 0x9373ba), // Lavender
    family(0xe16e89, 0xac4a5b), // Rose
    family(0xd36d63, 0xcd6056), // Coral
    family(0xdea645, 0xad8522), // Amber
    family(0xa5e956, 0x538f34), // Lime
    family(0x5c9f84, 0x3e9065), // Jade
    family(0x84c7ba, 0x179084), // Turquoise
    family(0x737b85, 0x616a76), // Graphite
];

/// What each of [`ACCENTS`] is called, for a choice of them.
pub const ACCENT_NAMES: [&str; ACCENTS.len()] = [
    "Cerulean",
    "Cornflower",
    "Lavender",
    "Rose",
    "Coral",
    "Amber",
    "Lime",
    "Jade",
    "Turquoise",
    "Graphite",
];

const fn family(dark: u32, light: u32) -> AccentFamily {
    AccentFamily { dark, light }
}

/// `colour`'s lightness in OKLab, and its a and b: its hue and strength.
fn oklab(colour: u32) -> [f32; 3] {
    let [r, g, b] = [16, 8, 0].map(|shift| linear((colour >> shift) & 255));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// The 0xRRGGBB colour at an OKLab lightness, a and b, weakened as little as
/// it takes for a screen to show it at that lightness.
fn from_oklab([lightness, mut a, mut b]: [f32; 3]) -> u32 {
    loop {
        let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        let parts = [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ];
        if parts.iter().all(|part| (-0.001..=1.001).contains(part)) || a.hypot(b) < 0.001 {
            return parts.into_iter().fold(0, |out, part| {
                let part = part.clamp(0., 1.);
                let part = if part <= 0.0031308 { part * 12.92 } else { 1.055 * part.powf(1. / 2.4) - 0.055 };
                out << 8 | (part * 255.).round() as u32
            });
        }
        a *= 0.98;
        b *= 0.98;
    }
}

/// One 8-bit sRGB channel, in linear light.
fn linear(channel: u32) -> f32 {
    let c = channel as f32 / 255.;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// WCAG's contrast ratio between two 0xRRGGBB colours, from 1 to 21.
pub fn wcag(one: u32, other: u32) -> f32 {
    let [one, other] = [one, other].map(|colour| {
        let [r, g, b] = [16, 8, 0].map(|shift| linear((colour >> shift) & 255));
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    });
    one.max(other) / one.min(other)
}

/// The accent controls are drawn in for the desktop's `accent`, in the `light`
/// or dark palette: the same hue, a little softer, and made lighter or darker
/// only as far as it takes to show on a selected row, the hardest place for it:
/// 4.45:1 on dark, and the 3:1 graphics need on light.
pub fn muted_accent(accent: u32, light: bool) -> u32 {
    let [mut lightness, a, b] = oklab(accent);
    let (behind, least, step) = match light {
        true => (Colours::LIGHT.selected, 3., -0.004),
        false => (Colours::DARK.selected, 4.45, 0.004),
    };
    loop {
        let chosen = from_oklab([lightness, a * 0.85, b * 0.85]);
        if wcag(chosen, behind) >= least || !(0. ..=1.).contains(&lightness) {
            return chosen;
        }
        lightness += step;
    }
}

/// Text on `accent`: white or black, whichever APCA reads as the stronger
/// contrast. The light ones, such as Amber and Lime, take black.
pub fn on_accent(accent: u32) -> Hsla {
    if apca(0xffffff, accent).abs() >= apca(0x000000, accent).abs() {
        skaera::white()
    } else {
        skaera::black()
    }
}

/// [`on_accent`] for a glyph on a solid `fill` of another colour, such as a badge's green or
/// red: what reads on the accent may not on that.
pub(crate) fn ink_on(fill: Hsla) -> Hsla {
    let Rgba { r, g, b, .. } = fill.into();
    let [r, g, b] = [r, g, b].map(|c| (c.clamp(0., 1.) * 255.).round() as u32);
    on_accent(r << 16 | g << 8 | b)
}

/// APCA 0.0.98G's lightness contrast (Lc) of `text` on `background`, both
/// 0xRRGGBB: positive for dark text on light, negative for light on dark.
pub fn apca(text: u32, background: u32) -> f32 {
    let luminance = |colour: u32| {
        let [r, g, b] = [16, 8, 0].map(|shift| ((colour >> shift) & 255) as f32 / 255.);
        let y = 0.2126729 * r.powf(2.4) + 0.7151522 * g.powf(2.4) + 0.072175 * b.powf(2.4);
        if y > 0.022 { y } else { y + (0.022 - y).powf(1.414) }
    };
    let (text, background) = (luminance(text), luminance(background));
    if (background - text).abs() < 0.0005 {
        return 0.;
    }
    if background > text {
        let s = (background.powf(0.56) - text.powf(0.57)) * 1.14;
        if s < 0.1 { 0. } else { (s - 0.027) * 100. }
    } else {
        let s = (background.powf(0.65) - text.powf(0.62)) * 1.14;
        if s > -0.1 { 0. } else { (s + 0.027) * 100. }
    }
}

/// `a` moved `t` of the way to `b`, per channel, as 0xRRGGBB.
pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |out, shift| {
        let (x, y) = (((a >> shift) & 255) as f32, ((b >> shift) & 255) as f32);
        out | (((x + (y - x) * t).round() as u32) << shift)
    })
}

/// A size of text and the line it sits on, in points, before the desktop's
/// large-text scaling ([`text::scale`]); [`TextSize::px`] and
/// [`TextSize::line_px`] give them scaled, as the widgets draw them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSize {
    pub size: f32,
    pub line: f32,
}

impl TextSize {
    /// The text's size, scaled for the desktop's large text.
    pub fn px(self) -> skaera::Pixels {
        skaera::px(self.size * text::scale())
    }

    /// The line's height, scaled for the desktop's large text.
    pub fn line_px(self) -> skaera::Pixels {
        skaera::px(self.line * text::scale())
    }
}

/// The type scale.
pub mod text {
    use super::TextSize;
    use std::cell::Cell;

    thread_local! {
        /// How much larger than the scale the desktop wants text drawn
        /// (GNOME's Large Text is 1.25). Kept for the thread the app's
        /// windows draw on, so each test thread has its own.
        static SCALE: Cell<f32> = const { Cell::new(1.) };
    }

    /// How much larger than the scale text is drawn: GNOME's
    /// `text-scaling-factor`, 1 unless the desktop has Large Text on.
    pub fn scale() -> f32 {
        SCALE.with(Cell::get)
    }

    /// Draws text `scale` times the scale's sizes from the next frame,
    /// within reason (half to three times). [`crate::init`] sets it from
    /// the desktop and follows it.
    pub fn set_scale(scale: f32) {
        let scale = if scale.is_finite() {
            scale.clamp(0.5, 3.)
        } else {
            1.
        };
        SCALE.with(|cell| cell.set(scale));
    }

    // The type scale: four title levels over body text, then the smaller
    // sizes. Every text in an app is one of these, so nothing is a size of its
    // own.

    /// The largest display text, such as a game's name over its page or a
    /// person's on their profile.
    pub const TITLE_1: TextSize = TextSize {
        size: 28.,
        line: 34.,
    };
    /// A page's large title, at phone width.
    pub const TITLE_2: TextSize = TextSize {
        size: 24.,
        line: 30.,
    };
    /// A large figure or a section's display line.
    pub const TITLE_3: TextSize = TextSize {
        size: 20.,
        line: 26.,
    };
    /// Dialog titles.
    pub const TITLE_4: TextSize = TextSize {
        size: 17.,
        line: 24.,
    };
    /// A page's large title, at phone width ([`TITLE_2`]).
    pub const LARGE_TITLE: TextSize = TITLE_2;
    /// Dialog titles ([`TITLE_4`]).
    pub const TITLE: TextSize = TITLE_4;
    /// Rows, menu items, buttons, fields and body copy.
    pub const BODY: TextSize = TextSize {
        size: 14.,
        line: 20.,
    };
    /// Group headings, values, shortcuts and supporting copy.
    pub const SECONDARY: TextSize = TextSize {
        size: 13.,
        line: 18.,
    };
    /// Footnotes and descriptions.
    pub const CAPTION: TextSize = TextSize {
        size: 12.,
        line: 16.,
    };
}

/// Corner radii, in points.
pub mod radius {
    /// Shared window corners. Roles keep their names so callers can express
    /// intent. Drawing clamps corners to half the shortest side.
    pub const SURFACE: f32 = 20.;
    /// Dense content such as calendar events, list items and selection bands.
    pub const CONTROL: f32 = 8.;
    /// Flat hover, press, selection and focus shapes.
    pub const HIGHLIGHT: f32 = 12.;
    /// Compatibility with 0.3.5. Use [`HIGHLIGHT`] for every control size.
    pub const fn highlight(_short_side: f32) -> f32 {
        HIGHLIGHT
    }

    /// Compatibility with 0.3.5. Touch changes the target size only.
    pub const fn control_highlight(_touch: bool) -> f32 {
        HIGHLIGHT
    }

    /// Highlighted rows.
    pub const ROW: f32 = HIGHLIGHT;
    /// A sheet's top corners.
    pub const SHEET: f32 = SURFACE;
    /// Path bars, text and search fields, including password entries.
    pub const FIELD: f32 = 12.;
    /// Docked and inline tab highlights, including hover and press.
    pub const TAB: f32 = HIGHLIGHT;
    /// Small square controls including Minimize, Maximize and Restore.
    pub const SMALL: f32 = 8.;
    /// Compact actions such as Add and chips.
    pub const COMPACT: f32 = 10.;
    /// Large filled buttons. Leave straight edges at 40 points tall.
    pub const BUTTON: f32 = 12.;
    /// Floating strips, toasts and selection actions.
    pub const STRIP: f32 = 16.;
    /// Round at its ends, a pill (or a circle when it's as wide as it's
    /// tall): drawn clamped to half the shorter side.
    pub const PILL: f32 = 9999.;
}

/// The spacing scale, in points.
pub mod space {
    pub const XS: f32 = 4.;
    pub const S: f32 = 8.;
    pub const M: f32 = 12.;
    pub const L: f32 = 16.;
    pub const XL: f32 = 20.;
}

/// Sizes of the window and its controls, in points. `touch` is for a
/// touchscreen, where controls grow to take a finger.
pub mod size {
    use skaera::{Pixels, px};

    /// Around a floating window, where its shadow fades out and the pointer
    /// can take its edge to resize it.
    pub const RESIZE_INSET: f32 = 18.;
    /// The window's corner radius.
    pub const WINDOW_RADIUS: Pixels = px(super::radius::SURFACE);

    /// Buttons, menu rows and fields.
    pub const fn control_height(touch: bool) -> f32 {
        if touch { 48. } else { 36. }
    }

    /// Rows in a settings group.
    pub const fn row_height(touch: bool) -> f32 {
        if touch { 52. } else { 44. }
    }

    /// A window's header bar.
    pub const fn header_height(touch: bool) -> f32 {
        if touch { 64. } else { 56. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hsla(colour: u32) -> Hsla {
        rgb(colour).into()
    }

    #[skaera::test]
    fn the_current_palette_follows_the_global(cx: &mut skaera::TestAppContext) {
        assert!(!Style::with_current(|style| style.light), "dark before any");
        cx.update(|cx| Style::for_scheme("Inter".into(), true, DEFAULT_ACCENT).install(cx));
        assert!(Style::current().light);
        // Set later as any global is, it's followed all the same.
        cx.update(|cx| {
            let style = cx.global::<Style>().with_accent(0xe62d42);
            cx.set_global(style);
        });
        cx.run_until_parked();
        assert_eq!(Style::with_current(Style::accent_rgb), 0xe62d42);
        assert!(Style::current().light);
    }

    /// A page that keeps still, and how often it's been drawn.
    struct Still(usize);

    impl skaera::Render for Still {
        fn render(
            &mut self,
            _: &mut skaera::Window,
            _: &mut skaera::Context<Self>,
        ) -> impl skaera::IntoElement {
            self.0 += 1;
            skaera::Empty
        }
    }

    /// It kept its old colours until something else had it drawn again.
    #[skaera::test]
    fn a_still_window_is_drawn_again_in_another_palette(cx: &mut skaera::TestAppContext) {
        let palette = |light| Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
        cx.update(|cx| palette(false).install(cx));
        let (page, cx) = cx.add_window_view(|_, _| Still(0));
        cx.run_until_parked();
        let drawn = |cx: &mut skaera::VisualTestContext| page.read_with(cx, |page, _| page.0);
        let before = drawn(cx);
        cx.update(|_, cx| cx.set_global(palette(true)));
        cx.run_until_parked();
        assert_eq!(drawn(cx), before + 1);
        cx.update(|_, cx| cx.set_global(palette(true)));
        cx.run_until_parked();
        assert_eq!(drawn(cx), before + 1, "it's the same palette");
        cx.update(|_, cx| palette(false).install(cx));
        cx.run_until_parked();
        assert_eq!(drawn(cx), before + 2);
    }

    #[test]
    fn each_scheme_has_its_own_colours() {
        let dark = Style::new("Inter".into(), WindowAppearance::Dark, DEFAULT_ACCENT);
        let light = Style::new("Inter".into(), WindowAppearance::Light, DEFAULT_ACCENT);
        assert!(!dark.light && light.light);
        assert_eq!(dark.main, hsla(0x000000));
        assert_eq!(light.main, hsla(0xfafafa));
        assert_eq!(dark.text, hsla(0xf0f0f0));
        assert_eq!(light.text, hsla(0x1f1f1f));
        assert_eq!(dark.divider, hsla(0x1a1a1a));
        assert_eq!(light.control_edge, hsla(0xcdcdcd));
        assert_eq!(dark.scrim, skaera::black().opacity(0.44));
        assert_eq!(light.edge, skaera::black().opacity(0.12));
        assert!(is_light(WindowAppearance::VibrantLight));
        assert!(!is_light(WindowAppearance::VibrantDark));
    }

    #[test]
    fn what_floats_is_a_grey_and_whats_on_it_a_step_lighter() {
        let dark = Style::new("Inter".into(), WindowAppearance::Dark, DEFAULT_ACCENT);
        let raised = dark.raised();
        assert_eq!(raised.main, dark.surface);
        let steps = [dark.main, raised.main, raised.inset, raised.fill];
        for pair in steps.windows(2) {
            assert!(pair[1].l > pair[0].l + 0.03, "{pair:?}");
        }
        // Again, as a popover in a dialog, it goes no higher.
        assert_eq!(raised.raised(), raised);
        // A menu does, or it would be the dialog's own grey.
        assert!(dark.menu().surface.l > dark.surface.l + 0.03);
        assert_eq!(dark.menu().main, dark.menu().surface);
        assert_eq!(raised.menu(), dark.menu());
        let light = Style::new("Inter".into(), WindowAppearance::Light, DEFAULT_ACCENT);
        assert_eq!(light.raised().fill, light.fill);
        let high = dark.with_high_contrast(true);
        assert_eq!(high.raised().fill, high.fill);
    }

    /// What lights, what's chosen and what's pressed are as clear on every
    /// surface.
    #[test]
    fn a_highlight_is_the_same_step_on_every_surface() {
        let seen = |colour: Hsla| {
            let [r, g, b] = {
                let c = Rgba::from(colour);
                [c.r, c.g, c.b]
            }
            .map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if y > 0.008856 { 116. * y.cbrt() - 16. } else { 903.3 * y }
        };
        for scheme in [WindowAppearance::Dark, WindowAppearance::Light] {
            let style = Style::new("Inter".into(), scheme, DEFAULT_ACCENT);
            let raised = style.raised();
            let on = [
                style.clone(),
                style.on(style.sidebar),
                style.on(style.card),
                style.on(style.inset),
                raised.clone(),
                raised.on(raised.sidebar),
                raised.on(raised.card),
            ];
            for style in on {
                let steps = [
                    (style.hover, HOVER_STEP),
                    (style.selected, CHOSEN_STEP),
                    (style.pressed, PRESSED_STEP),
                ];
                for (colour, step) in steps {
                    let by = (seen(colour) - seen(style.main)).abs();
                    assert!((by - step).abs() < 0.5, "{by} for {step} on {:?}", style.main);
                }
            }
        }
    }

    #[test]
    fn highlights_preserve_art_and_tinted_surfaces() {
        for light in [true, false] {
            let base = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            assert_eq!(base.sidebar.s, 0.);
            if !light {
                assert_eq!(base.main, hsla(0x000000));
                assert_eq!(base.sidebar, hsla(0x0c0c0c));
            }
            for style in [base.over_art(), base.on_glass(), base.shop(0x1b2838, None),
                          base.on(base.sidebar.opacity(0.5))] {
                assert!(0. < style.hover.a && style.hover.a < style.selected.a);
                assert!(style.selected.a < style.pressed.a && style.pressed.a < 1.);
                assert_eq!(style.hover.s, 0.);
            }
            let high = base.with_high_contrast(true);
            assert_eq!(high.translucent_highlights(), high);
        }
    }

    #[test]
    fn cards_stand_apart_from_pages_and_keep_their_rules_visible() {
        for light in [true, false] {
            let base = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            for style in [base.clone(), base.raised()] {
                assert_eq!(style.card.s, 0.);
                let contrast = |a: Hsla, b: Hsla| if light { a.l - b.l } else { b.l - a.l };
                assert!(contrast(style.main, style.card) > 0.03);
                let line = style.card.blend(style.card_rule());
                assert!(contrast(style.card, line) > 0.03);
                assert_eq!(style.with_high_contrast(true).card_rule().a, 1.);
            }
            assert!(base.over_art().card.a < 1.);
        }
    }

    #[test]
    fn separators_follow_glass_and_tint_but_keep_high_contrast_solid() {
        for light in [true, false] {
            let base = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            let line = base.text.opacity(0.12);
            assert_eq!(base.menu().separator(), line);
            for palette in [base.on_glass(), base.over_art(), base.on(hsla(0x163427))] {
                assert_eq!(palette.divider, line);
                assert_eq!(palette.settings_divider, line);
                assert_eq!(palette.rule, base.text.opacity(0.08));
            }
            let high = base.with_high_contrast(true);
            assert_eq!(high.on_glass().separator(), high.divider);
            assert_eq!(high.menu().separator().a, 1.);
        }
    }

    #[test]
    fn a_shops_shades_keep_its_tint() {
        assert_eq!(lifted(0x101014, 10), 0x1a1a1f);
        assert_eq!(lifted(0x000000, 20), 0x141414);
        assert_eq!(lifted(0xfafafa, 20), 0xffffff);
        let shop = Style::new("Inter".into(), WindowAppearance::Light, DEFAULT_ACCENT)
            .shop(0x1b2838, None);
        assert!(!shop.light);
        assert_eq!(shop.main, hsla(0x1b2838));
    }

    #[test]
    fn resolved_accent_is_applied_once() {
        for light in [true, false] {
            let base = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            let colour = 0x455adc;
            let once = base.with_accent(colour);
            let resolved = base.with_resolved_accent(muted_accent(colour, light));
            assert_eq!(once.accent, resolved.accent);
            assert_eq!(once.text_selection, resolved.text_selection);
            assert_eq!(once.on_accent, resolved.on_accent);
        }
    }

    #[test]
    fn accent_survives_a_change_of_palette() {
        let dark = Style::new("Inter".into(), WindowAppearance::Dark, DEFAULT_ACCENT);
        assert_eq!(dark.accent_rgb(), DEFAULT_ACCENT);
        let light = Style::new("Inter".into(), WindowAppearance::Light, dark.accent_rgb());
        assert_eq!(light.accent_rgb(), DEFAULT_ACCENT);
        assert_ne!(light.main, dark.main);
        let teal = dark.with_accent(0x2190a4);
        assert_eq!(teal.accent_rgb(), 0x2190a4);
        assert_eq!(teal.accent, hsla(muted_accent(0x2190a4, false)));
        assert_eq!(teal.main, dark.main);
    }

    /// GNOME's swatches, as the portal gives them, with Ubuntu's brown last,
    /// and colours a desktop that takes any might give.
    const DESKTOP: [u32; 19] = [
        0x3584e4, 0x2190a4, 0x3a944a, 0xc88800, 0xed5b00, 0xe62d42, 0xd56199, 0x9141ac, 0x6f8396, 0xb39169, 0xffff00,
        0x00ff00, 0x0000ff, 0xff00ff, 0x00ffff, 0x101040, 0x808080, 0x000000, 0xffffff,
    ];

    #[test]
    fn the_accent_keeps_the_desktops_hue_and_shows() {
        for accent in DESKTOP {
            let [_, a, b] = oklab(accent);
            for (light, behind, least) in [
                (false, Colours::DARK.selected, 4.45),
                (true, Colours::LIGHT.selected, 3.),
                (true, Colours::LIGHT.main, 3.7),
            ] {
                let chosen = muted_accent(accent, light);
                let shown = wcag(chosen, behind);
                assert!(shown >= least, "{accent:06x} as {chosen:06x} on {behind:06x}: {shown}");
                let [_, ca, cb] = oklab(chosen);
                // Rounding to 8 bits turns a faint hue a little.
                if ca.hypot(cb) > 0.03 {
                    let turned = (cb.atan2(ca) - b.atan2(a)).to_degrees().rem_euclid(360.);
                    assert!(turned.min(360. - turned) < 2., "{accent:06x} as {chosen:06x}: {turned} degrees");
                }
                assert!(ca.hypot(cb) <= a.hypot(b) * 0.85 + 0.005, "{accent:06x} is no stronger");
            }
        }
        // A grey stays grey.
        let grey = muted_accent(0x808080, false);
        assert_eq!(grey & 255, grey >> 16);
        let style = Style::new("Inter".into(), WindowAppearance::Dark, 0x2190a4);
        let teal = muted_accent(0x2190a4, false);
        assert_eq!(style.accent, hsla(teal));
        assert_eq!(style.accent_hover, hsla(blend(teal, 0xffffff, 0.12)));
    }

    #[test]
    fn the_desktops_accents_take_labels_and_selected_text() {
        for accent in DESKTOP {
            for (light, colours) in [(false, Colours::DARK), (true, Colours::LIGHT)] {
                let chosen = muted_accent(accent, light);
                let label = apca(0xffffff, chosen).abs().max(apca(0x000000, chosen).abs());
                assert!(label >= 55., "{chosen:06x} takes a label at Lc {label}");
                let text = skaera::Rgba::from(selected_text(rgb(chosen).into(), light));
                let text = [text.r, text.g, text.b]
                    .into_iter()
                    .fold(0, |out, part| out << 8 | (part * 255.).round() as u32);
                for behind in [colours.main, colours.fill] {
                    let wash = blend(behind, chosen, selection_wash(light));
                    let shown = apca(text, wash).abs();
                    assert!(shown >= 60., "{chosen:06x}, light {light}: Lc {shown}");
                }
            }
        }
    }

    #[test]
    fn every_accent_shows_on_its_page_and_takes_a_label() {
        for family in &ACCENTS {
            let graphite = std::ptr::eq(family, ACCENTS.last().unwrap());
            for (accent, page, least) in [
                (family.dark, Colours::DARK.main, if graphite { 30. } else { 40. }),
                (family.light, Colours::LIGHT.main, 55.),
            ] {
                let shown = apca(accent, page).abs();
                assert!(shown >= least, "{accent:06x} on {page:06x}: Lc {shown}");
                let label = apca(0xffffff, accent).abs().max(apca(0x000000, accent).abs());
                assert!(label >= 59., "{accent:06x} takes a label at Lc {label}");
            }
        }
        // Selected text reads on its wash, over the page and over a field.
        for family in &ACCENTS {
            for (light, accent, colours) in [
                (false, family.dark, Colours::DARK),
                (true, family.light, Colours::LIGHT),
            ] {
                let text = skaera::Rgba::from(selected_text(rgb(accent).into(), light));
                let text = [text.r, text.g, text.b]
                    .into_iter()
                    .fold(0, |out, part| out << 8 | (part * 255.).round() as u32);
                for behind in [colours.main, colours.fill] {
                    let wash = blend(behind, accent, selection_wash(light));
                    let shown = apca(text, wash).abs();
                    assert!(shown >= 60., "{accent:06x}, light {light}: Lc {shown}");
                }
            }
        }
        // Dark text on the light accents on black, white on the rest.
        assert_eq!(on_accent(0xa5e956), skaera::black());
        assert_eq!(on_accent(0x469cdf), skaera::white());
    }

    #[test]
    fn the_knob_takes_a_little_accent() {
        // The knob for GNOME's blue.
        assert_eq!(blend(0xffffff, 0x3584e4, 0.14), 0xe3eefb);
        assert_eq!(blend(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(blend(0x123456, 0x654321, 0.), 0x123456);
        assert_eq!(blend(0x123456, 0x654321, 1.), 0x654321);
    }

    #[test]
    fn a_mix_runs_from_one_palette_to_the_other() {
        let dark = Style::new("Inter".into(), WindowAppearance::Dark, DEFAULT_ACCENT);
        let light = Style::new("Inter".into(), WindowAppearance::Light, DEFAULT_ACCENT);
        assert_eq!(dark.mix(&light, 0.), dark);
        assert_eq!(dark.mix(&light, 1.), light);
        let halfway = dark.mix(&light, 0.5);
        let (a, b, m) = (
            dark.main.to_rgb(),
            light.main.to_rgb(),
            halfway.main.to_rgb(),
        );
        assert!(m.r > a.r && m.r < b.r, "{m:?}");
        assert!(halfway.light, "the light palette from halfway");
        // A rim fades in with high contrast.
        let high = dark.with_high_contrast(true);
        let rim = dark.mix(&high, 0.25).rim.unwrap();
        assert!((rim.a - high.rim.unwrap().a * 0.25).abs() < 0.001);
    }

    #[test]
    fn the_scales_are_jellyfiches() {
        assert_eq!(text::BODY.size, 14.);
        assert_eq!(text::TITLE.line, 24.);
        assert_eq!(radius::SHEET, 20.);
        assert_eq!(space::XL, 20.);
        assert_eq!(size::control_height(true), 48.);
        assert_eq!(size::row_height(false), 44.);
        assert_eq!(size::header_height(false), 56.);
    }

    /// WCAG's contrast ratio between two opaque colours.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |colour: Hsla| {
            let rgb = colour.to_rgb();
            let channel = |c: f32| {
                if c <= 0.03928 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
        };
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn floating_tab_labels_read_over_extreme_backdrops() {
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            let tabs = crate::navigation::floating::floating_palette(&style);
            for colour in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff] {
                let bar = hsla(colour).blend(crate::navigation::floating::tab_tint(&tabs));
                assert!(contrast(bar, tabs.muted) >= 4.5);
                assert!(contrast(bar.blend(tabs.hover), tabs.muted) >= 4.5);
                for overlay in [tabs.hover, tabs.pressed] {
                    let action = tabs.menu_over_dialog.blend(overlay);
                    assert!(contrast(hsla(colour).blend(action), tabs.muted) >= 4.5);
                }
                assert!(contrast(bar.blend(tabs.selected), tabs.text) >= 4.5);
            }
        }
    }

    #[test]
    fn high_contrast_reads_stronger_and_outlines_controls() {
        for light in [false, true] {
            let usual = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT);
            let high = usual.with_high_contrast(true);
            assert!(high.high_contrast && !usual.high_contrast);
            // Secondary text nearly as strong as text: 7:1 or more.
            assert!(contrast(high.muted, high.main) >= 7., "{light}");
            assert!(contrast(high.muted, high.main) > contrast(usual.muted, usual.main));
            // Lines and control edges at 3:1 or more against the page.
            for line in [high.divider, high.rule, high.control_edge, high.border] {
                assert!(contrast(line, high.main) >= 3., "{light} {line:?}");
            }
            // Text on a chosen fill stays readable.
            assert!(contrast(high.text, high.selected) >= 4.5, "{light}");
            // Controls get an outline, and glass and art keep it solid.
            assert!(high.rim.is_some());
            assert_eq!(high.over_art(), high);
            // It survives a new accent, and goes back.
            assert!(high.with_accent(0xe01b24).high_contrast);
            assert_eq!(high.with_high_contrast(false), usual);
        }
    }

    /// Over a white picture in the dark, and a black one in the light.
    #[test]
    fn words_read_on_glass_whatever_the_picture_is() {
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, DEFAULT_ACCENT).on_glass();
            let picture = if light { skaera::black() } else { skaera::white() };
            let glass = crate::motion::mix(picture, style.surface, crate::menu::GLASS_COLOUR);
            for words in [style.text, style.muted] {
                let contrast = contrast(words, glass);
                assert!(contrast >= 4.5, "{light} {contrast}");
            }
        }
        let high = Style::for_scheme("Inter".into(), false, DEFAULT_ACCENT).with_high_contrast(true);
        assert_eq!(high.on_glass(), high.raised());
    }

    #[test]
    fn large_text_scales_the_type() {
        assert_eq!(text::BODY.px(), skaera::px(14.));
        text::set_scale(1.25);
        assert_eq!(text::BODY.px(), skaera::px(17.5));
        assert_eq!(text::BODY.line_px(), skaera::px(25.));
        // Out of reason, it's held within it.
        text::set_scale(10.);
        assert_eq!(text::scale(), 3.);
        text::set_scale(f32::NAN);
        assert_eq!(text::scale(), 1.);
    }

    #[test]
    fn a_mark_on_a_badge_reads_on_the_badge_whatever_the_accent() {
        for colour in [0x26a269, 0xb3261e, 0xc0392b] {
            assert_eq!(ink_on(rgb(colour).into()), on_accent(colour));
            assert_eq!(ink_on(rgb(colour).into()), skaera::white());
        }
    }
}

#[cfg(test)]
#[test]
fn corners_follow_the_control_role_across_input_modes() {
    use radius::*;
    assert_eq!([HIGHLIGHT, ROW, TAB], [12.; 3]);
    assert_eq!([highlight(36.), highlight(40.), highlight(48.)], [12.; 3]);
    assert_eq!([control_highlight(false), control_highlight(true)], [12.; 2]);
    assert_eq!([SMALL, COMPACT, FIELD, BUTTON], [8., 10., 12., 12.]);
    assert_eq!(SURFACE - 8., BUTTON);
    assert_eq!([CONTROL, STRIP], [8., 16.]);
    for r in [SHEET, SURFACE] {
        assert_eq!(skaera::px(r), size::WINDOW_RADIUS);
    }
    assert!(PILL > SURFACE);
}
