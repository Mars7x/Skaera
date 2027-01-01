//! Menus and popovers: [`MenuButton`], [`PopoverMenu`] (in the window, or as a
//! native popup for a context menu), [`SplitButton`], [`Popover`] (a card
//! opened from a widget) and [`ContextMenuArea`] (what opens a context menu: a
//! right click, the Menu key or Ctrl+M, a long press).
//!
//! A menu is built from a [`Menu`] model: [`MenuItem`]s with icons, shortcuts
//! (drawn as key caps), checks and radios, sections between separators under
//! optional headings, submenus, and disabled items. A submenu slides in in the
//! menu's place, with a Back row at its top: the menu stays one column, so it
//! never runs off a narrow window.
//!
//! Apart from flat mobile header menus, a popover drops just below what it opens from, with no arrow,
//! [`placement::GAP`] away; above it when there's no room below; along it as
//! asked, flipped and shifted to stay in the window, and narrowed to fit a
//! phone. It's never a bottom sheet.
//!
//! Open, a popover takes the keyboard focus; Escape, a press anywhere
//! outside it, or the wheel outside it closes it, and the focus goes back
//! to where it was (the button that opened it). The press that closes it
//! does nothing else. It grows out of the pointer or the button it opens from,
//! and back into it, at once with animations off. An item held by a finger
//! lifts, its menu beside it ([`Lift`]).

pub mod context;
pub mod lift;
pub mod menu_button;
pub mod model;
pub mod placement;
pub mod popover;
pub mod popover_menu;
pub mod split_button;

#[cfg(test)]
mod tests;

pub use context::{ContextMenuArea, ContextRequest};
pub use lift::Lift;
pub use menu_button::MenuButton;
pub use model::{Activate, ItemKind, Menu, MenuItem};
pub use placement::{Align, Placement, place};
pub use popover::Popover;
pub use popover_menu::{MenuPopup, PopoverMenu};
pub use split_button::SplitButton;

use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, Bounds, BoxShadow, DispatchPhase, MouseDownEvent, Pixels, Point, ScrollWheelEvent,
    TouchHold, TouchHoldEvent, TouchPhase, Window, canvas, point, px,
};
use std::rc::Rc;

skaera::actions!(
    menu,
    [
        /// Closes the open menu or popover.
        CloseMenu
    ]
);

/// The key context of an open menu, and of a popover: Escape is bound in it
/// to close it, before a key binding of the app's own for Escape.
pub const MENU_CONTEXT: &str = "OpenMenu";

struct EscapeBound;
impl skaera::Global for EscapeBound {}

/// Binds Escape in menus and popovers, once.
fn bind_escape(cx: &mut App) {
    if !cx.has_global::<EscapeBound>() {
        cx.set_global(EscapeBound);
        cx.bind_keys([skaera::KeyBinding::new("escape", CloseMenu, Some(MENU_CONTEXT))]);
    }
}

/// The room round a menu's rows, and round a popover's content.
pub const PADDING: f32 = 6.;
/// A menu's corners: the shared surface roundness, its rows concentric
/// inside it ([`crate::style::radius::ROW`]).
pub const RADIUS: f32 = crate::style::radius::SURFACE;
/// A popover card's corners.
pub const CARD_RADIUS: f32 = crate::style::radius::SURFACE;

/// Where a popover opens from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// A widget drawn there, in the window: it drops below it.
    Bounds(Bounds<Pixels>),
    /// A point, as a context menu opens at the pointer.
    Point(Point<Pixels>),
}

impl Anchor {
    /// What it opens from, as bounds (a point's are empty).
    pub fn bounds(self) -> Bounds<Pixels> {
        match self {
            Anchor::Bounds(bounds) => bounds,
            Anchor::Point(at) => Bounds::new(at, skaera::size(px(0.), px(0.))),
        }
    }

    /// The gap a popover leaves from it: none from a point.
    pub(crate) fn gap(self) -> f32 {
        match self {
            Anchor::Bounds(_) => placement::GAP,
            Anchor::Point(_) => 0.,
        }
    }
}

/// Refined menu movement. Reversals begin at the current visible size.
#[derive(Clone, Copy)]
struct HeaderMotion {
    from: f32,
    open: bool,
    since: std::time::Instant,
}

impl HeaderMotion {
    fn new() -> Self {
        Self { from: 0., open: false, since: crate::motion::now() }
    }

