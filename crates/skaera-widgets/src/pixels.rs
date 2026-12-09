//! Drawing on whole device pixels.

use skaera::prelude::*;
use skaera::{AnyElement, App, Bounds, ElementId, GlobalElementId, LayoutId, Pixels, Window, point, px};

/// `child`, drawn on whole device pixels wherever its layout puts it.
/// Centred among taller neighbours, or in a dialog sliding into place, an
/// element can land half a pixel off: a thin edge then spreads over two
/// rows on one side and stays sharp on the other, and text softens.
pub fn snapped(child: impl IntoElement) -> Snapped {
    Snapped(child.into_any_element())
}

pub struct Snapped(AnyElement);

impl IntoElement for Snapped {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Snapped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let snap = |v: Pixels| {
            let v = f32::from(v);
            px((v * scale).round() / scale - v)
        };
        let offset = point(snap(bounds.origin.x), snap(bounds.origin.y));
        window.with_element_offset(offset, |window| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx)
    }
}
