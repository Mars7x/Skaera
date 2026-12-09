//! The window's frame, drawn by the app itself (client-side decorations), as
//! GNOME's own apps draw theirs: room around a floating window for its
//! shadow, the rounded surface, the faint outline outside it, the edges that
//! resize it, and the window buttons.
//!
//! The header bar that moves the window is [`crate::HeaderBar`]; the pieces
//! it's made of are here for an app that lays out its own:
//!
//! - [`frame`], [`surface`], [`floating`] and [`set_inset`]: the window
//!   itself.
//! - [`drag_area`]: a backdrop that moves the window when dragged, carries
//!   out GNOME's double click on title bars ([`TitlebarAction`]), and shows
//!   the window menu on a right click.
//! - [`window_button`], [`round_button`] and [`close_button`]: the round
//!   buttons, and [`ButtonLayout`], where GNOME puts them.
//! - [`header_shadow`] and [`footer_shadow`]: the shadow a header or footer
//!   casts while content has scrolled under it, low-level: pages, panes and
//!   dialogs take theirs from [`crate::ToolbarView`].
//!
//! What the window does (move, minimize, maximize, the window menu, close)
//! goes through [`perform`], which tests can record instead
//! ([`record_actions`]): Skaera's test windows can do none of it.

use crate::icons::icon;
use crate::motion::{self, ColourFade};
use crate::style::{Style, size};
use skaera::prelude::*;
use skaera::{
    App, Bounds, BoxShadow, CursorStyle, Decorations, Div, Global, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ResizeEdge,
    SharedString, Stateful, Window, WindowControls, div, point, px,
};
use std::cell::Cell;
use std::rc::Rc;

pub use crate::style::size::RESIZE_INSET;

/// How far outside its edge a press still resizes the window. The rest of
/// the shadow's room ([`RESIZE_INSET`]) passes presses to what's behind, as
/// GTK's windows do.
pub const RESIZE_REACH: f32 = skaera::CLIENT_RESIZE_REACH;

/// How far a dialog's close button sits from its top and right edges, as
/// close to the corner as GNOME's.
pub const DIALOG_CLOSE_INSET: f32 = 8.;

/// How far a press must travel before it moves the window: less is a click.
const DRAG_THRESHOLD: f64 = 4.;

/// Whether the window floats, with room around it for its shadow, rather than
/// filling the screen or a tile.
pub fn floating(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { tiling } if !tiling.is_tiled())
        && !window.is_maximized()
        && !window.is_fullscreen()
}

/// Tells the compositor how much of the window is shadow, so it snaps,
/// tiles and places the window by its visible edge (`xdg_surface`'s window
/// geometry). Call it every frame, with [`floating`]; it only sends a
/// change.
pub fn set_inset(floating: bool, window: &mut Window) {
    let client_side = matches!(window.window_decorations(), Decorations::Client { .. })
        && !window.is_fullscreen();
    let inset = px(if floating { RESIZE_INSET } else { 0. });
    if client_side && window.client_inset() != Some(inset) {
        window.set_client_inset(inset);
    }
}

