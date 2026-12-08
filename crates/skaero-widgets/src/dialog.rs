//! Dialogs: [`AlertDialog`], a question with its answers as buttons, and
//! [`Dialog`], the surface it stands on, for bigger dialogs.
//!
//! A dialog is a card ([`radius::SURFACE`] corners, [`Style::surface`],
//! the [`Style::edge`] outline) over the window dimmed by a [`Scrim`],
//! centred on whole device pixels. With [`Dialog::sheet`] (at phone width)
//! it's a sheet instead, rising from the window's foot across its width.
//! Escape or a press on the scrim closes it ([`Dialog::on_close`]); an
//! alert has no × of its own.
//!
//! A dialog keeps no state of the app's: the app says what it shows, and
//! is told what was answered. To fade it out after it's closed, the app
//! keeps what it showed in a [`crate::motion::Presence`] and gives the
//! dialog its [`Phase`].
//!
//! The pieces a dialog is made of ([`panel`], [`title`], [`body`],
//! [`footer`], [`tick_box`], [`centred`], [`sheet_backing`]) are here too,
//! for an app that lays one out itself.
//!
//! As libadwaita's `AdwDialog` and `AdwAlertDialog`: screen readers hear a
//! modal dialog (an alert dialog for [`AlertDialog`]) called by its title,
//! an alert's body as its description. The keyboard stays inside while
//! it's open: Tab and Shift+Tab go round its controls, Escape closes it
//! and Enter gives an alert's default answer.

use crate::button::{Button, ButtonRole, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Phase};
use crate::scrim::{Scrim, keep_presses};
use crate::style::{Style, radius, size, space, text};
use skaero::prelude::*;
use skaero::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Corners, Display, Div, Element, ElementId,
    FocusHandle, FontWeight, GlobalElementId, InspectorElementId, LayoutId, Pixels, Position,
    SharedString, Stateful, StyleRefinement, Window, canvas, div, point, px, relative,
};
use std::rc::Rc;

/// An alert's width, in points.
pub const WIDTH: f32 = 420.;
/// The room inside a dialog's edge, in points: Aera's, on the spacing
/// scale ([`space::XL`]).
pub const PADDING: f32 = space::XL;
/// How far a dialog keeps from the window's edges.
pub const MARGIN: f32 = space::M;
/// How far a sheet stops short of the window's top.
pub const SHEET_GAP: f32 = 64.;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type ResponseHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A dialog's card: the page's own dark colour ([`Style::main`]), its
/// outline, the rounded corners, and room inside, its children in a column.
/// Cards and rows inside sit lighter on it. Give it its [`shadow`] where it
/// floats; for a sheet, see [`Dialog::sheet`].
pub fn panel(style: &Style) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::L))
        .p(px(PADDING))
        .bg(style.main)
        .rounded(px(radius::SURFACE))
        .border_1()
        .border_color(style.edge)
}

/// The light shadow a dialog casts, as the window does.
pub fn shadow(style: &Style) -> BoxShadow {
    BoxShadow {
        color: style.shadow,
        offset: point(px(0.), px(2.)),
        blur_radius: px(8.),
        spread_radius: px(0.),
    }
}

/// The shadow over a sheet's top edge, cast up onto the page behind it.
pub fn sheet_shadow(style: &Style) -> BoxShadow {
    BoxShadow {
        color: skaero::black().opacity(if style.light { 0.18 } else { 0.6 }),
        offset: point(px(0.), px(-6.)),
        blur_radius: px(20.),
        spread_radius: px(0.),
    }
}

/// A dialog's title, [`text::TITLE`].
pub fn title(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(text::TITLE.px())
        .line_height(text::TITLE.line_px())
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}

/// What a dialog says under its title: body text, muted, its lines a
/// little apart to read.
pub fn body(copy: impl Into<SharedString>, style: &Style) -> Div {
    div()
        .text_size(text::BODY.px())
        .line_height(relative(1.45))
        .text_color(style.muted)
        .font_weight(FontWeight::NORMAL)
        .child(copy.into())
}

/// The row of a dialog's buttons, at its end; they wrap onto more rows in
/// a narrow window.
pub fn footer() -> Div {
    div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(space::S))
}

