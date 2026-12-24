//! Drawing on whole device pixels.

use skaera::prelude::*;
use skaera::{AnyElement, App, Bounds, ElementId, GlobalElementId, LayoutId, Pixels, Window, point, px};

/// `distance` rounded to whole device pixels. Whatever moves (rising,
/// dropping, lifting, sliding) moves by this, so it moves a whole pixel at
/// a time: its text, which is drawn on whole pixels, then keeps its place
/// in its box, where moved a fraction of a pixel the box moved and the
/// text didn't, and it shifted against it and settled at the end.
pub fn whole(distance: Pixels, window: &Window) -> Pixels {
    whole_at(distance, window.scale_factor())
}

/// [`whole`] where a point is `scale` device pixels.
pub(crate) fn whole_at(distance: Pixels, scale: f32) -> Pixels {
    px((f32::from(distance) * scale).round() / scale)
}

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

#[cfg(test)]
mod tests {
    use crate::motion::layer;
    use skaera::prelude::*;
    use skaera::{Context, Pixels, Point, Render, ScrollHandle, TestAppContext, Window, div, px, size};

    /// A row risen part of the way, and a list scrolled a fraction of a
    /// pixel, each over a box at a whole pixel.
    struct Moving {
        scroll: ScrollHandle,
    }

    impl Render for Moving {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(layer(div().h(px(20.)).debug_selector(|| "risen".into())).rise(0.37))
                .child(
                    div()
                        .id("list")
                        .h(px(100.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(div().h(px(400.)).debug_selector(|| "scrolled".into())),
                )
        }
    }

    #[skaera::test]
    fn what_moves_moves_by_whole_pixels(cx: &mut TestAppContext) {
        let scroll = ScrollHandle::new();
        let (_, window) = cx.add_window_view(|_, _| Moving {
            scroll: scroll.clone(),
        });
        window.simulate_resize(size(px(300.), px(300.)));
        scroll.set_offset(Point {
            x: px(0.),
            y: px(-10.3),
        });
        window.run_until_parked();
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        let scale = window.update(|window, _| window.scale_factor());
        let whole = |v: Pixels| {
            let device = f32::from(v) * scale;
            (device - device.round()).abs() < 0.001
        };
        for part in ["risen", "scrolled"] {
            let at = window.debug_bounds(part).unwrap();
            assert!(whole(at.origin.y), "{part} at {at:?}");
        }
    }
}
