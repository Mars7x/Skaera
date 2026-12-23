//! What an icon button does, said in a word or two beside it: [`Tooltip`].
//!
//! It shows after the pointer rests on its widget for [`DELAY`] (at once
//! when the pointer runs straight on from another's, within [`BROWSE`], along
//! a toolbar; coming back to the same one it waits again), and at once when the widget takes the keyboard focus. A press
//! on the widget, or Escape, hides it until the pointer and the focus have
//! both left, and it stays away while what the widget opened is open
//! ([`Tooltip::held`]). It's on the menu surface, just below its widget, [`GAP`]
//! away (placed as a popover is, [`crate::menu::placement`]), and never
//! over the pointer. It fades in and out, at once with animations off.
//!
//! Only for icon-only buttons and words cut short: it never repeats a
//! label that shows, and never holds a link (nothing in it takes the
//! pointer).
//!
//! Screen readers hear a tooltip named by its words (and shortcut), and
//! the widget it's on is described by it while it shows.

use crate::menu::placement::{self, Align};
use crate::motion::{self, Phase, Track};
use crate::shortcut_label;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, Context, DispatchPhase, Div, Element, ElementId, Entity, EntityId, FocusHandle,
    FontWeight, GlobalElementId, Hitbox, HitboxBehavior, LayoutId, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, ScrollWheelEvent,
    Pixels, SharedString, Size, Stateful, Task, Window, canvas, div, px, size,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long the pointer rests on a widget before its tooltip shows.
pub const DELAY: Duration = Duration::from_millis(500);
/// After a tooltip goes, how long another widget's shows at once rather than
/// after [`DELAY`]: enough to cross the gap to the next button in a row.
pub const BROWSE: Duration = Duration::from_millis(150);
/// The gap between a tooltip and its widget.
pub const GAP: f32 = 6.;
/// The widest a tooltip grows before its words wrap.
pub const MAX_WIDTH: f32 = 360.;
/// How tall a one-line tooltip is.
pub const HEIGHT: f32 = 30.;
/// The room either side of its words.
pub(super) const PAD: f32 = 12.;
/// How tall the pointer is drawn, to keep a tooltip placed by it clear.
const POINTER: f32 = 24.;
/// The tooltip's element id, under its widget's: what the widget's
/// described-by names.
pub const ID: &str = "tooltip";

thread_local! {
    /// The tooltip that last went as the pointer left its widget, and when,
    /// by the executor's clock: for [`BROWSE`].
    static LAST_HIDDEN: Cell<Option<(EntityId, Instant)>> = const { Cell::new(None) };
    /// How many tooltips show now: the pointer coming onto a widget may be
    /// heard before it's heard leaving the last.
    static SHOWING: Cell<usize> = const { Cell::new(0) };
}

/// A widget's tooltip: `Tooltip::new("Search").shortcut("ctrl-f")
/// .attach(button)`, or a [`crate::Button`]'s `tooltip`.
#[derive(Clone)]
pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
    focus: Option<FocusHandle>,
    palette: Option<Style>,
    held: bool,
}

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Tooltip {
            text: text.into(),
            shortcut: None,
            focus: None,
            palette: None,
            held: false,
        }
    }

    /// The keys that do the same ("ctrl-f" or "Ctrl+F"), after its words.
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// The widget's focus handle, where it isn't a plain Tab stop (one
    /// with a `tab_index` is found by itself): it shows while that has
    /// the keyboard focus.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Drawn in `style` rather than the window's [`Style`].
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// Kept away while `held`: the menu or popover its widget opens is open,
    /// and would lie over it. A [`crate::Button`] does this itself, going by
    /// its `popup`.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    /// What it says, with its shortcut: "Search, Ctrl+F".
    pub fn spoken(&self) -> SharedString {
        match &self.shortcut {
            Some(keys) => format!("{}, {}", self.text, shortcut_label::spoken(keys)).into(),
            None => self.text.clone(),
        }
    }

    /// `trigger` with this tooltip: it shows for it, and the trigger is
    /// described by it while it does. The trigger must have an id and be
    /// positioned (relative or absolute), as Skaera's buttons are: the
    /// tooltip watches the pointer over the trigger's bounds.
    pub fn attach(self, trigger: Stateful<Div>) -> Stateful<Div> {
        let slot: Slot = Rc::default();
        let keys = slot.clone();
        trigger
            .aria_described_by(ID)
            .capture_key_down(move |event, _, cx| {
                if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(state) = keys.borrow().clone() else {
                    return;
                };
                // It hides, and Escape goes on to do what it does there
                // too (closing a dialog, going back): a tooltip never
                // takes a key from the page.
                state.update(cx, |state, cx| state.dismiss(cx));
            })
            .child(Host { tip: self, slot })
    }
}