/// A tick box, ticked or not: an outline, or the accent with a tick.
pub fn tick_box(on: bool, style: &Style) -> Div {
    div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(if on { style.accent } else { style.control_edge })
        .when(on, |tick| {
            tick.bg(style.accent)
                .child(icon("object-select", 14.).text_color(style.on_accent))
        })
}

/// A sheet's handle, a short bar centred at its top.
pub fn sheet_handle(style: &Style) -> Div {
    div()
        .debug_selector(|| "sheet-handle".into())
        .absolute()
        .top(px(6.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(36.))
                .h(px(4.))
                .rounded(px(radius::PILL))
                .bg(style.control_edge),
        )
}

/// A sheet's own colour, painted up to the window's visible foot, even
/// while it travels below it, with a shadow over its top edge only. Its
/// top corners are [`radius::SHEET`], its bottom ones `bottom_radius` (the
/// window's, when it floats).
///
/// Workaround: painted rather than given as the sheet's background, as a
/// full box shadow darkened the clear pixels outside the window's bottom
/// corners, even with the window clipping its content to its rectangle. It
/// can go once Skaero clips shadows to the window surface's rounded corners.
pub fn sheet_backing(bottom_radius: f32, colour: skaero::Hsla, shadow: BoxShadow) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |sheet, _, window, _| {
            let shown = window.content_mask().bounds;
            let visible = sheet.intersect(&shown);
            if visible.is_empty() {
                return;
            }
            let corners = Corners {
                top_left: px(radius::SHEET),
                top_right: px(radius::SHEET),
                bottom_left: px(bottom_radius),
                bottom_right: px(bottom_radius),
            };
            // Only the upper lip casts a shadow: it stops before the
            // window's lower corners, on the first and last frames of a
            // slide too.
            let shadow_end =
                (sheet.top() + px(radius::SHEET)).min(shown.bottom() - px(bottom_radius));
            let shadow_mask =
                skaero::Bounds::from_corners(shown.origin, point(shown.right(), shadow_end));
            if !shadow_mask.is_empty() {
                window.with_content_mask(Some(ContentMask::new(shadow_mask)), |window| {
                    window.paint_shadows(sheet, corners, std::slice::from_ref(&shadow));
                });
            }
            let mut backing = skaero::fill(visible, colour);
            backing.corner_radii = corners;
            window.paint_quad(backing);
        },
    )
    .absolute()
    .inset_0()
}

/// Centres `child` in the parent's box (a `relative` or absolute one),
/// on whole device pixels: a dialog's thin outline stays sharp top and
/// bottom as well as at the sides, where centred by flex it could land
/// half a pixel down and spread over two rows.
///
/// It's placed in the same frame its child is laid out, when the child's
/// size is known, so the child is never drawn off centre first (as one
/// placed by a size measured the frame before would be).
pub fn centred(child: impl IntoElement) -> Centred {
    Centred {
        child: child.into_any_element(),
    }
}

/// See [`centred`].
pub struct Centred {
    child: AnyElement,
}