/// The window's surface: when floating, rounded at the corners, with a light
/// shadow, everything inside clipped to those corners. It paints no colour
/// of its own, so each part of the window paints its own: Skaera clips each
/// layer by itself, a corner's edge pixels partly covered by each, and a
/// colour under another showed through there as a light rim.
pub fn surface<E: Styled>(content: E, floating: bool, style: &Style) -> E {
    if !floating {
        return content;
    }
    content
        .rounded(size::WINDOW_RADIUS)
        .overflow_hidden()
        // Skaera paints the shadow before clipping the children.
        .shadow(vec![BoxShadow {
            color: style.shadow,
            offset: point(px(0.), px(2.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
        }])
}

/// The frame around the [`surface`]: room for a floating window's shadow,
/// the window's one-pixel outline over everything in it, and the edges that
/// resize it. The outline is drawn here, outside the surface's clip: inside,
/// its own rounded edge and the clip's both thinned it at the corners. Its
/// colour is translucent ([`Style::edge`]), so over art it's a shade of the
/// art, not a grey line.
///
/// Each resize edge has a debug selector, `resize-Top`, `resize-TopLeft` and
/// so on, for tests.
pub fn frame(surface: impl IntoElement, floating: bool, style: &Style) -> Div {
    let mut frame = div()
        .relative()
        .size_full()
        .when(floating, |frame| frame.p(px(RESIZE_INSET)))
        .child(surface);
    if floating {
        frame = frame.child(
            div()
                .absolute()
                .top(px(RESIZE_INSET))
                .left(px(RESIZE_INSET))
                .right(px(RESIZE_INSET))
                .bottom(px(RESIZE_INSET))
                .rounded(size::WINDOW_RADIUS)
                .border_1()
                .border_color(style.edge),
        );
        for edge in [
            ResizeEdge::Top,
            ResizeEdge::Bottom,
            ResizeEdge::Left,
            ResizeEdge::Right,
            ResizeEdge::TopLeft,
            ResizeEdge::TopRight,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            frame = frame.child(resize_edge(edge));
        }
    }
    frame
}

/// A band [`RESIZE_REACH`] wide just outside one side, or at a corner a
/// square reaching as far out and as far in, over the window's rounded
/// corner.
fn resize_edge(edge: ResizeEdge) -> impl IntoElement {
    use ResizeEdge::*;
    let out = px(RESIZE_INSET - RESIZE_REACH);
    let reach = px(RESIZE_REACH);
    let along = px(RESIZE_INSET + RESIZE_REACH);
    let corner = reach * 2.;
    let name = format!("resize-{edge:?}");
    let strip = div().absolute().occlude().debug_selector(move || name);
    let strip = match edge {
        Top => strip.top(out).left(along).right(along).h(reach),
        Bottom => strip.bottom(out).left(along).right(along).h(reach),
        Left => strip.left(out).top(along).bottom(along).w(reach),
        Right => strip.right(out).top(along).bottom(along).w(reach),
        TopLeft => strip.top(out).left(out).size(corner),
        TopRight => strip.top(out).right(out).size(corner),
        BottomLeft => strip.bottom(out).left(out).size(corner),
        BottomRight => strip.bottom(out).right(out).size(corner),
    };
    let cursor = match edge {
        Top | Bottom => CursorStyle::ResizeUpDown,
        Left | Right => CursorStyle::ResizeLeftRight,
        TopLeft | BottomRight => CursorStyle::ResizeUpLeftDownRight,
        TopRight | BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    strip
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
}

/// Something the window does at the user's asking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowAction {
    /// The compositor takes the window, to move it with the pointer.
    Move,
    Minimize,
    /// Maximized, or back from it.
    ToggleMaximize,
    /// The desktop's window menu, at this point in the window.
    Menu(Point<Pixels>),
    Close,
}

/// Does `action` to the window. Where tests asked for them to be recorded
/// ([`record_actions`]), they're recorded instead.
pub fn perform(action: WindowAction, window: &mut Window, cx: &mut App) {
    #[cfg(any(test, feature = "test-support"))]
    if cx.has_global::<Recorded>() {
        cx.global_mut::<Recorded>().0.push(action);
        // The test platform moves nothing, but the press is still spent:
        // letting it go clicks nothing, as after a real move.
        if action == WindowAction::Move {
            window.start_window_move();
        }
        return;
    }
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    match action {
        WindowAction::Move => window.start_window_move(),
        WindowAction::Minimize => window.minimize_window(),
        WindowAction::ToggleMaximize => window.zoom_window(),
        WindowAction::Menu(at) => window.show_window_menu(at),
        WindowAction::Close => window.remove_window(),
    }
}

/// What the windows did, while tests record it.
#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
struct Recorded(Vec<WindowAction>);

#[cfg(any(test, feature = "test-support"))]
impl Global for Recorded {}

/// From now on, records what [`perform`] is asked to do rather than doing
/// it: Skaera's test windows can't move, minimize, maximize or show a menu.
#[cfg(any(test, feature = "test-support"))]
pub fn record_actions(cx: &mut App) {
    cx.set_global(Recorded::default());
}

/// What [`perform`] has been asked to do since [`record_actions`].
#[cfg(any(test, feature = "test-support"))]
pub fn recorded_actions(cx: &App) -> Vec<WindowAction> {
    cx.try_global::<Recorded>()
        .map(|recorded| recorded.0.clone())
        .unwrap_or_default()
}

/// What a double click on a header does: GNOME's own setting for title bars
/// (`org.gnome.desktop.wm.preferences action-double-click-titlebar`), which
/// an app drawing its own header carries out itself; Skaera does nothing with
/// it. Kept as a global, followed from the desktop by [`crate::init`] (or
/// [`crate::desktop::follow_window_settings`]); without one, it maximizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitlebarAction {
    #[default]
    ToggleMaximize,
    Minimize,
    Menu,
    Nothing,
}

impl Global for TitlebarAction {}

impl TitlebarAction {
    /// The setting's value, as gsettings prints it or the portal gives it.
    /// Wayland has no half-maximizing, so the horizontal and vertical ones
    /// maximize, as GTK's do there, and no lowering, so lower does nothing.
    pub fn parse(value: &str) -> Self {
        match value.trim().trim_matches('\'') {
            "minimize" => Self::Minimize,
            "menu" => Self::Menu,
            "none" | "lower" => Self::Nothing,
            _ => Self::ToggleMaximize,
        }
    }
}

/// Carries out a double click at `position` on a header, as the desktop is
/// set to ([`TitlebarAction`]).
pub fn titlebar_double_click(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let action = match cx
        .try_global::<TitlebarAction>()
        .copied()
        .unwrap_or_default()
    {
        TitlebarAction::ToggleMaximize => WindowAction::ToggleMaximize,
        TitlebarAction::Minimize => WindowAction::Minimize,
        TitlebarAction::Menu => WindowAction::Menu(position),
        TitlebarAction::Nothing => return,
    };
    perform(action, window, cx);
}

/// One of the window's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

impl WindowButton {
    /// Its element id and debug selector.
    pub fn id(self) -> &'static str {
        match self {
            Self::Minimize => "minimize-window",
            Self::Maximize => "maximize-window",
            Self::Close => "close-window",
        }
    }

    /// Whether the compositor lets the window do what it does.
    pub fn allowed(self, controls: &WindowControls) -> bool {
        match self {
            Self::Minimize => controls.minimize,
            Self::Maximize => controls.maximize,
            Self::Close => true,
        }
    }

    /// Its icon and name, for a window that's `maximized` or not.
    pub fn glyph(self, maximized: bool) -> (&'static str, &'static str) {
        match self {
            Self::Close => ("window-close", "Close"),
            Self::Minimize => ("window-minimize", "Minimize"),
            Self::Maximize if maximized => ("window-restore", "Restore"),
            Self::Maximize => ("window-maximize", "Maximize"),
        }
    }

    /// What it does.
    pub fn action(self) -> WindowAction {
        match self {
            Self::Minimize => WindowAction::Minimize,
            Self::Maximize => WindowAction::ToggleMaximize,
            Self::Close => WindowAction::Close,
        }
    }
}

