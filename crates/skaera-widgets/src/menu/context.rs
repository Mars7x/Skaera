//! What opens a context menu: a right click, or the Menu key, Shift+F10 or Ctrl+M while
//! something inside has the focus. A finger held on a touchscreen is a right
//! click too; [`super::Lift`] has an item answer it as it's held.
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

/// Where the app is asked to open a context menu, and how it was asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextRequest {
    /// The pointer's place, or for a key, near the area's start.
    pub position: Point<Pixels>,
    /// Asked from the keyboard: the menu's first item takes the focus.
    pub keyboard: bool,
}

type Request = Rc<dyn Fn(&ContextRequest, &mut Window, &mut App)>;

/// An area a context menu opens on:
/// `ContextMenuArea::new(id).on_request(..).child(..)`. Style it as any
/// element.
#[derive(IntoElement)]
pub struct ContextMenuArea {
    id: ElementId,
    on_request: Option<Request>,
    refinement: StyleRefinement,
    children: Vec<AnyElement>,
}

impl ContextMenuArea {
    /// The area called `id`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        ContextMenuArea {
            id: id.into(),
            on_request: None,
            refinement: StyleRefinement::default(),
            children: Vec::new(),
        }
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

/// Whether `key` asks for a context menu: the Menu key, Shift+F10 or Ctrl+M.
pub fn is_menu_key(keystroke: &skaera::Keystroke) -> bool {
    let m = keystroke.modifiers;
    match keystroke.key.as_str() {
        "f10" => m.shift && !m.control && !m.alt && !m.platform,
        "menu" => !m.control && !m.alt && !m.platform,
        "m" => m.control && !m.shift && !m.alt && !m.platform,
        _ => false,
    }
}

impl RenderOnce for ContextMenuArea {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut area: Stateful<Div> = div().id(self.id.clone());
        area.style().refine(&self.refinement);
        let Some(request) = self.on_request else {
            return area.children(self.children);
        };
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let noted = bounds.clone();
        area = area.relative().child(
            canvas(
                move |bounds, _, _| noted.set(Some(bounds)),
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
        let keys = request;
        area = area.on_key_down(move |event, window, cx| {
            if !is_menu_key(&event.keystroke) || event.is_held {
                return;
            }
            cx.stop_propagation();
            let position = bounds.get().map_or(Point::default(), |bounds| {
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
        area.children(self.children)
    }
}
