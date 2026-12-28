//! An item a finger is held on: [`Lift`].
//!
//! With a mouse a context menu comes at once, out of the pointer. A finger
//! has to wait for it, and covers where it would come, so the item itself
//! answers: it presses in while it's held, then lifts off the page, there to
//! be dragged if it can be. Held on, the window dims behind it and its menu
//! comes beside it rather than under the finger; moving still drags it, and
//! the menu goes. A tap or a scroll does none of it.

use crate::motion::{self, Layer, Phase, Track, layer};
use crate::style::{Style, size};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, BorderStyle, Bounds, ElementId, GlobalElementId, Hitbox, HitboxBehavior,
    LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Pixels, Point,
    ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase, Window, point, px, quad, transparent_black,
};
use std::cell::Cell;
use std::rc::Rc;

/// How far a held item presses in.
const PRESS: f32 = 0.06;
/// How much larger a lifted one is, at most: this share of its size...
const GROW: f32 = 0.06;
/// ...and no further out than this on any side, in points, so a wide row
/// lifts no more than a tile does.
const GROW_BY: f32 = 4.;
/// Wider than this, an item's menu opens under the finger along it, rather
/// than from its start edge, which may be far off.
const WIDE: f32 = 260.;

/// The item lifted, and where its menu opens from ([`Lift::anchor`]).
#[derive(Default)]
struct Lifted(Option<Bounds<Pixels>>);

impl skaera::Global for Lifted {}

/// An item with a context menu, which answers a finger held on it:
/// `Lift::new(id, item).open(menu_is_open)`. It takes the item's layout and
/// adds none.
///
/// The item opens its menu on a right press as ever; a held finger is one.
/// Told [`Lift::open`], it stays lifted until the menu closes. Open the menu
/// from [`Lift::anchor`], if there is one, and from the press otherwise:
///
/// ```ignore
/// match Lift::anchor(cx) {
///     Some(item) => menu.anchor(item).align(Align::Start),
///     None => menu.at(event.position),
/// }
/// ```
pub struct Lift {
    id: ElementId,
    item: Option<AnyElement>,
    radius: f32,
    open: bool,
}

/// What a finger is doing to an item, kept from frame to frame.
#[doc(hidden)]
pub struct Held {
    /// A finger is down on it, not yet read as a tap, a scroll or a hold.
    finger: Cell<bool>,
    press: Cell<Track>,
    /// Held long enough to lift, its menu not yet come.
    raised: Cell<bool>,
    /// Its menu came, and hasn't closed.
    lifted: Cell<bool>,
    lift: Cell<Track>,
    /// The window dimming behind it, as its menu comes.
    dim: Cell<Track>,
}

impl Default for Held {
    fn default() -> Self {
        Held {
            finger: Cell::new(false),
            press: Cell::new(Track::new(motion::MOVE, motion::QUICK, 0.)),
            raised: Cell::new(false),
            lifted: Cell::new(false),
            lift: Cell::new(Track::new(motion::SNAP, motion::EXIT, 0.)),
            dim: Cell::new(Track::new(motion::SNAP, motion::EXIT, 0.)),
        }
    }
}

impl Held {
    fn set(track: &Cell<Track>, here: bool, animate: bool) {
        let mut now = track.get();
        now.set(here, animate);
        track.set(now);
    }

    /// Whether it's off the page.
    fn up(&self) -> bool {
        self.raised.get() || self.lifted.get()
    }

    /// Goes back to the page from where it was lifted to, pressed no more.
    fn settle(&self, animate: bool) {
        self.raised.set(false);
        self.lifted.set(false);
        Held::set(&self.lift, false, animate);
        Held::set(&self.dim, false, animate);
        Held::set(&self.press, false, false);
    }
}

/// How large an item of `bounds` is drawn once lifted.
fn grown(bounds: Bounds<Pixels>) -> f32 {
    let longest = f32::from(bounds.size.width.max(bounds.size.height)).max(1.);
    1. + GROW.min(2. * GROW_BY / longest)
}

