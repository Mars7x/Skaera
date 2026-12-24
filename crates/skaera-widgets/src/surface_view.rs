//! A live frame from another process: a wallpaper engine's or a video
//! decoder's GPU frame, shared as a dma-buf ([`DmaBufFrame`]) and drawn
//! without copying ([`skaera::Window::paint_dma_buf`]).
//!
//! The frame is placed in the view by [`Fit`]: all of it, with bars where
//! the shapes differ (the page's colour shows through, black by default),
//! or covering the view and cropped. Each new frame the producer hands
//! over is passed in again and the view drawn again; the renderer imports
//! a buffer once, by its key, so a producer cycling through a few buffers
//! costs nothing more.
//!
//! What it shows is the app's content, not a control: an app that holds to
//! the nothing-custom check marks it so where it's built. Screen readers
//! hear a picture named by its label.

use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, Bounds, DmaBufFrame, Hsla, Pixels, SharedString, Size, canvas, div, point, px, size,
};

/// How a frame is placed in a view of another shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of it, as large as fits, centred: bars where the shapes differ.
    #[default]
    Fit,
    /// Covering the view, centred, the overflow cropped.
    Fill,
}

/// Where a frame of `frame` pixels goes in `area` when placed by `fit`:
/// centred, keeping its shape. With [`Fit::Fill`] the result can reach
/// past `area`; the view clips it.
pub fn placed(frame: Size<f32>, area: Bounds<Pixels>, fit: Fit) -> Bounds<Pixels> {
    let width = area.size.width.to_f64() as f32;
    let height = area.size.height.to_f64() as f32;
    if frame.width <= 0. || frame.height <= 0. || width <= 0. || height <= 0. {
        return area;
    }
    let across = width / frame.width;
    let down = height / frame.height;
    let scale = match fit {
        Fit::Fit => across.min(down),
        Fit::Fill => across.max(down),
    };
    let (w, h) = (frame.width * scale, frame.height * scale);
    Bounds::new(
        point(
            area.origin.x + px((width - w) / 2.),
            area.origin.y + px((height - h) / 2.),
        ),
        size(px(w), px(h)),
    )
}

/// A live frame placed by [`Fit`]: `SurfaceView::new(id, label)
/// .frame(latest).fit(Fit::Fill).build(&style)`.
pub struct SurfaceView {
    id: SharedString,
    label: SharedString,
    frame: Option<DmaBufFrame>,
    opaque: bool,
    fit: Fit,
    radius: f32,
    backdrop: Option<Hsla>,
}

impl SurfaceView {
    /// The view called `id`, heard as a picture of `label` ("Preview of
    /// Ocean Light").
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        SurfaceView {
            id: id.into(),
            label: label.into(),
            frame: None,
            opaque: false,
            fit: Fit::Fit,
            radius: crate::style::radius::ROW,
            backdrop: None,
        }
    }

    /// The newest frame, or none yet (the backdrop alone).
    pub fn frame(mut self, frame: Option<DmaBufFrame>) -> Self {
        self.frame = frame;
        self
    }

    /// The frames have no alpha, only a byte that means nothing
    /// (`XRGB8888`, as a game's are).
    pub fn opaque(mut self) -> Self {
        self.opaque = true;
        self
    }

    /// How the frame is placed.
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    /// Its corners' radius, `radius::ROW` by default.
    pub fn rounded(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// What shows round a fitted frame, and before the first: black
    /// unless given, as a screen with nothing on it.
    pub fn backdrop(mut self, colour: Hsla) -> Self {
        self.backdrop = Some(colour);
        self
    }

    /// The view, sized by its parent (give it a size or an aspect ratio).
    pub fn build(self, style: &Style) -> AnyElement {
        let SurfaceView {
            id,
            label,
            frame,
            opaque,
            fit,
            radius,
            backdrop,
        } = self;
        let selector = id.to_string();
        div()
            .id(id)
            .debug_selector(move || selector)
            .role(skaera::Role::Image)
            .aria_label(label)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(radius))
            .bg(backdrop.unwrap_or(skaera::black()))
            // The floating surfaces' outline, so a dark frame keeps its edge
            // on a dark page.
            .border_1()
            .border_color(style.edge)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        if let Some(frame) = frame.clone() {
                            let at =
                                placed(size(frame.width as f32, frame.height as f32), bounds, fit);
                            // The view's own clip keeps a filled frame inside it.
                            if opaque {
                                window.paint_opaque_dma_buf(at, frame);
                            } else {
                                window.paint_dma_buf(at, frame);
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(10.), px(20.)), size(px(w), px(h)))
    }

    fn rect(b: Bounds<Pixels>) -> (f32, f32, f32, f32) {
        (
            b.origin.x.to_f64() as f32,
            b.origin.y.to_f64() as f32,
            b.size.width.to_f64() as f32,
            b.size.height.to_f64() as f32,
        )
    }

    #[test]
    fn fit_shows_all_of_a_square_frame_with_bars_at_the_sides() {
        // A square frame in a 32:9 view: as tall as the view, centred.
        let at = placed(size(100., 100.), area(320., 90.), Fit::Fit);
        assert_eq!(rect(at), (10. + 115., 20., 90., 90.));
    }

    #[test]
    fn fill_covers_the_view_and_crops_the_rest() {
        // A 16:9 frame in a 32:9 view: as wide as the view, half of its
        // height cropped, above and below alike.
        let at = placed(size(1600., 900.), area(320., 90.), Fit::Fill);
        assert_eq!(rect(at), (10., 20. - 45., 320., 180.));
    }

    #[test]
    fn a_frame_of_the_views_shape_fits_and_fills_alike() {
        let view = area(160., 90.);
        let frame = size(1920., 1080.);
        assert_eq!(
            placed(frame, view, Fit::Fit),
            placed(frame, view, Fit::Fill)
        );
        assert_eq!(placed(frame, view, Fit::Fit), view);
    }

    #[test]
    fn an_empty_frame_or_view_is_left_as_the_view() {
        assert_eq!(
            placed(size(0., 0.), area(10., 10.), Fit::Fill),
            area(10., 10.)
        );
        assert_eq!(placed(size(4., 3.), area(0., 10.), Fit::Fit), area(0., 10.));
    }
}