impl From<&str> for Tooltip {
    fn from(text: &str) -> Self {
        Tooltip::new(SharedString::from(text.to_owned()))
    }
}

impl From<String> for Tooltip {
    fn from(text: String) -> Self {
        Tooltip::new(text)
    }
}

impl From<SharedString> for Tooltip {
    fn from(text: SharedString) -> Self {
        Tooltip::new(text)
    }
}

/// Where the trigger's handler finds the tooltip's state, filled as the
/// tooltip lays out each frame.
type Slot = Rc<RefCell<Option<Entity<TipState>>>>;

/// A tooltip's state, kept under its widget.
struct TipState {
    hovered: bool,
    focused: bool,
    /// Hidden by a press or Escape, until the pointer and focus both leave.
    suppressed: bool,
    /// Kept away while what its widget opened is open ([`Tooltip::held`]).
    held: bool,
    /// Hidden by a press elsewhere or a scroll: it shows again only once
    /// the pointer moves (and rests), not because it's still over it.
    awaiting_move: bool,
    shown: bool,
    track: Track,
    timer: Option<Task<()>>,
    /// The widget's bounds, as last drawn.
    anchor: Option<Bounds<Pixels>>,
    /// The tooltip's size, as last drawn.
    measured: Rc<Cell<Option<Size<Pixels>>>>,
    /// Where it was last drawn while shown: it fades out there.
    placed: Rc<Cell<Option<placement::Placement>>>,
}

impl TipState {
    fn new() -> Self {
        TipState {
            hovered: false,
            focused: false,
            suppressed: false,
            held: false,
            awaiting_move: false,
            shown: false,
            track: Track::new(motion::ENTER, motion::EXIT, 0.),
            timer: None,
            anchor: None,
            measured: Rc::default(),
            placed: Rc::default(),
        }
    }

    fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.track.set(shown, motion::animate(cx));
        SHOWING.with(|showing| {
            showing.set(if shown {
                showing.get() + 1
            } else {
                showing.get().saturating_sub(1)
            })
        });
        if !shown {
            let now = cx.background_executor().now();
            LAST_HIDDEN.with(|last| last.set(Some((cx.entity_id(), now))));
        }
        cx.notify();
    }

    /// The pointer came onto the widget or left it.
    fn hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        self.timer = None;
        if hovered {
            if self.suppressed || self.shown {
                return;
            }
            let now = cx.background_executor().now();
            let browsing = SHOWING.with(Cell::get) > 0
                || LAST_HIDDEN
                    .with(Cell::get)
                    .is_some_and(|(tip, at)| {
                        tip != cx.entity_id() && now.saturating_duration_since(at) < BROWSE
                    });
            if browsing {
                self.show(true, cx);
                return;
            }
            self.timer = Some(cx.spawn(async move |state, cx| {
                cx.background_executor().timer(DELAY).await;
                let _ = state.update(cx, |state, cx| {
                    if state.hovered && !state.suppressed {
                        state.show(true, cx);
                    }
                });
            }));
        } else {
            self.settle(cx);
        }
    }

    /// The widget took the keyboard focus or lost it.
    fn focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if focused && !self.suppressed {
            self.show(true, cx);
        } else if !focused {
            self.settle(cx);
        }
    }

    /// With the pointer and the focus both gone, it goes, and the next
    /// hover or focus may show it again.
    fn settle(&mut self, cx: &mut Context<Self>) {
        if !self.hovered && !self.focused && !self.held {
            self.suppressed = false;
            self.timer = None;
            self.show(false, cx);
        }
    }

    /// A press on the widget: it goes until the pointer and focus leave.
    fn press(&mut self, cx: &mut Context<Self>) {
        self.suppressed = true;
        self.timer = None;
        self.show(false, cx);
    }

    /// What the widget opens opened, or closed: then it's as after a press,
    /// back once the pointer and focus have left.
    fn hold(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.held == held {
            return;
        }
        self.held = held;
        if held {
            self.press(cx);
        } else {
            self.settle(cx);
        }
    }

    /// Escape: it goes, until the pointer and focus leave.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.press(cx);
    }

    /// A press elsewhere, or a scroll: it goes, and shows again once the
    /// pointer rests on the widget after it next moves.
    fn interrupt(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.hovered = false;
        self.awaiting_move = true;
        let shown = self.shown;
        self.show(false, cx);
        // Not a run along the toolbar: the next shows after its rest.
        if shown {
            LAST_HIDDEN.with(|last| last.set(None));
        }
    }

    /// The pointer moved: over the widget or not.
    fn moved(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.awaiting_move = false;
        self.hover(hovered, cx);
    }

    /// Whether the pointer is over the widget, as a frame finds it: heard
    /// leaving at once; coming on, unless it's waiting for a move.
    fn seen(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered && self.awaiting_move {
            return;
        }
        self.hover(hovered, cx);
    }
}