    fn follow(&mut self, open: bool, animate: bool) -> (f32, bool) {
        let target = f32::from(open);
        if !animate {
            self.from = target;
        } else if open != self.open {
            self.from = self.sample().0;
            self.since = crate::motion::now();
        }
        self.open = open;
        self.sample()
    }

    fn sample(self) -> (f32, bool) {
        let to = f32::from(self.open);
        let duration = (to - self.from).abs().sqrt() * if self.open { 0.290 } else { 0.215 };
        let elapsed = crate::motion::elapsed(self.since).as_secs_f32();
        if elapsed >= duration {
            return (to, false);
        }
        let t = elapsed / duration;
        let remaining = if self.open {
            (1. - t).powi(4) * (1. + 3. * t)
        } else {
            (1. - t).powi(3) * (1. + 2.6 * t)
        };
        (to + (self.from - to) * remaining, true)
    }
}

/// Keep a flat toolbar trigger in layout but let the menu paint its icon
/// until the closing surface has returned to the button.
pub fn header_trigger_opacity(id: &str, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    use crate::motion;
    let key = skaera::SharedString::from(format!("{id}-header-trigger"));
    let track = window.use_keyed_state(key, cx, |_, _| HeaderMotion::new());
    let animate = motion::animate(cx);
    let (t, moving) = track.update(cx, |track, _| track.follow(open, animate));
    if moving {
        motion::next_frame(window);
    }
    // Bring back the real hover fill while the stationary mark still
    // covers it. Waiting until the last frame flashes the highlight.
    if open { 0. } else { motion::ease_in_out(1. - t / 0.12) }
}

/// Enough tint to read on whatever the picture is ([`Style::on_glass`]).
pub(crate) const GLASS_COLOUR: f32 = 0.77;

/// `panel` on `style`'s surface with its edge and its shadow, or on glass:
/// what's behind it, blurred. In high contrast it's solid all the same.
pub(crate) fn on_surface<E: Styled>(panel: E, style: &Style, glass: bool) -> E {
    let panel = panel.border_1().border_color(style.edge);
    match glass && !style.high_contrast {
        // A shadow would show through it.
        true => crate::style::frost(panel, 1.).bg(style.surface.opacity(GLASS_COLOUR)),
        false => panel.bg(style.surface).shadow(shadows(style)),
    }
}

/// The shadows a popover casts, a step above the page: a tight one at its edge
/// and a soft one round it. Tooltips and a slider's value cast them too, so
/// every floating thing has the one shadow.
///
/// There are none in the dark scheme, where a shadow is only a black smudge round a grey
/// panel: its edge and its lighter grey lift it instead.
pub fn shadows(style: &Style) -> Vec<BoxShadow> {
    if !style.light {
        return Vec::new();
    }
    vec![
        BoxShadow {
            color: skaera::black().opacity(0.09),
            offset: point(px(0.), px(1.)),
            blur_radius: px(5.),
            spread_radius: px(1.),
        },
        BoxShadow {
            color: skaera::black().opacity(0.05),
            offset: point(px(0.), px(2.)),
            blur_radius: px(14.),
            spread_radius: px(3.),
        },
    ]
}

/// While a popover drawn at `bounds` is open, a press anywhere outside it,
/// or the wheel anywhere outside it, only closes it (`dismiss`): nothing
/// under it takes the press, and nothing scrolls. Listened for on the
/// window, so it's heard over everything the app draws.
pub(crate) fn outside_closes(dismiss: Rc<dyn Fn(&mut Window, &mut App)>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let close = dismiss.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                    cx.stop_propagation();
                    close(window, cx);
                }
            });
            // The finger that opened it moved off with the item it's of.
            let close = dismiss.clone();
            window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
                if !phase.capture() || bounds.contains(&event.position) {
                    return;
                }
                match event.phase {
                    // Keep the preview and haptic from reaching the page. The
                    // eventual press or scroll still owns dismissal.
                    TouchHold::Touched | TouchHold::Rested | TouchHold::Held => cx.stop_propagation(),
                    TouchHold::Pulled => close(window, cx),
                    TouchHold::Opened => {} // Let previously held controls release.
                }
            });
            let close = dismiss.clone();
            window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                // A finger going down hasn't scrolled: its tap closes this.
                let scrolled = event.touch_phase != TouchPhase::Started;
                if scrolled
                    && phase == DispatchPhase::Capture
                    && !bounds.contains(&event.position)
                {
                    cx.stop_propagation();
                    close(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}
