//! Dialogs: [`Dialog`], the surface every dialog stands on, with a header bar
//! of its own for a form ("Cancel" and the action); [`AlertDialog`], a
//! question with its answers as buttons; and [`ShortcutsDialog`], an app's
//! keyboard shortcuts.
//!
//! A dialog is a card ([`radius::SURFACE`] corners, the page's own dark
//! colour, [`Style::main`], with the [`Style::edge`] outline) over the window
//! dimmed by a [`Scrim`], centred on whole device pixels. At a phone's width
//! ([`crate::navigation::breakpoints`]) it's a bottom sheet instead, rising
//! from the window's foot across its width; an alert stays in the middle, its
//! answers stacked. Escape or a press on the scrim closes it
//! ([`Dialog::on_close`]).
//!
//! It's solid, as everything that floats is. [`content_palette`] is the
//! palette for what an app puts in one.
//!
//! A dialog keeps no state of the app's: the app says what it shows, and
//! is told what was answered. To fade it out after it's closed, the app
//! keeps what it showed in a [`crate::motion::Presence`] and gives the
//! dialog its [`Phase`]; with reduced motion it comes and goes at once.
//!
//! The pieces a dialog is made of ([`panel`], [`title`], [`body`],
//! [`footer`], [`tick_box`], [`centred`], [`sheet_backing`]) are here too,
//! for an app that lays one out itself.
//!
//! Screen readers hear a modal dialog (an alert dialog for [`AlertDialog`])
//! called by its title, with its description. The keyboard stays inside while
//! it's open: Tab and Shift+Tab go round its controls, Escape closes it and
//! Enter gives its default answer.

mod alert;
pub(crate) mod sheet;
mod shortcuts;
#[cfg(test)]
mod tests;

pub use alert::{AlertDialog, Choice, ComparedFile, Response, ResponseAppearance};
pub use shortcuts::{ShortcutsDialog, ShortcutsItem, ShortcutsSection};

use crate::button::{Button, ButtonSize};
use crate::collections::{ScrollBar, ScrolledWindow};
use crate::focus::Ring;
use crate::motion::{self, Glide, Phase};
use crate::navigation::breakpoints;
use crate::scrim::{Scrim, keep_presses};
use crate::style::{Style, radius, size, space, text};
use crate::window::{self, Look, close_button};
use self::sheet::SheetSwipe;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Display, Div, Element,
    ElementId, Float, FocusHandle, FontWeight, GlobalElementId, LayoutId, Pixels, Position,
    ScrollHandle, SharedString, Size, StyleRefinement, Window, canvas, div, point, px, relative,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The key context round a dialog's card: keys an app binds in it act
/// anywhere in the dialog.
pub const DIALOG_CONTEXT: &str = "DialogCard";

/// An alert's width, and a dialog's unless it's given one, in points.
pub const WIDTH: f32 = 420.;
/// The room inside a dialog's edge, in points: Jellyfiche's, on the spacing
/// scale ([`space::XL`]).
pub const PADDING: f32 = space::XL;
/// How far a dialog keeps from the window's edges.
pub const MARGIN: f32 = space::M;
/// How far a sheet stops short of the window's top.
pub const SHEET_GAP: f32 = 64.;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A dialog's card: a step above the page ([`Style::surface`]), its
/// outline, the rounded corners, and room inside, its children in a column.
/// Cards and rows inside sit lighter on it. Give it its [`shadow`] where it
/// floats; for a sheet, see [`Dialog::sheet`].
pub fn panel(style: &Style) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::L))
        .p(px(PADDING))
        .bg(style.surface)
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
        color: skaera::black().opacity(if style.light { 0.18 } else { 0.6 }),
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

/// How far a sheet has risen `t` (0 to 1) through its coming: quick away, and
/// settling gently into place, never past it.
fn sheet_rise(t: f32) -> f32 {
    if t >= 1. {
        return 1.;
    }
    /// Its speed is by its whole time.
    const SPRING: skaera::Spring = skaera::Spring::settle(4.8);
    let t = t.max(0.);
    let (left, _) = SPRING.after(1., 0., t);
    // The spring alone never quite arrives: cut off here, a tall sheet jumped
    // its last 20 points. This leaves its start be and brings it to rest.
    1. - left * (1. - t.powi(3)).powi(2)
}

/// A sheet's own coming and going, kept from frame to frame.
#[derive(Clone, Copy, Default)]
enum Rise {
    #[default]
    Gone,
    /// Rising since then.
    Coming(std::time::Instant),
    Up,
    /// Going, from that far down, that far through its dialog's phase.
    Going { sunk: f32, from: f32 },
}