impl Drop for TipState {
    /// A widget gone while its tooltip showed no longer counts as showing.
    fn drop(&mut self) {
        if self.shown {
            SHOWING.with(|showing| showing.set(showing.get().saturating_sub(1)));
        }
    }
}

/// Laid out inside the trigger: watches the pointer and focus over it, and
/// draws the tooltip while it shows.
struct Host {
    tip: Tooltip,
    slot: Slot,
}

impl IntoElement for Host {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

struct HostLayout {
    state: Entity<TipState>,
    child: AnyElement,
}

impl Element for Host {
    type RequestLayoutState = HostLayout;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, HostLayout) {
        let state = window.use_keyed_state("tooltip-state", cx, |_, _| TipState::new());
        self.slot.replace(Some(state.clone()));
        let style = self
            .tip
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        let popup = popup(&self.tip, &state, &style, window, cx);
        let mut child = div()
            .absolute()
            .inset_0()
            .children(popup)
            .into_any_element();
        (
            child.request_layout(window, cx),
            HostLayout { state, child },
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut HostLayout,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        layout.child.prepaint(window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut HostLayout,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        layout.child.paint(window, cx);
        let state = layout.state.clone();
        // Where the widget is, for placing the tooltip next frame; and
        // whether it has the keyboard focus: its own handle, or the
        // focused tab stop drawn over it.
        // Only the keyboard's: a click or a tap leaves the focus there too,
        // and says nothing more is wanted.
        let focused = window.focus_visible()
            && (self
                .tip
                .focus
                .as_ref()
                .is_some_and(|handle| handle.is_focused(window))
                || window
                    .focused_tab_stop()
                    .is_some_and(|stop| bounds.contains(&stop.bounds.center())));
        let hovered = hitbox.is_hovered(window);
        let moved = state.read(cx).anchor != Some(bounds);
        let held = self.tip.held;
        let (was_focused, was_hovered, was_held) = {
            let state = state.read(cx);
            (state.focused, state.hovered, state.held)
        };
        // Hover checked both ways each frame, not only when the pointer
        // moves: something opening over the widget, or the page scrolling
        // under a still pointer, without a move over it, left a tooltip up
        // (or never brought one).
        if moved || focused != was_focused || hovered != was_hovered || held != was_held {
            let state = state.clone();
            // Changed after this frame, not in the middle of drawing it.
            cx.defer(move |cx| {
                state.update(cx, |state, cx| {
                    state.anchor = Some(bounds);
                    if held {
                        state.hold(true, cx);
                    }
                    state.focus(focused, cx);
                    state.seen(hovered, cx);
                    state.hold(held, cx);
                })
            });
        }
        let over = hitbox.clone();
        let moving = state.clone();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let hovered = over.is_hovered(window);
            moving.update(cx, |state, cx| state.moved(hovered, cx));
        });
        // The pointer leaving the window leaves the widget too.
        let leaving = state.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                leaving.update(cx, |state, cx| state.hover(false, cx));
            }
        });
        // A scroll: it goes (the widget may be moving under the pointer).
        let scrolled = state.clone();
        window.on_mouse_event(move |_: &ScrollWheelEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                scrolled.update(cx, |state, cx| state.interrupt(cx));
            }
        });
        // A press on the widget hides it until the pointer and focus leave;
        // one anywhere else, just now.
        let pressed = hitbox.clone();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            if pressed.is_hovered(window) {
                state.update(cx, |state, cx| state.press(cx));
            } else {
                state.update(cx, |state, cx| state.interrupt(cx));
            }
        });
    }
}