/// Which window buttons GNOME shows, at the start of the header and at its
/// end, in order: its `org.gnome.desktop.wm.preferences button-layout`.
/// Kept as a global, followed from the desktop by [`crate::init`] (or
/// [`crate::desktop::follow_window_settings`]); without one, Close at the
/// end, as GNOME's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonLayout {
    pub start: Vec<WindowButton>,
    pub end: Vec<WindowButton>,
}

impl Global for ButtonLayout {}

impl Default for ButtonLayout {
    fn default() -> Self {
        ButtonLayout::parse("appmenu:close")
    }
}

impl ButtonLayout {
    /// The setting's value, as gsettings prints it or the portal gives it:
    /// the start's buttons, a colon, the end's. Names it doesn't know (the
    /// app menu, an icon) are left out, as is a button named twice; a
    /// value without a colon is all end.
    pub fn parse(value: &str) -> Self {
        let value = value.trim().trim_matches('\'');
        let (start, end) = value.split_once(':').unwrap_or(("", value));
        let mut seen = Vec::new();
        let mut side = |s: &str| {
            s.split(',')
                .filter_map(|word| {
                    let button = match word.trim() {
                        "close" => WindowButton::Close,
                        "maximize" => WindowButton::Maximize,
                        "minimize" => WindowButton::Minimize,
                        _ => return None,
                    };
                    if seen.contains(&button) {
                        return None;
                    }
                    seen.push(button);
                    Some(button)
                })
                .collect()
        };
        ButtonLayout {
            start: side(start),
            end: side(end),
        }
    }
}