impl Rise {
    /// How far down it is (0 up, 1 gone), its dialog being at `phase`, and
    /// whether it's still coming. `swiped`, a swipe had it moving already.
    fn sample(&mut self, phase: Phase, swiped: bool) -> (f32, bool) {
        let coming = |since| 1. - sheet_rise(motion::elapsed(since).as_secs_f32() / motion::SHEET);
        if phase.leaving {
            if !matches!(self, Rise::Going { .. }) {
                let sunk = match *self {
                    Rise::Coming(since) => coming(since),
                    _ => 0.,
                };
                *self = Rise::Going { sunk, from: 1. - phase.t };
            }
            let Rise::Going { sunk, from } = *self else {
                return (1., false);
            };
            let t = ((1. - phase.t - from) / (1. - from).max(0.001)).clamp(0., 1.);
            let gone = if swiped { t } else { t * t };
            return (sunk + (1. - sunk) * gone, false);
        }
        if matches!(self, Rise::Gone | Rise::Going { .. }) {
            // There at once with animations off, or drawn first when it's up.
            *self = if phase.t < 1. {
                Rise::Coming(motion::now())
            } else {
                Rise::Up
            };
        }
        match *self {
            Rise::Coming(since) => {
                let sunk = coming(since);
                if sunk <= 0. {
                    *self = Rise::Up;
                }
                (sunk, sunk > 0.)
            }
            _ => (0., false),
        }
    }
}