impl Element for Centred {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        // The parent's whole box; the child at its start, moved in prepaint,
        // at its own size (not stretched to the box's height).
        let mut style = skaero::Style {
            position: Position::Absolute,
            display: Display::Flex,
            align_items: Some(skaero::AlignItems::FlexStart),
            ..skaero::Style::default()
        };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let laid_out = window.layout_bounds(*child);
        let scale = window.scale_factor();
        let snap = |points: Pixels| px((f32::from(points) * scale).round() / scale);
        let free = bounds.size - laid_out.size;
        let at = point(
            bounds.origin.x + snap((free.width / 2.).max(px(0.))),
            bounds.origin.y + snap((free.height / 2.).max(px(0.))),
        );
        window.with_element_offset(at - laid_out.origin, |window| {
            self.child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

impl IntoElement for Centred {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// What a dialog keeps between frames: the focus it takes, and whether it
/// has taken it yet.
struct Kept {
    focus: FocusHandle,
    focused: bool,
}

/// A dialog: a card over the dimmed window, or a sheet at phone width,
/// holding what's given it ([`ParentElement`]) in a column. Style it as any
/// element to change its card ([`Styled`]): its width, room inside.
///
/// It takes the keyboard focus when it opens, unless something in it has
/// it already (a field the app focused). Escape, or a press on the scrim,
/// calls [`Dialog::on_close`]; Enter, while the dialog itself has the focus
/// (not a field or button in it), calls [`Dialog::on_enter`].
///
/// Tab and Shift+Tab move between the controls inside it, going round from
/// the last to the first, never to the page behind.
///
/// Screen readers hear a modal dialog called by its [`Dialog::label`]
/// (its title), with its [`Dialog::description`].
///
/// Its element id is `id`, and its card's debug selector too; the scrim's
/// is `{id}-scrim`. It keeps its focus and place between frames under
/// `id`, which must be unique in the window.
#[derive(IntoElement)]
pub struct Dialog {
    id: SharedString,
    label: Option<SharedString>,
    description: Option<SharedString>,
    alert: bool,
    refinement: StyleRefinement,
    children: Vec<AnyElement>,
    phase: Phase,
    sheet: bool,
    frosted: bool,
    palette: Option<Style>,
    on_close: Option<Handler>,
    on_enter: Option<Handler>,
}

impl Dialog {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Dialog {
            id: id.into(),
            label: None,
            description: None,
            alert: false,
            refinement: StyleRefinement::default(),
            children: Vec::new(),
            phase: Phase::SHOWN,
            sheet: false,
            frosted: false,
            palette: None,
            on_close: None,
            on_enter: None,
        }
    }

    /// How far through opening or closing it is: it and the scrim fade, the
    /// card rising as it comes (a sheet rises from the foot), taking no
    /// presses as it goes. Fully open without.
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// A sheet across the window's width, rising from its foot: at phone
    /// width.
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = sheet;
        self
    }

    /// Frosted glass tinted with the page's colour ([`Style::main`]): for a
    /// dialog over art, whose colour should come through. Its contents take
    /// the glass palette ([`Style::on_glass`]) by themselves. Otherwise a
    /// dialog is the page's own dark colour.
    pub fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// What Escape and a press on the scrim do: the app closes it.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// What Enter does while the dialog itself has the focus.
    pub fn on_enter(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_enter = Some(Rc::new(handler));
        self
    }

    /// What screen readers call it: its title.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What screen readers read after its title: what it says.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Heard as an alert dialog, a question to answer.
    pub(crate) fn alert(mut self, alert: bool) -> Self {
        self.alert = alert;
        self
    }
}

/// Moves the keyboard focus to the next control (or, `back`, the one
/// before) inside the dialog whose focus is `own`, going round past its
/// ends. The window's tab order runs through the page behind too; the
/// steps out there are skipped. With no control inside, the dialog keeps
/// the focus itself.
///
/// Workaround: Skaero's tab order is the window's alone, so a dialog walks
/// it to keep the focus inside. It can go once the core can confine the
/// tab order to an element (a modal tab group).
pub(crate) fn cycle_focus(own: &FocusHandle, back: bool, window: &mut Window, cx: &mut App) {
    // More steps than a window has tab stops, so the search always ends.
    const MOST_STEPS: usize = 512;
    for _ in 0..MOST_STEPS {
        if back {
            window.focus_prev();
        } else {
            window.focus_next();
        }
        if own.contains_focused(window, cx) && !own.is_focused(window) {
            return;
        }
        if own.is_focused(window) {
            // The window has no tab stops at all.
            break;
        }
    }
    window.focus(own);
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Dialog {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.refinement
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = match self.palette {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        // Frosted, over art: the glass palette, its fills washes that let
        // the blur show through.
        let style = if self.frosted {
            style.over_art().on_glass()
        } else {
            style
        };
        let phase = self.phase;
        let floating = crate::window::floating(window);
        let kept = window.use_keyed_state(self.id.clone(), cx, |_, cx| Kept {
            focus: cx.focus_handle(),
            focused: false,
        });
        let (focus, focused) = {
            let kept = kept.read(cx);
            (kept.focus.clone(), kept.focused)
        };
        // It takes the focus once, as it opens, so Escape and Enter come to
        // it; after this frame, so a field the app focused as it opened is
        // seen to be inside it and keeps it.
        if !focused && !phase.leaving {
            kept.update(cx, |kept, _| kept.focused = true);
            let focus = focus.clone();
            window.defer(cx, move |window, cx| {
                if !focus.contains_focused(window, cx) {
                    window.focus(&focus);
                }
            });
        }

        let viewport = window.viewport_size();
        let inset = window.client_inset().map_or(0., f32::from);
        let (width, height) = (
            f32::from(viewport.width) - 2. * inset,
            f32::from(viewport.height) - 2. * inset,
        );
        let window_radius = if floating {
            f32::from(size::WINDOW_RADIUS)
        } else {
            0.
        };
        let id = self.id.clone();
        let mut card = div()
            .id(self.id.clone())
            .debug_selector(move || id.to_string())
            .role(if self.alert {
                skaero::Role::AlertDialog
            } else {
                skaero::Role::Dialog
            })
            .aria_modal(true)
            .when_some(self.label.clone(), |card, label| card.aria_label(label))
            .when_some(self.description.clone(), |card, description| {
                card.aria_description(description)
            })
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .gap(px(space::L))
            .p(px(PADDING))
            .text_color(style.text)
            .max_w(px(width - 2. * MARGIN));
        card = if self.sheet {
            // A sheet has no outline: across the window's width, in the
            // window's own colour, lifted off the page dimmed behind it by a
            // soft shadow, with a handle on top.
            card.w(px(width))
                .max_w(px(width))
                .max_h(px(height - SHEET_GAP))
                .pt(px(PADDING + 8.))
                .rounded_t(px(radius::SHEET))
                .rounded_b(px(window_radius))
                .child(sheet_backing(window_radius, style.main, sheet_shadow(&style)))
                .child(sheet_handle(&style))
        } else {
            let card = card
                .w(px(WIDTH))
                .max_h(px(height - 2. * MARGIN))
                .rounded(px(radius::SURFACE))
                .shadow(vec![shadow(&style)]);
            if self.frosted {
                card.glass(style.main)
            } else {
                // The page's own dark colour, so the cards and rows in it
                // sit lighter, as on the page.
                card.bg(style.main).border_1().border_color(style.edge)
            }
        };
        card.style().refine(&self.refinement);
        let (on_close, on_enter) = (self.on_close.clone(), self.on_enter);
        let own = focus;
        let card = keep_presses(card)
            .on_key_down(move |event, window, cx| match event.keystroke.key.as_str() {
                "tab" if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt => {
                    cx.stop_propagation();
                    cycle_focus(&own, event.keystroke.modifiers.shift, window, cx);
                }
                "escape" => {
                    if let Some(close) = &on_close {
                        cx.stop_propagation();
                        close(window, cx);
                    }
                }
                "enter" if own.is_focused(window) => {
                    if let Some(enter) = &on_enter {
                        cx.stop_propagation();
                        enter(window, cx);
                    }
                }
                _ => {}
            })
            .children(self.children);

        let mut scrim = Scrim::new(format!("{}-scrim", self.id)).floating(floating);
        if let Some(close) = self.on_close {
            scrim = scrim.on_press(move |window, cx| close(window, cx));
        }
        if self.sheet {
            // The scrim fades; the sheet rises from below the foot as it
            // comes, slowing into place, and sinks as it goes, starting
            // gently and speeding away.
            let eased = phase.opacity();
            let sunk = if phase.leaving {
                let t = 1. - phase.t;
                t * t
            } else {
                1. - eased
            };
            let card = card.top(px(sunk * (height - SHEET_GAP)));
            motion::layer(
                scrim
                    .opacity(eased)
                    .build(&style)
                    .flex()
                    .justify_center()
                    .items_end()
                    .child(card),
            )
            .inert(phase.leaving)
            .into_any_element()
        } else {
            phase
                .fading(
                    scrim.build(&style).child(centred(phase.rising(card))),
                )
                .into_any_element()
        }
    }
}

/// One of an alert's answers: a button in its footer.
#[derive(Clone, Debug)]
pub struct Response {
    /// What [`AlertDialog::on_response`] is told; the button's element id
    /// and debug selector too.
    pub id: SharedString,
    pub label: SharedString,
    /// Cancel is [`ButtonRole::Neutral`]; the action [`ButtonRole::Primary`],
    /// or [`ButtonRole::Destructive`] when it can't be taken back.
    pub role: ButtonRole,
    pub disabled: bool,
}

/// Something more an alert's action can do, ticked or not: a tick box under
/// what it says.
#[derive(Clone, Debug)]
pub struct Choice {
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub on: bool,
}

/// A question before something happens, as libadwaita's `AdwAlertDialog`:
/// a heading, what it means, maybe a [`Choice`], and its answers as
/// buttons in a footer, Cancel first and the action last.
///
/// ```ignore
/// AlertDialog::new("confirm", "Uninstall Celeste?")
///     .body("Its saves stay.")
///     .response("cancel", "Cancel", ButtonRole::Neutral)
///     .response("uninstall", "Uninstall", ButtonRole::Destructive)
///     .default_response("uninstall")
///     .on_response(|id, window, cx| ...)
///     .on_close(|window, cx| ...)
/// ```
///
/// It closes, telling [`AlertDialog::on_close`], on Escape or a press on
/// the scrim; Enter answers with its [`AlertDialog::default_response`].
/// It's drawn on a [`Dialog`] called `id`; its tick box is `{id}-choice`.
#[derive(IntoElement)]
pub struct AlertDialog {
    id: SharedString,
    heading: SharedString,
    body: Option<SharedString>,
    choice: Option<Choice>,
    on_choice: Option<ToggleHandler>,
    extra: Option<AnyElement>,
    responses: Vec<Response>,
    default_response: Option<SharedString>,
    on_response: Option<ResponseHandler>,
    on_close: Option<Handler>,
    phase: Phase,
    sheet: bool,
    frosted: bool,
    touch: bool,
    palette: Option<Style>,
    ring: Option<Ring>,
}

impl AlertDialog {
    pub fn new(id: impl Into<SharedString>, heading: impl Into<SharedString>) -> Self {
        AlertDialog {
            id: id.into(),
            heading: heading.into(),
            body: None,
            choice: None,
            on_choice: None,
            extra: None,
            responses: Vec::new(),
            default_response: None,
            on_response: None,
            on_close: None,
            phase: Phase::SHOWN,
            sheet: false,
            frosted: false,
            touch: false,
            palette: None,
            ring: None,
        }
    }

    /// The window's focus ring, round its tick box and buttons while they
    /// have the keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What it means, under the heading.
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// A tick box under the body. It's the app's to keep: it's told of a
    /// press ([`AlertDialog::on_choice`]) and draws the alert again.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choice = Some(choice);
        self
    }

    /// What a press on the tick box does, with what it's to become.
    pub fn on_choice(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_choice = Some(Rc::new(handler));
        self
    }

    /// Something more under the body: a field to fill in.
    pub fn extra_child(mut self, child: impl IntoElement) -> Self {
        self.extra = Some(child.into_any_element());
        self
    }

    /// Adds an answer, after any earlier one.
    pub fn response(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        role: ButtonRole,
    ) -> Self {
        self.responses.push(Response {
            id: id.into(),
            label: label.into(),
            role,
            disabled: false,
        });
        self
    }

    /// Draws the answer `id` faded, taking no press, unless `enabled`.
    pub fn response_enabled(mut self, id: &str, enabled: bool) -> Self {
        for response in &mut self.responses {
            if response.id == id {
                response.disabled = !enabled;
            }
        }
        self
    }

    /// The answer Enter gives.
    pub fn default_response(mut self, id: impl Into<SharedString>) -> Self {
        self.default_response = Some(id.into());
        self
    }

    /// What an answer does, with its id. The app closes the alert.
    pub fn on_response(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_response = Some(Rc::new(handler));
        self
    }

    /// What Escape and a press on the scrim do: the app closes the alert.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// See [`Dialog::phase`].
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// See [`Dialog::sheet`].
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = sheet;
        self
    }

    /// See [`Dialog::frosted`].
    pub fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// Buttons sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }
}

impl RenderOnce for AlertDialog {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = self.ring.clone();
        let wrap = |element: Stateful<Div>, id: SharedString, radius: f32, cx: &App| match &ring {
            Some(ring) => ring.control(element, id.into(), radius, cx),
            None => element,
        };
        let style = match self.palette {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        // Frosted, over art: its tick box and buttons in the glass palette.
        let style = if self.frosted {
            style.over_art().on_glass()
        } else {
            style
        };
        let heading = div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(title(self.heading.clone()))
            .children(self.body.clone().map(|copy| body(copy, &style)));
        let choice = self.choice.map(|choice| {
            let on = choice.on;
            let id = SharedString::from(format!("{}-choice", self.id));
            let selector = id.clone();
            let on_choice = self.on_choice.clone();
            let checkbox = div()
                .id(id.clone())
                .debug_selector(move || selector.to_string())
                .tab_index(0)
                .role(skaero::Role::CheckBox)
                .aria_label(choice.label.clone())
                .aria_toggled(if on {
                    skaero::Toggled::True
                } else {
                    skaero::Toggled::False
                })
                .when_some(choice.detail.clone(), |row, detail| {
                    row.aria_description(detail)
                })
                .flex()
                .items_start()
                .gap(px(space::M))
                .text_size(text::BODY.px())
                .when_some(on_choice, |row, on_choice| {
                    row.on_click(move |_, window, cx| on_choice(&!on, window, cx))
                })
                .child(tick_box(on, &style).mt(px(1.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(choice.label)
                        .children(choice.detail.map(|detail| {
                            div()
                                .text_size(text::SECONDARY.px())
                                .text_color(style.muted)
                                .font_weight(FontWeight::NORMAL)
                                .child(detail)
                        })),
                );
            wrap(checkbox, id, radius::CONTROL, cx)
        });
        let on_response = self.on_response;
        let buttons: Vec<_> = self
            .responses
            .into_iter()
            .map(|response| {
                let id = response.id.clone();
                let label = response.label.clone();
                let on_response = on_response.clone();
                let selector = id.clone();
                let button = Button::new(id.clone())
                    .role(response.role)
                    .size(ButtonSize::Large)
                    .touch(self.touch)
                    .label(label)
                    .disabled(response.disabled)
                    .on_click(move |_, window, cx| {
                        if let Some(on_response) = &on_response {
                            on_response(&id, window, cx);
                        }
                    })
                    .build(&style)
                    .debug_selector(move || selector.to_string());
                wrap(button, response.id, radius::PILL, cx)
            })
            .collect();
        let mut dialog = Dialog::new(self.id)
            .alert(true)
            .label(self.heading)
            .when_some(self.body, |dialog, body| dialog.description(body))
            .phase(self.phase)
            .sheet(self.sheet)
            .frosted(self.frosted)
            .palette(&style)
            .gap(px(space::XL))
            .child(heading)
            .children(choice)
            .children(self.extra)
            .child(footer().children(buttons));
        if let Some(close) = self.on_close {
            dialog = dialog.on_close(move |window, cx| close(window, cx));
        }
        if let (Some(default), Some(on_response)) = (self.default_response, on_response) {
            dialog = dialog.on_enter(move |window, cx| on_response(&default, window, cx));
        }
        dialog
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaero::{Context, Render, TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Heard {
        responses: Vec<SharedString>,
        closes: usize,
        ticked: Option<bool>,
    }

    struct Asking {
        heard: Rc<RefCell<Heard>>,
    }

    impl Render for Asking {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (answer, close, tick) =
                (self.heard.clone(), self.heard.clone(), self.heard.clone());
            div()
                .size_full()
                .child(Button::new("behind").label("Behind"))
                .child(
                    AlertDialog::new("confirm", "Uninstall Celeste?")
                        .body("Its saves stay on this computer.")
                        .choice(Choice {
                            label: "Also remove its shader cache".into(),
                            detail: None,
                            on: false,
                        })
                        .on_choice(move |on, _, _| tick.borrow_mut().ticked = Some(*on))
                        .response("cancel", "Cancel", ButtonRole::Neutral)
                        .response("uninstall", "Uninstall", ButtonRole::Destructive)
                        .default_response("uninstall")
                        .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                        .on_close(move |_, _| close.borrow_mut().closes += 1),
                )
        }
    }

    fn open(cx: &mut TestAppContext) -> (Rc<RefCell<Heard>>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(false);
        });
        let heard = Rc::new(RefCell::new(Heard::default()));
        let (_, window) = cx.add_window_view(|_, _| Asking {
            heard: heard.clone(),
        });
        window.run_until_parked();
        (heard, window)
    }

    fn click(window: &mut VisualTestContext, at: skaero::Point<Pixels>) {
        window.simulate_click(at, skaero::Modifiers::default());
        window.run_until_parked();
    }

    #[skaero::test]
    fn escape_closes_it(cx: &mut TestAppContext) {
        let (heard, window) = open(cx);
        window.simulate_keystrokes("escape");
        window.run_until_parked();
        assert_eq!(heard.borrow().closes, 1);
        assert!(heard.borrow().responses.is_empty());
    }

    #[skaero::test]
    fn a_press_on_the_scrim_closes_it_and_one_on_the_card_doesnt(cx: &mut TestAppContext) {
        let (heard, window) = open(cx);
        let card = window.debug_bounds("confirm").unwrap();
        click(window, card.center());
        assert_eq!(heard.borrow().closes, 0, "a press on the card closed it");
        let scrim = window.debug_bounds("confirm-scrim").unwrap();
        click(window, scrim.origin + skaero::point(px(4.), px(4.)));
        assert_eq!(heard.borrow().closes, 1);
    }

    #[skaero::test]
    fn an_answer_is_told_by_its_id(cx: &mut TestAppContext) {
        let (heard, window) = open(cx);
        // Enter gives the default answer.
        window.simulate_keystrokes("enter");
        window.run_until_parked();
        assert_eq!(heard.borrow().responses, ["uninstall"]);
        let cancel = window.debug_bounds("cancel").unwrap();
        click(window, cancel.center());
        let uninstall = window.debug_bounds("uninstall").unwrap();
        click(window, uninstall.center());
        assert_eq!(heard.borrow().responses, ["uninstall", "cancel", "uninstall"]);
        // The tick box says what it's to become.
        let choice = window.debug_bounds("confirm-choice").unwrap();
        click(window, choice.center());
        assert_eq!(heard.borrow().ticked, Some(true));
    }

    #[skaero::test]
    fn screen_readers_hear_a_modal_alert(cx: &mut TestAppContext) {
        use crate::a11y_tests::find;
        use skaero::{Role, Toggled};
        let (_, window) = open(cx);
        let nodes = window.a11y_tree();
        let alert = find(&nodes, Role::AlertDialog, "Uninstall Celeste?");
        assert!(alert.is_modal());
        assert_eq!(
            alert.description(),
            Some("Its saves stay on this computer.")
        );
        let tick = find(&nodes, Role::CheckBox, "Also remove its shader cache");
        assert_eq!(tick.toggled(), Some(Toggled::False));
        find(&nodes, Role::Button, "Cancel");
        find(&nodes, Role::Button, "Uninstall");
    }

    #[skaero::test]
    fn tab_goes_round_the_alert_and_never_behind_it(cx: &mut TestAppContext) {
        use crate::a11y_tests::{focused, press};
        use skaero::Role;
        let (heard, window) = open(cx);
        // The alert has the focus as it opens.
        assert_eq!(
            focused(window),
            Some((Role::AlertDialog, "Uninstall Celeste?".into()))
        );
        let order = [
            (Role::CheckBox, "Also remove its shader cache"),
            (Role::Button, "Cancel"),
            (Role::Button, "Uninstall"),
            // Round to the first, past the button behind.
            (Role::CheckBox, "Also remove its shader cache"),
        ];
        for (role, label) in order {
            window.simulate_keystrokes("tab");
            assert_eq!(focused(window), Some((role, label.into())));
        }
        window.simulate_keystrokes("shift-tab");
        assert_eq!(focused(window), Some((Role::Button, "Uninstall".into())));
        window.simulate_keystrokes("shift-tab");
        window.simulate_keystrokes("shift-tab");
        // Space ticks the box.
        press(window, "space");
        assert_eq!(heard.borrow().ticked, Some(true));
        // Escape closes it from anywhere in it.
        window.simulate_keystrokes("escape");
        assert_eq!(heard.borrow().closes, 1);
    }
}