/// How a round button looks beyond its glyph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// For a touchscreen: 48 points to press, not 36.
    pub touch: bool,
    /// Keeps the glyph lit while the window isn't active, because one of the
    /// window's own popups has the focus.
    pub lit: bool,
    /// Doesn't light under the pointer: the window is being moved.
    pub still: bool,
}

/// A round button as GNOME's window buttons are: 36 points to press (48 to
/// touch), showing a 24-point disc with a 16-point glyph. Under the pointer
/// anywhere on the button the disc lightens at once; pressed, it darkens a
/// step, fading in and out. The glyph dims while the window isn't active,
/// as the desktop's own buttons do. A press on it never reaches what's
/// behind it, so it never moves the window from a header.
pub fn round_button(
    id: impl Into<SharedString>,
    glyph: &'static str,
    label: impl Into<SharedString>,
    look: Look,
    style: &Style,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let selector = id.clone();
    div()
        .id(id.clone())
        .debug_selector(move || selector.to_string())
        // Never a Tab stop: the window's buttons, close above all, are for
        // the pointer; the keyboard closes with Escape (a dialog) or the
        // desktop's own keys (a window), so focus never lands on them.
        // Named for screen readers, as its glyph alone says nothing.
        .role(skaera::Role::Button)
        .aria_label(label.into())
        .flex_none()
        .size(px(size::control_height(look.touch)))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(disc(id, Disc::of(style), look.still))
        // On whole device pixels wherever the button lands, so the glyph's
        // thin strokes stay sharp rather than spread over two pixels.
        .child(crate::pixels::snapped(Glyph {
            glyph,
            active: style.text,
            inactive: if look.lit { style.text } else { style.muted },
        }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A window button: [`round_button`] with its glyph and name, under its id
/// ([`WindowButton::id`]). It doesn't act by itself: [`crate::HeaderBar`]
/// gives it its action, or an app its own.
pub fn window_button(
    button: WindowButton,
    maximized: bool,
    look: Look,
    style: &Style,
) -> Stateful<Div> {
    let (glyph, label) = button.glyph(maximized);
    round_button(button.id(), glyph, label, look, style)
}

/// The window's close button, standardized for closing a dialog from its
/// header, [`DIALOG_CLOSE_INSET`] from its corner: the same disc and glyph,
/// under the dialog's own `id`. Give it the dialog's close with `on_click`.
pub fn close_button(id: impl Into<SharedString>, look: Look, style: &Style) -> Stateful<Div> {
    round_button(id, "window-close", "Close", look, style)
}

/// A window button's glyph, in the text colour while the window is active
/// and muted while it isn't.
#[derive(IntoElement)]
struct Glyph {
    glyph: &'static str,
    active: Hsla,
    inactive: Hsla,
}

impl RenderOnce for Glyph {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let colour = if window.is_window_active() {
            self.active
        } else {
            self.inactive
        };
        icon(self.glyph, 16.).text_color(colour)
    }
}

/// A window button's disc (option A, from mockups): a soft tint of the
/// text colour, as a phone's sheet's close, stronger under the pointer
/// and pressed, when it also draws in a little. Over a view that blurs
/// ([`Style::blurred`]) it's glass (option C): fainter, inside a rim.
#[derive(Clone, Copy)]
struct Disc {
    rest: Hsla,
    hover: Hsla,
    pressed: Hsla,
    rim: Option<Hsla>,
}

impl Disc {
    fn of(style: &Style) -> Disc {
        let tint = |amount: f32| style.text.opacity(amount);
        if style.blurred {
            Disc {
                rest: tint(0.05),
                hover: tint(0.12),
                pressed: tint(0.2),
                rim: Some(tint(0.16)),
            }
        } else {
            Disc {
                rest: tint(0.1),
                hover: tint(0.17),
                pressed: tint(0.24),
                rim: None,
            }
        }
    }
}

/// How wide a window button's disc is, and pressed.
const DISC: f32 = 28.;
const DISC_PRESSED: f32 = 26.;

/// A window button's [`Disc`], [`DISC`] points across in the middle of its
/// button: stronger under the pointer anywhere on the button, stronger
/// still and drawn in pressed. Snapped to device pixels, so its edge stays
/// crisp.
fn disc(id: SharedString, disc: Disc, still: bool) -> impl IntoElement {
    let Disc {
        rest,
        hover,
        pressed,
        rim,
    } = disc;
    skaera::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let animate = motion::animate(cx);
            let hovered = hitbox.is_hovered(window) && !still;
            let watched = hitbox.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && watched.is_hovered(window) != hovered {
                    window.refresh();
                }
            });
            window.with_global_id(id.clone().into(), |global, window| {
                type State = (ColourFade, Rc<Cell<bool>>);
                window.with_element_state(global, |state: Option<State>, window| {
                    let (mut fade, down) =
                        state.unwrap_or_else(|| (ColourFade::new(rest), Rc::default()));
                    // Pressed while the button holds the pointer, until it's
                    // let go anywhere.
                    let (press, held) = (down.clone(), hitbox.clone());
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                        if phase.bubble()
                            && event.button == MouseButton::Left
                            && held.is_hovered(window)
                        {
                            press.set(true);
                            window.refresh();
                        }
                    });
                    let release = down.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                        if phase.bubble() && release.get() {
                            release.set(false);
                            window.refresh();
                        }
                    });
                    let target = if hovered && down.get() {
                        pressed
                    } else if hovered {
                        hover
                    } else {
                        rest
                    };
                    // Hover comes and goes at once; a press and its release
                    // fade.
                    let pressing = target == pressed || fade.target() == pressed;
                    fade.retarget(target, pressing && animate);
                    let (colour, moving) = fade.sample();
                    if moving {
                        motion::next_frame(window);
                    }
                    let scale = window.scale_factor();
                    let across = if target == pressed { DISC_PRESSED } else { DISC };
                    let edge = (across * scale).round() / scale;
                    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                    let centre = bounds.center();
                    let origin = point(
                        snap(centre.x - px(edge / 2.)),
                        snap(centre.y - px(edge / 2.)),
                    );
                    window.paint_quad(skaera::quad(
                        Bounds::new(origin, skaera::size(px(edge), px(edge))),
                        px(edge / 2.),
                        colour,
                        px(if rim.is_some() { 1.5 } else { 0. }),
                        rim.unwrap_or_else(skaera::transparent_black),
                        skaera::BorderStyle::default(),
                    ));
                    ((), (fade, down))
                })
            });
        },
    )
    .absolute()
    .inset_0()
}