impl Lift {
    /// `item`, keeping its state under `id`, unique among its siblings.
    pub fn new(id: impl Into<ElementId>, item: impl IntoElement) -> Self {
        Lift {
            id: id.into(),
            item: Some(item.into_any_element()),
            radius: 0.,
            open: false,
        }
    }

    /// The item's corner radius, for the fill behind it as it's lifted.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Whether a context menu is open: any will do, as only the item held
    /// is lifted.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Where the menu a right press asks for opens from, when that press is
    /// a finger held on an item: the item as it's lifted.
    pub fn anchor(cx: &App) -> Option<Bounds<Pixels>> {
        cx.try_global::<Lifted>().and_then(|lifted| lifted.0)
    }
}

/// Where the menu of an item at `bounds`, held at `finger`, opens from.
fn anchor(bounds: Bounds<Pixels>, finger: Point<Pixels>) -> Bounds<Pixels> {
    let by = (grown(bounds) - 1.) / 2.;
    let mut from = bounds;
    from.origin.x -= bounds.size.width * by;
    from.origin.y -= bounds.size.height * by;
    from.size.width += bounds.size.width * (2. * by);
    from.size.height += bounds.size.height * (2. * by);
    if f32::from(bounds.size.width) > WIDE {
        from.origin.x = finger.x;
        from.size.width = px(0.);
    }
    from
}

impl IntoElement for Lift {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Lift {
    type RequestLayoutState = Rc<Held>;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Rc<Held>) {
        let held = id.map_or_else(Rc::default, |id| {
            window.with_element_state(id, |held: Option<Rc<Held>>, _| {
                let held = held.unwrap_or_default();
                (held.clone(), held)
            })
        });
        let animate = motion::animate(cx);
        if held.lifted.get() && !self.open {
            held.settle(animate);
        }
        let (press, pressing) = held.press.get().sample();
        let (t, lifting) = held.lift.get().sample();
        let (dim, dimming) = held.dim.get().sample();
        if pressing || lifting || dimming {
            motion::next_frame(window);
        }
        if (press > 0. || t > 0. || held.up())
            && let Some(item) = self.item.take()
        {
            let raised = t > 0. || held.up();
            let phase = Phase::new(t, !held.up());
            let dim = Phase::new(dim, !held.lifted.get());
            let item = Raised {
                item: layer(item),
                pressed: match animate {
                    true => 1. - PRESS * motion::ease_out(press),
                    false => 1.,
                },
                phase,
                dim: dim.opacity(),
                raised,
                radius: self.radius,
                style: cx.global::<Style>().clone(),
            };
            self.item = Some(match raised {
                // Over the page, and under the menu (priority 1).
                true => skaera::deferred(item).into_any_element(),
                false => item.into_any_element(),
            });
        }
        let layout = match self.item.as_mut() {
            Some(item) => item.request_layout(window, cx),
            None => window.request_layout(skaera::Style::default(), None, cx),
        };
        (layout, held)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Rc<Held>,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        if let Some(item) = self.item.as_mut() {
            item.prepaint(window, cx);
        }
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        held: &mut Rc<Held>,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(item) = self.item.as_mut() {
            item.paint(window, cx);
        }
        let let_go = |held: &Held, window: &mut Window, cx: &App| {
            held.finger.set(false);
            if held.raised.get() {
                held.settle(motion::animate(cx));
                window.refresh();
            } else if !held.lifted.get() && !held.press.get().leaving() {
                Held::set(&held.press, false, motion::animate(cx));
                window.refresh();
            }
        };
        // Only a touchscreen says a scroll has started: a finger went down.
        window.on_mouse_event({
            let (held, hitbox) = (held.clone(), hitbox.clone());
            move |event: &ScrollWheelEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                if event.touch_phase == TouchPhase::Started {
                    held.finger.set(hitbox.bounds.contains(&event.position));
                } else if held.finger.get() {
                    let_go(&held, window, cx);
                }
            }
        });
        // Resting there, not yet scrolling: the pointer is put under it.
        window.on_mouse_event({
            let (held, hitbox) = (held.clone(), hitbox.clone());
            move |_: &MouseMoveEvent, phase, window, cx| {
                if phase.capture()
                    && held.finger.get()
                    && !held.up()
                    && hitbox.is_hovered(window)
                {
                    Held::set(&held.press, true, motion::animate(cx));
                    window.refresh();
                }
            }
        });
        // Held for a moment more, it lifts. Dragged from there, it settles
        // where it was, and what's dragged goes with the finger.
        window.on_mouse_event({
            let (held, hitbox) = (held.clone(), hitbox.clone());
            move |event: &TouchHoldEvent, phase, window, cx| {
                // What's over it, such as a scrollbar, may take the hold.
                if phase.capture() == (event.phase == TouchHold::Held) {
                    return;
                }
                match event.phase {
                    TouchHold::Touched | TouchHold::Rested | TouchHold::Opened => {}
                    TouchHold::Held => {
                        if held.finger.get() && !held.up() && hitbox.is_hovered(window) {
                            held.raised.set(true);
                            Held::set(&held.lift, true, motion::animate(cx));
                            window.refresh();
                        }
                    }
                    TouchHold::Pulled => {
                        if held.up() {
                            held.finger.set(false);
                            held.settle(motion::animate(cx));
                            window.refresh();
                        }
                    }
                }
            }
        });
        // Held longer still, it's a right press. The capture phase comes
        // first, so the item's own handler finds the anchor there.
        window.on_mouse_event({
            let (held, hitbox) = (held.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.capture() || !held.finger.get() {
                    return;
                }
                if event.button == MouseButton::Right && hitbox.is_hovered(window) {
                    held.finger.set(false);
                    held.raised.set(false);
                    held.lifted.set(true);
                    Held::set(&held.lift, true, motion::animate(cx));
                    Held::set(&held.dim, true, motion::animate(cx));
                    cx.set_global(Lifted(Some(anchor(bounds, event.position))));
                    window.refresh();
                } else {
                    let_go(&held, window, cx);
                }
            }
        });
        // The finger went. A lifted item stays so for its menu.
        window.on_mouse_event({
            let held = held.clone();
            move |_: &MouseExitEvent, _, window, cx| {
                // Whether or not its menu is still open: the next right press
                // may be a mouse's.
                if Lift::anchor(cx).is_some() {
                    cx.set_global(Lifted(None));
                }
                if held.finger.get() {
                    let_go(&held, window, cx);
                }
            }
        });
    }
}

