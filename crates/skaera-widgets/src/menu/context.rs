//! What opens a context menu, as GTK's gestures for one: a right click, the
//! Menu key or Shift+F10 while something inside has the focus, and (where
//! the app asks, for touch) a long press.
//!
//! [`ContextMenuArea`] wraps what the menu is for and tells the app where
//! to open it; the app opens a [`super::PopoverMenu`] there, in the window
//! (`.at(point)`), or as a native popup ([`super::PopoverMenu::open_popup`])
//! from the same handler, while the press or key that asked is current.

use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, Div, ElementId, MouseButton, Pixels, Point, Stateful, StyleRefinement,
    Window, canvas, div, point, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How long a press is held for its menu, as GTK's long press.
pub const LONG_PRESS: Duration = Duration::from_millis(500);
/// How far a held press can move and still be a long press.
const SLOP: f32 = 8.;

/// Where the app is asked to open a context menu, and how it was asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextRequest {
    /// The pointer's place, or for a key, near the area's start.
    pub position: Point<Pixels>,
    /// Asked from the keyboard: the menu's first item takes the focus.
    pub keyboard: bool,
}

type Request = Rc<dyn Fn(&ContextRequest, &mut Window, &mut App)>;

#[derive(Default)]
struct Held {
    /// Counts presses, so a timer knows whether its press is still held.
    press: Cell<u64>,
    at: Cell<Option<Point<Pixels>>>,
    /// A long press opened a menu: the release that ends it does nothing
    /// else.
    fired: Cell<bool>,
    bounds: Cell<Option<Bounds<Pixels>>>,
}

/// An area a context menu opens on:
/// `ContextMenuArea::new(id).on_request(..).child(..)`. Style it as any
/// element.
#[derive(IntoElement)]
pub struct ContextMenuArea {
    id: ElementId,
    long_press: bool,
    on_request: Option<Request>,
    refinement: StyleRefinement,
    children: Vec<AnyElement>,
}

impl ContextMenuArea {
    /// The area called `id` (it keeps a held press's state under it).
    pub fn new(id: impl Into<ElementId>) -> Self {
        ContextMenuArea {
            id: id.into(),
            long_press: false,
            on_request: None,
            refinement: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// Whether a long press opens the menu too: for touch, where there's
    /// no right click. Off by default, as holding the mouse's button still
    /// is how a drag begins.
    pub fn long_press(mut self, long_press: bool) -> Self {
        self.long_press = long_press;
        self
    }

    /// Where to open the menu, asked for.
    pub fn on_request(
        mut self,
        request: impl Fn(&ContextRequest, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_request = Some(Rc::new(request));
        self
    }
}

impl ParentElement for ContextMenuArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ContextMenuArea {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.refinement
    }
}

/// Whether `key` asks for a context menu: the Menu key, or Shift+F10.
pub fn is_menu_key(keystroke: &skaera::Keystroke) -> bool {
    let m = keystroke.modifiers;
    match keystroke.key.as_str() {
        "menu" => !m.control && !m.alt && !m.platform,
        "f10" => m.shift && !m.control && !m.alt && !m.platform,
        _ => false,
    }
}

impl RenderOnce for ContextMenuArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(self.id.clone(), cx, |_, _| Rc::new(Held::default()));
        let held = held.read(cx).clone();
        let mut area: Stateful<Div> = div().id(self.id.clone());
        area.style().refine(&self.refinement);
        let Some(request) = self.on_request else {
            return area.children(self.children);
        };
        let noted = held.clone();
        area = area.relative().child(
            canvas(
                move |bounds, _, _| noted.bounds.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        let right = request.clone();
        area = area.on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            right(
                &ContextRequest {
                    position: event.position,
                    keyboard: false,
                },
                window,
                cx,
            );
        });
        let keys = request.clone();
        let place = held.clone();
        area = area.on_key_down(move |event, window, cx| {
            if !is_menu_key(&event.keystroke) || event.is_held {
                return;
            }
            cx.stop_propagation();
            let position = place.bounds.get().map_or(Point::default(), |bounds| {
                bounds.origin + point(px(16.), px(16.).min(bounds.size.height))
            });
            keys(
                &ContextRequest {
                    position,
                    keyboard: true,
                },
                window,
                cx,
            );
        });
        if self.long_press {
            let down = held.clone();
            let request = request.clone();
            area = area
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    let press = down.press.get() + 1;
                    down.press.set(press);
                    down.at.set(Some(event.position));
                    down.fired.set(false);
                    let held = down.clone();
                    let request = request.clone();
                    window
                        .spawn(cx, async move |cx| {
                            cx.background_executor().timer(LONG_PRESS).await;
                            let _ = cx.update(|window, cx| {
                                if held.press.get() != press {
                                    return;
                                }
                                let Some(at) = held.at.take() else {
                                    return;
                                };
                                held.fired.set(true);
                                request(
                                    &ContextRequest {
                                        position: at,
                                        keyboard: false,
                                    },
                                    window,
                                    cx,
                                );
                            });
                        })
                        .detach();
                })
                .on_mouse_move({
                    let held = held.clone();
                    move |event, _, _| {
                        if let Some(at) = held.at.get() {
                            let d = event.position - at;
                            if d.x.abs().max(d.y.abs()) > px(SLOP) {
                                held.press.set(held.press.get() + 1);
                                held.at.set(None);
                            }
                        }
                    }
                })
                .capture_any_mouse_up({
                    move |_, _, cx| {
                        held.press.set(held.press.get() + 1);
                        held.at.set(None);
                        if held.fired.take() {
                            cx.stop_propagation();
                        }
                    }
                });
        }
        area.children(self.children)
    }
}