/// A drag area's press between frames, kept in Skaera's element state under
/// the area's id, so a frame drawn between the press and the drag (a hover,
/// an app's own update) doesn't forget it.
#[derive(Default)]
struct DragState {
    /// Where a press that may become a window move started.
    press: Cell<Option<Point<Pixels>>>,
    /// The press under way began on a control in the area.
    on_control: Cell<bool>,
    /// The last press here let go without moving the window, on the area's
    /// own empty space: only a press after that is a double click. Skaera
    /// counts clicks by where they land in the window, and a window moved
    /// along keeps the pointer where it was in it, so a click soon after a
    /// move counted as a double click and maximized the window.
    clicked: Cell<bool>,
}

/// A backdrop that makes what it lies behind a window's title bar: dragged,
/// it moves the window; double clicked, it does what GNOME does with a
/// double click on a title bar ([`TitlebarAction`]); right clicked, it
/// shows the window menu. Place it first in a `relative` element; it fills
/// it. `id` keeps its state between frames, and must be unique in the
/// window.
///
/// A press on a control in front of it (anything drawn over it that takes
/// the pointer: a button, a field, a pill) can still move the window when
/// dragged, as in GNOME, but never counts toward a double click: it's the
/// control's click. A control that stops its press from propagating (as
/// [`round_button`] does) never moves the window. This is told apart by
/// whether the backdrop itself is the frontmost thing under the pointer
/// ([`skaera::Hitbox::is_topmost`]), so controls need nothing of their own.
pub fn drag_area(id: impl Into<SharedString>) -> impl IntoElement {
    let id: SharedString = id.into();
    skaera::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let state = window.with_global_id(id.into(), |global, window| {
                window.with_element_state(global, |state: Option<Rc<DragState>>, _| {
                    let state = state.unwrap_or_default();
                    (state.clone(), state)
                })
            });
            let (down, area) = (state.clone(), hitbox);
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                // Within the area, whether a control over it hides it from
                // the pointer (a path bar's folder occludes what's under
                // it) or not. What lies over the window instead of in its
                // header (a dialog's scrim, a menu) keeps its presses, so
                // they don't come here.
                if !phase.bubble() || !area.bounds.contains(&event.position) {
                    return;
                }
                match event.button {
                    MouseButton::Left => {
                        let on_control = !area.is_topmost(window);
                        let after_a_click = down.clicked.replace(false);
                        if event.click_count >= 2 && after_a_click && !on_control {
                            down.press.set(None);
                            titlebar_double_click(event.position, window, cx);
                        } else {
                            down.press.set(Some(event.position));
                            down.on_control.set(on_control);
                        }
                    }
                    // The window menu, from the header's own space: a
                    // control keeps its right click.
                    MouseButton::Right if area.is_topmost(window) => {
                        cx.stop_propagation();
                        perform(WindowAction::Menu(event.position), window, cx);
                    }
                    _ => {}
                }
            });
            let up = state.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                // Let go without moving the window, on the area itself: a
                // click, which a second may follow. A control's isn't one.
                // Taken as the release starts, so a control that stops its
                // click from going on (to its parents) leaves no press here
                // for the next drag to take as its own.
                if phase.capture()
                    && event.button == MouseButton::Left
                    && up.press.take().is_some()
                    && !up.on_control.get()
                {
                    up.clicked.set(true);
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                if !event.dragging() {
                    state.press.set(None);
                } else if state
                    .press
                    .get()
                    .is_some_and(|start| (event.position - start).magnitude() >= DRAG_THRESHOLD)
                {
                    state.press.set(None);
                    state.clicked.set(false);
                    perform(WindowAction::Move, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The shadow under a header: a 14-point feather, showing once what's
/// beneath has scrolled (the fork's `scroll_shadow`, which eases it in and
/// out). Kept under `id`. Place it at the top of a `relative` container
/// holding the scrolled page, after the page, so it's drawn over it. It runs
/// right to both its sides: kept a point clear of the window's edge, for
/// its outline, it left a sliver there without it. Low-level: a page, pane
/// or dialog takes its shadows from [`crate::ToolbarView`], and apps never
/// place one themselves.
pub fn header_shadow(id: &'static str, scroll: skaera::ScrollHandle, style: &Style) -> skaera::Canvas<()> {
    skaera::scroll_shadow(id, scroll, skaera::ShadowEdge::Top, shadow_colour(style))
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(14.))
}

/// The same shadow over a footer, rising from it: showing while there's
/// more to scroll to beneath, fading as the end comes into view. Place it
/// at the bottom of a `relative` container holding the scrolled page.
pub fn footer_shadow(id: &'static str, scroll: skaera::ScrollHandle, style: &Style) -> skaera::Canvas<()> {
    skaera::scroll_shadow(id, scroll, skaera::ShadowEdge::Bottom, shadow_colour(style))
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(14.))
}

/// How dark the shadow is at its edge: light, so it reads as content
/// passing under the header rather than a band across it.
pub(crate) fn shadow_colour(style: &Style) -> Hsla {
    skaera::black().opacity(if style.light { 0.05 } else { 0.19 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_follows_gnomes_title_bar_setting() {
        use TitlebarAction as A;
        assert_eq!(A::parse("'toggle-maximize'\n"), A::ToggleMaximize);
        assert_eq!(A::parse("toggle-maximize-horizontally"), A::ToggleMaximize);
        assert_eq!(A::parse("'toggle-maximize-vertically'"), A::ToggleMaximize);
        assert_eq!(A::parse("'minimize'"), A::Minimize);
        assert_eq!(A::parse("'menu'"), A::Menu);
        assert_eq!(A::parse("'none'"), A::Nothing);
        assert_eq!(A::parse("'lower'"), A::Nothing);
        assert_eq!(A::default(), A::ToggleMaximize);
    }

    #[test]
    fn buttons_go_where_gnome_puts_them() {
        use WindowButton::*;
        assert_eq!(ButtonLayout::parse("'appmenu:close'\n").end, [Close]);
        assert!(ButtonLayout::parse("'appmenu:close'").start.is_empty());
        let layout = ButtonLayout::parse("close,minimize:icon,maximize,close");
        assert_eq!(layout.start, [Close, Minimize]);
        assert_eq!(layout.end, [Maximize]);
        assert!(ButtonLayout::parse(":").end.is_empty());
        assert_eq!(ButtonLayout::parse("minimize,maximize,close").end, [Minimize, Maximize, Close]);
        assert_eq!(ButtonLayout::default().end, [Close]);
    }
}