/// An item pressed in, or lifted over the window, which dims as its menu
/// comes.
struct Raised {
    item: Layer,
    pressed: f32,
    phase: Phase,
    /// How dim the window is, 0 to 1.
    dim: f32,
    raised: bool,
    radius: f32,
    style: Style,
}

impl IntoElement for Raised {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Raised {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.item.request_layout(id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.item.prepaint(id, bounds, &mut (), window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut scale = self.pressed;
        if self.raised {
            let from = if self.phase.leaving { 1. } else { self.pressed };
            scale = from + (grown(bounds) - from) * self.phase.motion();
            let shown = self.phase.opacity();
            let filled = |bounds, radius: Pixels, colour| {
                quad(
                    bounds,
                    radius,
                    colour,
                    px(0.),
                    transparent_black(),
                    BorderStyle::default(),
                )
            };
            let corners = match crate::window::floating(window) {
                true => size::WINDOW_RADIUS,
                false => px(0.),
            };
            if self.dim > 0. {
                let dim = self.style.scrim.opacity(self.dim);
                window.paint_quad(filled(super::placement::area(window), corners, dim));
            }
            let (width, height) = (bounds.size.width * scale, bounds.size.height * scale);
            let centre = bounds.center();
            let at = Bounds::new(
                point(centre.x - width / 2., centre.y - height / 2.),
                skaera::size(width, height),
            );
            let fill = self.style.surface.opacity(shown);
            window.paint_quad(filled(at, px(self.radius * scale), fill));
        }
        self.item.scale_to(scale);
        self.item.paint(id, bounds, &mut (), &mut false, window, cx);
    }
}