/// The tooltip, while it shows or fades: on the menu surface, placed below
/// its widget (above where there's no room), never over the pointer.
fn popup(
    tip: &Tooltip,
    state: &Entity<TipState>,
    style: &Style,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (t, moving) = state.read(cx).track.sample();
    if moving {
        motion::next_frame(window);
    }
    let (shown, anchor, measured, kept) = {
        let state = state.read(cx);
        (
            state.shown,
            state.anchor,
            state.measured.clone(),
            state.placed.clone(),
        )
    };
    if t == 0. && !shown {
        return None;
    }
    let anchor = anchor?;
    // Its size as last drawn; at first a guess from its words, put right
    // on the next frame (it's all but clear then, fading in).
    let wanted = measured.get().unwrap_or_else(|| {
        let letters = tip.spoken().chars().count() as f32;
        size(px((letters * 7.5 + 24.).min(MAX_WIDTH)), px(HEIGHT))
    });
    let area = placement::area(window);
    // Fading out, it stays where it was shown: placed again, a pointer
    // leaving the widget downwards (onto where it is) sent it above.
    let fading_out = (!shown).then(|| kept.get()).flatten();
    let mut placed =
        fading_out.unwrap_or_else(|| placement::place(anchor, wanted, area, Align::Center, GAP));
    let pointer = window.mouse_position();
    if fading_out.is_none() && placed.bounds.contains(&pointer) {
        // Over the pointer (shown for the keyboard while the pointer rests
        // below the widget): above the widget, or else below the pointer.
        let above = Bounds::from_corners(area.origin, skaera::point(area.right(), anchor.top()));
        let tried = placement::place(anchor, wanted, above, Align::Center, GAP);
        placed = if tried.above && !tried.bounds.contains(&pointer) {
            tried
        } else {
            let under = Bounds::new(pointer, size(px(0.), px(POINTER)));
            placement::place(under, wanted, area, Align::Center, GAP)
        };
    }
    if shown {
        kept.set(Some(placed));
    }
    let redraw = state.clone();
    let card = card(style)
        .id(ID)
        .debug_selector(|| ID.into())
        .role(skaera::Role::Tooltip)
        .aria_label(tip.spoken())
        .aria_hidden(!shown)
        .max_w(px(
            MAX_WIDTH.min(f32::from(area.size.width) - 2. * placement::MARGIN)
        ))
        .gap(px(10.))
        .child(div().min_w_0().child(tip.text.clone()))
        .children(tip.shortcut.as_ref().map(|keys| {
            div()
                .flex_none()
                .text_size(text::CAPTION.px())
                .font_weight(FontWeight::SEMIBOLD)
                .opacity(0.7)
                .child(shortcut_label::spoken(keys))
        }))
        .child(
            canvas(
                move |bounds, _, cx| {
                    // Measured inside its 1-point border.
                    let outer = size(bounds.size.width + px(2.), bounds.size.height + px(2.));
                    if measured.get() != Some(outer) {
                        measured.set(Some(outer));
                        // Placed again by its size, next frame.
                        cx.defer(move |cx| redraw.update(cx, |_, cx| cx.notify()));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
    Some(
        skaera::deferred(
            skaera::anchored()
                .position(placed.bounds.origin)
                .child(Phase { t, leaving: !shown }.fading(card)),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

/// The pill a tooltip's words are on, as a [`super::ItemStatus`]'s are.
pub(super) fn card(style: &Style) -> Div {
    div()
        .relative()
        .min_h(px(HEIGHT))
        .px(px(PAD))
        .py(px(5.))
        .flex()
        .items_center()
        .rounded(px(HEIGHT / 2.))
        .bg(style.surface)
        .border_1()
        .border_color(style.edge)
        .shadow(crate::menu::shadows(style))
        .font_family(style.font.clone())
        .text_color(style.text)
        .text_size(text::SECONDARY.px())
        .line_height(text::SECONDARY.line_px())
        .font_weight(FontWeight::MEDIUM)
}