/// A sheet's own colour, painted up to the window's visible foot, even
/// while it travels below it, with a shadow over its top edge only. Its
/// top corners are [`radius::SHEET`], its bottom ones `bottom_radius` (the
/// window's, when it floats).
///
/// Workaround: painted rather than given as the sheet's background, as a
/// full box shadow darkened the clear pixels outside the window's bottom
/// corners, even with the window clipping its content to its rectangle. It
/// can go once Skaera clips shadows to the window surface's rounded corners.
pub fn sheet_backing(
    bottom_radius: f32,
    colour: skaera::Hsla,
    shadow: BoxShadow,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |sheet, _, window, _| {
            let shown = window.content_mask().bounds;
            // Down to the window's foot always: rising past its place on the
            // spring, the sheet's own foot lifts off it, and what's behind
            // showed under it.
            let sheet = skaera::Bounds::from_corners(
                sheet.origin,
                point(sheet.right(), sheet.bottom().max(shown.bottom())),
            );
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
                skaera::Bounds::from_corners(shown.origin, point(shown.right(), shadow_end));
            if !shadow_mask.is_empty() {
                window.with_content_mask(Some(ContentMask::new(shadow_mask)), |window| {
                    window.paint_shadows(sheet, corners, std::slice::from_ref(&shadow));
                });
            }
            let mut backing = skaera::fill(visible, colour);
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

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        // The parent's whole box; the child at its start, moved in prepaint,
        // at its own size (not stretched to the box's height).
        let mut style = skaera::Style {
            position: Position::Absolute,
            display: Display::Flex,
            align_items: Some(skaera::AlignItems::FlexStart),
            ..skaera::Style::default()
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

/// The palette for what goes in a dialog or popover opened over a page drawn
/// in `style`: the raised one ([`Style::raised`]).
pub fn content_palette(style: &Style) -> Style {
    style.raised()
}

/// Whether a dialog in `window` is a bottom sheet: at a phone's width
/// ([`breakpoints::Layout::Phone`]).
pub fn is_sheet(window: &Window) -> bool {
    breakpoints::Layout::of(breakpoints::available_width(window)) == breakpoints::Layout::Phone
}

/// What a dialog keeps between frames: the focus it takes, whether it has
/// taken it yet, and how far down it is.
struct Kept {
    focus: FocusHandle,
    focused: bool,
    /// Where content too tall for the window has scrolled to.
    scroll: ScrollHandle,
    bar: ScrollBar,
    /// How far down a swipe has it, as a sheet.
    swipe: SheetSwipe,
    /// How far it has come or gone, as a sheet.
    rise: Rc<Cell<Rise>>,
    /// How tall it is, as a sheet.
    tall: Rc<Cell<f32>>,
    /// Where it is, as a card.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// How large the one it took the place of was, and how much of the difference is left.
    grows: Rc<Cell<Option<(Size<Pixels>, Glide)>>>,
}

/// The dialog last drawn, how large it is, and whether it's a sheet.
type LastDialog = Rc<RefCell<Option<(SharedString, Size<Pixels>, bool)>>>;

/// The shape a card at `place` has with `left` of the way still to go from the size it `was`,
/// about its middle, by whole pixels.
fn between(was: Size<Pixels>, place: Bounds<Pixels>, left: f32, scale: f32) -> Bounds<Pixels> {
    let whole = |distance: Pixels| crate::pixels::whole_at(distance, scale);
    let by = point(
        whole((place.size.width - was.width) * left / 2.),
        whole((place.size.height - was.height) * left / 2.),
    );
    Bounds::from_corners(place.origin + by, place.bottom_right() - by)
}

/// The action in a form dialog's header: its label, how it looks, and
/// whether it can be taken yet.
struct Action {
    id: SharedString,
    label: SharedString,
    appearance: ResponseAppearance,
    enabled: bool,
    busy: bool,
}

/// A dialog: a card over the dimmed window, or a bottom sheet at a phone's
/// width, holding what's given it ([`ParentElement`]) in a column. Style it
/// as any element to change its card ([`Styled`]): its width, room inside.
///
/// Given a [`Dialog::title`], it has a header bar: the title in the middle,
/// and at its ends a form's Cancel ([`Dialog::cancel`]) and action
/// ([`Dialog::action`]), or a close button ([`Dialog::close_button`]), or what
/// the app puts there ([`Dialog::header_start`], [`Dialog::header_end`]). The
/// header moves the window as a header bar does. Its content goes under the
/// header, with room round it.
///
/// ```ignore
/// Dialog::new("rename")
///     .title("Rename file")
///     .cancel("Cancel")
///     .action("rename", "Rename", ResponseAppearance::Suggested)
///     .action_enabled(name_is_free)
///     .on_action(|window, cx| ...)
///     .on_close(|window, cx| ...)
///     .child(Entry::new("name", field.clone()))
/// ```
///
/// It takes the keyboard focus when it opens ([`Dialog::initial_focus`]
/// where the app says), unless something in it has it already (a field the
/// app focused). Escape, a press on the scrim or Cancel calls
/// [`Dialog::on_close`]; Enter, while the dialog itself has the focus or a
/// field in it that passes Enter on ([`crate::TextInput::pass_enter_and_escape`])
/// does, calls [`Dialog::on_enter`], or the action.
///
/// Tab and Shift+Tab move between the controls inside it, going round from
/// the last to the first, and the arrows to the nearest one that way,
/// never to the page behind.
///
/// Screen readers hear a modal dialog called by its [`Dialog::label`]
/// (its title), with its [`Dialog::description`].
///
/// Its element id is `id`, and its card's debug selector too; the scrim's
/// is `{id}-scrim`, the header's `{id}-header`, Cancel's `{id}-cancel`, the
/// close button's `{id}-close`, and the action's its own id. It keeps its
/// focus and place between frames under `id`, which must be unique in the
/// window.
#[derive(IntoElement)]
pub struct Dialog {
    id: SharedString,
    label: Option<SharedString>,
    description: Option<SharedString>,
    title: Option<SharedString>,
    header_start: Vec<AnyElement>,
    header_end: Vec<AnyElement>,
    cancel: Option<SharedString>,
    action: Option<Action>,
    on_action: Option<Handler>,
    close_button: bool,
    flush: bool,
    full_window: bool,
    media: bool,
    alert: bool,
    refinement: StyleRefinement,
    children: Vec<AnyElement>,
    phase: Phase,
    sheet: Option<bool>,
    content_width: Option<f32>,
    content_height: Option<f32>,
    initial_focus: Option<FocusHandle>,
    /// Cancel's own focus, where the keyboard starts on it and no ring keeps one.
    cancel_focus: Option<FocusHandle>,
    touch: bool,
    palette: Option<Style>,
    ring: Option<Ring>,
    on_close: Option<Handler>,
    on_enter: Option<Handler>,
}

impl Dialog {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Dialog {
            id: id.into(),
            label: None,
            description: None,
            title: None,
            header_start: Vec::new(),
            header_end: Vec::new(),
            cancel: None,
            action: None,
            on_action: None,
            close_button: false,
            flush: false,
            full_window: false,
            media: false,
            alert: false,
            refinement: StyleRefinement::default(),
            children: Vec::new(),
            phase: Phase::SHOWN,
            sheet: None,
            content_width: None,
            content_height: None,
            initial_focus: None,
            cancel_focus: None,
            touch: false,
            palette: None,
            ring: None,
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

    /// A bottom sheet across the window's width, rising from its foot, or
    /// (false) a card in the middle, whatever the window's width. Without
    /// it, it's a sheet at a phone's width ([`is_sheet`]).
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = Some(sheet);
        self
    }

    /// How wide its content wants to be; never wider than the window has room
    /// for. [`WIDTH`] without.
    pub fn content_width(mut self, width: f32) -> Self {
        self.content_width = Some(width);
        self
    }

    /// How tall it wants to be, header and all; never taller than the window
    /// has room for. As tall as its content without.
    pub fn content_height(mut self, height: f32) -> Self {
        self.content_height = Some(height);
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The window's focus ring, round the header's buttons while they have
    /// the keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// Sized for a touchscreen: a taller header, buttons a finger can take.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// A header bar with `title` in its middle; it's what screen readers
    /// call the dialog too, unless it has a [`Dialog::label`].
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Adds `child` to the header's start, after Cancel and any earlier one.
    pub fn header_start(mut self, child: impl IntoElement) -> Self {
        self.header_start.push(child.into_any_element());
        self
    }

    /// Adds `child` to the header's end, before the action or close button.
    pub fn header_end(mut self, child: impl IntoElement) -> Self {
        self.header_end.push(child.into_any_element());
        self
    }

    /// A form's Cancel at the header's start, labelled `label`: it calls
    /// [`Dialog::on_close`], as Escape does.
    pub fn cancel(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel = Some(label.into());
        self
    }

    /// A form's action at the header's end: `label` ("Rename"), drawn as
    /// `appearance` says (suggested, the accent; destructive, tinted red).
    /// A press, or Enter while the dialog has the focus, calls
    /// [`Dialog::on_action`]. A destructive one is never Enter's, and the
    /// keyboard starts on Cancel.
    pub fn action(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        appearance: ResponseAppearance,
    ) -> Self {
        self.action = Some(Action {
            id: id.into(),
            label: label.into(),
            appearance,
            enabled: true,
            busy: false,
        });
        self
    }

    /// Whether the action can be taken yet: faded and taking nothing until
    /// it can (a name that's taken).
    pub fn action_enabled(mut self, enabled: bool) -> Self {
        if let Some(action) = &mut self.action {
            action.enabled = enabled;
        }
        self
    }

    /// The action under way: a spinner beside its label, taking nothing.
    pub fn action_busy(mut self, busy: bool) -> Self {
        if let Some(action) = &mut self.action {
            action.busy = busy;
        }
        self
    }

    /// What the action does. The app closes the dialog when it's done.
    pub fn on_action(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// A close button (×) at the header's end, unless it's a form: it calls
    /// [`Dialog::on_close`]. A sheet has none: it's swiped down.
    pub fn close_button(mut self, shown: bool) -> Self {
        self.close_button = shown;
        self
    }

    /// Fill the client area, keeping the modal focus scope and header on phones too.
    pub fn full_window(mut self) -> Self {
        self.full_window = true;
        self.flush = true;
        self
    }

    /// A full-window viewer. The picture handles its own growth, so only the
    /// black backing fades and the window frame stays still.
    pub fn media_viewer(mut self) -> Self {
        self.media = true;
        self.full_window()
    }

    /// Its content under the header runs to the card's edges, with no room
    /// round it: for content that scrolls edge to edge and keeps its own.
    pub fn flush(mut self, flush: bool) -> Self {
        self.flush = flush;
        self
    }

    /// What to focus as it opens, in place of the dialog itself: a field, or
    /// an alert's Cancel.
    pub fn initial_focus(mut self, focus: &FocusHandle) -> Self {
        self.initial_focus = Some(focus.clone());
        self
    }

    /// What Escape, a press on the scrim, Cancel and the close button do:
    /// the app closes it.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// What Enter does while the dialog itself has the focus; the action,
    /// without.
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

    /// The header bar: Cancel and what's at the start, the title in the
    /// middle, what's at the end and the action or close button, over a
    /// band that moves the window. One with no title still has it for its buttons.
    fn header(&mut self, style: &Style, cx: &App) -> Option<Div> {
        let buttons = self.cancel.is_some()
            || self.action.is_some()
            || !self.header_start.is_empty()
            || !self.header_end.is_empty();
        let title = match self.title.clone() {
            Some(title) => title,
            None if buttons => SharedString::default(),
            None => return None,
        };
        let id = self.id.clone();
        let ring = self.ring.clone();
        let touch = self.touch;
        let wrap = |element: skaera::Stateful<Div>, id: SharedString, cx: &App| match &ring {
            Some(ring) => ring.control(element, id.into(), radius::BUTTON, cx),
            None => element,
        };
        let mut start: Vec<AnyElement> = Vec::new();
        if let Some(label) = self.cancel.take() {
            let cancel_id = SharedString::from(format!("{id}-cancel"));
            let selector = cancel_id.clone();
            let close = self.on_close.clone();
            let cancel = Button::new(cancel_id.clone())
                .flat()
                .size(ButtonSize::Small)
                .touch(touch)
                .label(label)
                .on_click(move |_, window, cx| {
                    if let Some(close) = &close {
                        close(window, cx);
                    }
                })
                .build(style)
                .debug_selector(move || selector.to_string());
            let cancel = match self.cancel_focus.take() {
                Some(focus) => cancel.track_focus(&focus),
                None => cancel,
            };
            start.push(wrap(cancel, cancel_id, cx).into_any_element());
        }
        start.append(&mut self.header_start);
        let mut end: Vec<AnyElement> = std::mem::take(&mut self.header_end);
        if let Some(action) = self.action.take() {
            let on_action = self.on_action.clone();
            let selector = action.id.clone();
            let button = Button::new(action.id.clone())
                .role(action.appearance.role())
                .size(ButtonSize::Small)
                .touch(touch)
                .label(action.label)
                .busy(action.busy)
                .disabled(!action.enabled || action.busy)
                .on_click(move |_, window, cx| {
                    if let Some(on_action) = &on_action {
                        on_action(window, cx);
                    }
                })
                .build(style)
                .debug_selector(move || selector.to_string());
            end.push(wrap(button, action.id, cx).into_any_element());
        }
        if self.close_button {
            let close_id = SharedString::from(format!("{id}-close"));
            let selector = close_id.clone();
            let close = self.on_close.clone();
            let button = close_button(
                close_id,
                Look {
                    touch,
                    lit: true,
                    still: false,
                },
                style,
            )
            .debug_selector(move || selector.to_string())
            .on_click(move |_, window, cx| {
                if let Some(close) = &close {
                    close(window, cx);
                }
            });
            // Never focused (`window::round_button`): no ring.
            end.push(button.into_any_element());
        }
        let side = |children: Vec<AnyElement>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S))
                .children(children)
        };
        let header_id = SharedString::from(format!("{id}-header"));
        let selector = header_id.clone();
        Some(
            div()
                .debug_selector(move || selector.to_string())
                .relative()
                .flex_none()
                .h(px(size::header_height(touch)))
                .px(px(space::S + 2.))
                .flex()
                .items_center()
                .gap(px(space::S))
                // Under the header's controls, so they keep their presses,
                // and a drag from anywhere on it moves the window.
                .child(window::drag_area(header_id))
                .child(side(start))
                .child(
                    div()
                        .flex_none()
                        .max_w(relative(0.6))
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(text::BODY.px())
                        .line_height(text::BODY.line_px())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(side(end).justify_end()),
        )
    }
}

/// Whether the keyboard is in a text field: every field's key context is
/// on the stack while it has it.
fn in_field(window: &Window) -> bool {
    window
        .context_stack()
        .iter()
        .any(|context| context.contains(crate::text_input::TEXT_INPUT_CONTEXT))
}

/// Moves the keyboard focus to the next control (or, `back`, the one
/// before) inside the dialog whose focus is `own`, going round past its
/// ends. The window's tab order runs through the page behind too; the
/// steps out there are skipped. With no control inside, the dialog keeps
/// the focus itself.
///
/// Workaround: Skaera's tab order is the window's alone, so a dialog walks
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

/// An arrow among an alert's answers, round to the first after the last; with
/// only one, it stops there.
fn arrow_focus(
    own: &FocusHandle,
    event: &skaera::KeyDownEvent,
    back: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let before = window.focused(cx);
    cycle_focus(own, back, window, cx);
    if !event.is_held
        && before == window.focused(cx)
        && let Some(direction) = skaera::FocusDirection::from_key(&event.keystroke.key)
    {
        window.stop_focus(direction);
    }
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
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = match self.palette.take() {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        let style = content_palette(&style);
        let phase = self.phase;
        let sheet = !self.full_window && self.sheet.unwrap_or_else(|| is_sheet(window));
        let floating = window::floating(window);
        let kept = window.use_keyed_state(self.id.clone(), cx, |_, cx| Kept {
            focus: cx.focus_handle(),
            focused: false,
            scroll: ScrollHandle::new(),
            bar: ScrollBar::default(),
            swipe: SheetSwipe::default(),
            rise: Rc::default(),
            tall: Rc::default(),
            place: Rc::default(),
            grows: Rc::default(),
        });
        let swipe = kept.read(cx).swipe.clone();
        let rise = kept.read(cx).rise.clone();
        let (tall, grows) = (kept.read(cx).tall.clone(), kept.read(cx).grows.clone());
        let place = kept.read(cx).place.clone();
        let last = window.use_keyed_state("last-dialog", cx, |_, _| LastDialog::default());
        let last = last.read(cx).clone();
        let (focus, focused, scroll, bar) = {
            let kept = kept.read(cx);
            let (scroll, bar) = (kept.scroll.clone(), kept.bar.clone());
            (kept.focus.clone(), kept.focused, scroll, bar)
        };
        // One that's there at once, where another was, takes its place: it grows or shrinks
        // from that one's size, and what's in it fades in.
        if !focused && !phase.leaving && !phase.moving() && motion::animate(cx) {
            let last = last.borrow().clone();
            if let Some((_, was, _)) = last.filter(|(id, _, was)| *id != self.id && *was == sheet) {
                let mut left = Glide::new(1.);
                left.head_for(0., true);
                grows.set(Some((was, left)));
            }
        }
        let left = move || {
            let Some((was, mut left)) = grows.get() else {
                return (Size::default(), 0., false);
            };
            let (at, moving) = left.sample(motion::now());
            grows.set(moving.then_some((was, left)));
            (was, at, moving)
        };
        let fresh = left().2;
        // Closed, it gives the focus back to what opened it.
        if !phase.leaving {
            window.return_focus_after(&focus);
        }
        // Shown again before it has faded away, it's the same one still: it
        // takes the focus anew, or the keyboard would stay on the page behind.
        if focused && phase.leaving {
            kept.update(cx, |kept, _| kept.focused = false);
        }
        // An action that can't be undone: the keyboard starts on Cancel, so
        // Enter as it opens does no harm.
        let destructive = self
            .action
            .as_ref()
            .is_some_and(|action| action.appearance == ResponseAppearance::Destructive);
        if destructive && self.initial_focus.is_none() && self.cancel.is_some() {
            let id = SharedString::from(format!("{}-cancel", self.id));
            let handle = match &self.ring {
                Some(ring) => ring.handle(id.into(), cx),
                None => {
                    let key = SharedString::from(format!("{id}-focus"));
                    let kept = window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true));
                    let handle = kept.read(cx).clone();
                    self.cancel_focus = Some(handle.clone());
                    handle
                }
            };
            self.initial_focus = Some(handle);
        }
        // It takes the focus once, as it opens, so Escape and Enter come to
        // it; after this frame, so a field the app focused as it opened is
        // seen to be inside it and keeps it.
        if !focused && !phase.leaving {
            kept.update(cx, |kept, _| kept.focused = true);
            let focus = focus.clone();
            let initial = self.initial_focus.clone();
            // A field brings up a phone's keyboard, which would hold up the sheet and move
            // its foot on the way: it waits until the sheet's there.
            let wait = phase.left();
            let waits = initial.clone().filter(|_| window.types_on_screen() && !wait.is_zero());
            let first = initial.filter(|_| waits.is_none());
            window.defer(cx, {
                let focus = focus.clone();
                move |window, cx| {
                    if !focus.contains_focused(window, cx) {
                        window.focus(first.as_ref().unwrap_or(&focus));
                    }
                }
            });
            if let Some(field) = waits {
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = cx.update(|window, _| {
                            // Closed or used meanwhile, it's left as it is.
                            if focus.is_focused(window) {
                                window.focus(&field);
                            }
                        });
                    })
                    .detach();
            }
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
        // The action is Enter's, unless the app says otherwise, or it can't be undone.
        let enters = self.action.as_ref().is_some_and(|a| a.enabled && !a.busy) && !destructive;
        if self.on_enter.is_none() && enters {
            self.on_enter = self.on_action.clone();
        }
        // The page behind keeps its height as a keyboard comes up for this, which stays
        // clear of it.
        window.hold_page();
        let keyboard = window.under_keyboard();
        // A swipe down closes a sheet, as its handle says.
        self.close_button &= !sheet;
        let header = self.header(&style, cx);
        let has_header = header.is_some();
        let label = self.label.clone().or_else(|| self.title.clone());
        let id = self.id.clone();
        let mut card = div()
            .id(self.id.clone())
            .debug_selector(move || id.to_string())
            .role(if self.alert {
                skaera::Role::AlertDialog
            } else {
                skaera::Role::Dialog
            })
            .aria_modal(true)
            .when_some(label, |card, label| card.aria_label(label))
            .when_some(self.description.clone(), |card, description| {
                card.aria_description(description)
            })
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .text_color(style.text)
            .max_w(px(width - 2. * MARGIN));
        card = if has_header || self.full_window {
            card.gap_0()
        } else {
            card.gap(px(space::L)).p(px(PADDING))
        };
        let wanted_height = self.content_height;
        let measure = {
            let (tall, place, id) = (tall.clone(), place.clone(), self.id.clone());
            move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
                tall.set(f32::from(bounds.size.height));
                place.set(bounds);
                *last.borrow_mut() = Some((id, bounds.size, sheet));
            }
        };
        card = if self.full_window {
            card.w(px(width))
                .max_w(px(width))
                .h(px(height))
                .rounded(px(window_radius))
                .bg(if self.media {
                    skaera::black().opacity(motion::stage(phase.t, 0., 0.85))
                } else {
                    style.main
                })
        } else if sheet {
            // A sheet has no outline: across the window's width, in the
            // window's own colour, lifted off the page dimmed behind it by a
            // soft shadow, with a handle on top.
            let tallest = height - SHEET_GAP;
            card.w(px(width))
                .max_w(px(width))
                .max_h(px(tallest))
                .when_some(wanted_height, |card, wanted| {
                    card.h(px(wanted.min(tallest)))
                })
                .pt(px(if has_header { 8. } else { PADDING + 8. }))
                .rounded_t(px(radius::SHEET))
                .rounded_b(px(window_radius))
                .when_some(self.on_close.clone().filter(|_| !phase.leaving), |card, close| {
                    card.child(swipe.listen(0., close))
                })
                .child(canvas(measure, |_, _, _, _| {}).absolute().inset_0())
                .child(sheet_backing(
                    window_radius,
                    style.main,
                    sheet_shadow(&style),
                ))
        } else {
            let tallest = height - 2. * MARGIN;
            let card = card
                .w(px(self.content_width.unwrap_or(WIDTH)))
                .max_h(px(tallest))
                .when_some(wanted_height, |card, wanted| {
                    card.h(px(wanted.min(tallest)))
                })
                .rounded(px(radius::SURFACE))
                .shadow(vec![shadow(&style)]);
            // Round its edge, which is where it's as large as it's drawn.
            let card = card.child(canvas(measure, |_, _, _, _| {}).absolute().inset(px(-1.)));
            // The raised palette's page: a step above the one behind.
            card.bg(style.main).border_1().border_color(style.edge)
        };
        card.style().refine(&self.refinement);
        if fresh && !sheet {
            // Painted by itself as it grows or shrinks, under what's in it.
            let look = card.style();
            let colour = look.background.take().and_then(|fill| fill.color());
            let edge = look.border_color.replace(skaera::transparent_black());
            let shadows = look.box_shadow.take().unwrap_or_default();
            let (left, place) = (left.clone(), place.clone());
            let backing = move |_: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                let scale = window.scale_factor();
                motion::paint_moving(window, move |shapes| {
                    let (was, left, moving) = left();
                    let shape = between(was, place.get(), left, scale);
                    let corners = Corners::all(px(radius::SURFACE));
                    shapes.paint_shadows(shape, corners, &shadows);
                    shapes.paint_quad(skaera::quad(
                        shape,
                        corners,
                        colour.unwrap_or_default(),
                        px(1.),
                        edge.unwrap_or_default(),
                        BorderStyle::Solid,
                    ));
                    moving
                });
            };
            card = card.child(canvas(|_, _, _| {}, backing).absolute().inset_0());
        }
        let (on_close, on_enter) = (self.on_close.clone(), self.on_enter.clone());
        let own = focus;
        let alert = self.alert;
        // Its key context, for a field in it to let Escape on to close it
        // when it has nothing of its own to cancel.
        let card = keep_presses(card)
            .key_context(DIALOG_CONTEXT)
            .on_key_down(move |event, window, cx| {
            let plain = !event.keystroke.modifiers.modified();
            match event.keystroke.key.as_str() {
                // An alert's arrows move between its choice and answers (a
                // form's fields keep theirs).
                "left" | "up" if alert && plain && !in_field(window) => {
                    cx.stop_propagation();
                    arrow_focus(&own, event, true, window, cx);
                }
                "right" | "down" if alert && plain && !in_field(window) => {
                    cx.stop_propagation();
                    arrow_focus(&own, event, false, window, cx);
                }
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
                // Enter on the dialog itself, or in one of its fields that
                // passes Enter on (`TextInput::pass_enter_and_escape`).
                "enter" if own.is_focused(window) || in_field(window) => {
                    if let Some(enter) = &on_enter {
                        cx.stop_propagation();
                        enter(window, cx);
                    }
                }
                _ => window.keep_arrows_within(&own),
            }
        });
        let fades = left.clone();
        let scale = window.scale_factor();
        let fades: Rc<dyn Fn() -> Float> = Rc::new(move || {
            let (was, left, moving) = fades();
            // In a card it keeps to the top of that, and inside its edge.
            let shape = (!sheet && moving).then(|| between(was, place.get(), left, scale));
            Float {
                opacity: (1. - left).clamp(0., 1.),
                offset: shape.map_or(Float::REST.offset, |shape| {
                    point(px(0.), shape.top() - place.get().top())
                }),
                clip: shape.map(|shape| shape.dilate(px(-1.))),
                clip_corners: px(radius::SURFACE - 1.),
                moving,
                ..Float::REST
            }
        });
        // What's in it, coming in as it takes another's place.
        let comes = move |child: AnyElement| match fresh {
            true => motion::layer(child).carried(fades.clone()).into_any_element(),
            false => child,
        };
        let header = header.map(|header| comes(header.into_any_element()));
        let card = match header {
            // The content under the header, with room round it, filling
            // what's left of the card's height and holding it in.
            // As tall as it likes, it scrolls there once the window hasn't the
            // room; an app that says how tall it is lays that out itself.
            Some(header) if !self.flush && wanted_height.is_none() => {
                let content = div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .px(px(PADDING))
                    .pb(px(PADDING))
                    .children(self.children);
                card.child(header).child(comes(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        // Its corners stay the card's.
                        .rounded_b(px(if sheet { window_radius } else { radius::SURFACE }))
                        .overflow_hidden()
                        .child(
                            // Whatever bar the page under the dialog has isn't over this.
                            crate::navigation::floating::clear(
                                ScrolledWindow::new(format!("{}-content", self.id), &scroll, &bar)
                                    .child(content)
                                    .build(&style),
                            ),
                        )
                        .into_any_element(),
                ))
            }
            Some(header) => card.child(header).child(comes(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(!self.flush, |body| {
                        body.gap(px(space::L)).px(px(PADDING)).pb(px(PADDING))
                    })
                    .children(self.children)
                    .into_any_element(),
            )),
            None => card.children(self.children.into_iter().map(comes)),
        };
        // Over what's in it, or a page sliding in would hide it on its way. It's also what
        // a screen reader closes the sheet by, which has no close button.
        let card = card.when(sheet, |card| {
            let close = self.on_close.clone();
            card.child(
                sheet_handle(&style)
                    .id(SharedString::from(format!("{}-handle", self.id)))
                    .when_some(close, |handle, close| {
                        handle
                            .role(skaera::Role::Button)
                            .aria_label("Close")
                            .on_a11y_action(skaera::AccessibleAction::Click, move |_, window, cx| {
                                close(window, cx)
                            })
                    }),
            )
        });

        let mut scrim = Scrim::new(format!("{}-scrim", self.id)).floating(floating);
        if let Some(close) = self.on_close {
            scrim = scrim.on_press(move |window, cx| close(window, cx));
        }
        if sheet {
            // The sheet rises from below the foot as it comes, slowing into
            // place, and sinks as it goes, starting gently and speeding
            // away. The dim behind keeps step with it.
            // A swipe has it further down, and its dim fainter; closed by
            // one, it's moving already, and goes on from there.
            if phase.leaving {
                swipe.leave();
            }
            let (down, gone) = (swipe.down(), swipe.gone());
            let sunk = Rc::new(move || {
                let phase = phase.now();
                let mut risen = rise.get();
                let (sunk, coming) = risen.sample(phase, down > 0.);
                rise.set(risen);
                (sunk, coming || phase.leaving && phase.moving())
            });
            let dim = sunk.clone();
            let dim = move || {
                let (sunk, moving) = dim();
                Float {
                    opacity: (1. - sunk) * (1. - gone),
                    moving,
                    ..Float::REST
                }
            };
            let room = (height - SHEET_GAP - down).max(0.);
            // A keyboard on its way takes the sheet with it, as far as there's room over it:
            // what's under that then is behind the keyboard, until it's laid out again.
            let slide = window.slide_over_keyboard(scroll.offset_now().y != px(0.));
            let kept = f32::from(window.kept_below());
            let up = move || {
                let (sunk, moving) = sunk();
                let slid = slide.get().map(|now| {
                    (kept - f32::from(now)).max((SHEET_GAP + tall.get() - height).min(0.))
                });
                let (was, left, grows) = left();
                let grown = if grows { (tall.get() - f32::from(was.height)) * left } else { 0. };
                Float {
                    offset: skaera::point(px(0.), px(sunk * room + slid.unwrap_or(0.) + grown)),
                    moving: moving || slid.is_some() || grows,
                    ..Float::REST
                }
            };
            // By whole pixels, as everything that moves (`pixels::whole`).
            let card = card.top(crate::pixels::whole(px(down), window));
            motion::layer(
                scrim
                    .carried(Rc::new(dim))
                    .build(&style)
                    .bottom(keyboard)
                    .flex()
                    .justify_center()
                    .items_end()
                    .child(crate::navigation::floating::through_home(
                        motion::layer(card).carried(Rc::new(up)),
                    )),
            )
            .inert(phase.leaving)
            .into_any_element()
        } else {
            // The dim fades in; the dialog grows into place over it.
            motion::layer(
                scrim
                    .phase(phase)
                    .build(&style)
                    .bottom(keyboard)
                    .child(centred(if self.media {
                        motion::layer(card)
                    } else {
                        phase.rising(card)
                    })),
            )
            .inert(phase.leaving)
            .into_any_element()
        }
    }
}
