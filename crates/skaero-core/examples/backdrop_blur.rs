//! Frosted-glass pills over busy art, with `Styled::backdrop_blur`.
//!
//! The art is generated (stripes, rings and a checkerboard, so the blur is
//! easy to judge). Each pill blurs what's beneath it by its radius and tints
//! it with its own translucent background; the bar at the bottom blurs the
//! art and the button above it too. Shadows stay outside their elements, as
//! in CSS, so the glass isn't darkened by its own shadow.

use std::sync::Arc;

// The macros generate `skaero::...` paths, as apps see them through the
// `skaero` crate; here they reach the core directly.
extern crate skaero_core as skaero;

use skaero::{
    App, Application, Bounds, Context, Div, Hsla, ImageSource, RenderImage, SharedString, Window,
    WindowBounds, WindowOptions, div, hsla, img, prelude::*, px, rgb, size,
};
use image::{Frame, RgbaImage};

const ART_WIDTH: u32 = 960;
const ART_HEIGHT: u32 = 600;

/// The art, in the BGRA order Skaero's images are in.
fn art() -> Arc<RenderImage> {
    let image = RgbaImage::from_fn(ART_WIDTH, ART_HEIGHT, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let checker = ((x / 24) + (y / 24)) % 2 == 0;
        let stripes = ((fx + fy * 0.6) / 14.0).sin() > 0.0;
        let ring = (((fx - 620.0).powi(2) + (fy - 260.0).powi(2)).sqrt() / 18.0).sin() > 0.3;
        let (mut r, mut g, mut b) = (
            40.0 + 180.0 * fx / ART_WIDTH as f32,
            60.0 + 120.0 * fy / ART_HEIGHT as f32,
            200.0 - 120.0 * fx / ART_WIDTH as f32,
        );
        if checker && x < 360 {
            (r, g, b) = (240.0, 240.0, 235.0);
        }
        if stripes && y > 360 {
            (r, g, b) = (250.0, 190.0, 40.0);
        }
        if ring && x > 420 {
            (r, g, b) = (20.0, 20.0, 30.0);
        }
        image::Rgba([b as u8, g as u8, r as u8, 255])
    });
    Arc::new(RenderImage::new([Frame::new(image)]))
}

struct BackdropBlur {
    art: Arc<RenderImage>,
}

fn pill(label: &str, radius: f32, tint: Hsla) -> Div {
    div()
        .px_4()
        .py_2()
        .rounded_full()
        .backdrop_blur(px(radius))
        .bg(tint)
        .border_1()
        .border_color(hsla(0., 0., 1., 0.35))
        .text_color(skaero::white())
        .child(SharedString::from(format!("{label} · {radius}px")))
}

impl Render for BackdropBlur {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let glass = hsla(0., 0., 1., 0.12);
        let dark = hsla(0.6, 0.3, 0.1, 0.35);
        div()
            .size_full()
            .bg(rgb(0x101018))
            .child(
                img(ImageSource::Render(self.art.clone()))
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_6()
                    .left_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(pill("Unblurred", 0., glass))
                    .child(pill("Badge", 4., glass))
                    .child(pill("Tag", 12., glass))
                    .child(pill("Installed", 24., dark)),
            )
            .child(
                div()
                    .absolute()
                    .top_6()
                    .right_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .items_end()
                    .child(pill("4K", 8., glass))
                    .child(pill("Clear glass", 12., hsla(0., 0., 0., 0.)).shadow_md())
                    .child(
                        div()
                            .size(px(120.))
                            .rounded_lg()
                            .backdrop_blur(px(16.))
                            .bg(hsla(0.95, 0.6, 0.5, 0.25))
                            .opacity(0.7),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(240.))
                    .bottom(px(40.))
                    .px_8()
                    .py_3()
                    .rounded_lg()
                    .backdrop_blur_xl()
                    .shadow_lg()
                    .bg(hsla(0.35, 0.8, 0.45, 0.45))
                    .text_color(skaero::white())
                    .text_xl()
                    .child("Play"),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(64.))
                    .backdrop_blur(px(30.))
                    .bg(hsla(0., 0., 0., 0.3))
                    .flex()
                    .items_center()
                    .px_6()
                    .text_color(skaero::white())
                    .child("A bar over the art and the button's edge, blurred by 30px"),
            )
    }
}

fn main() {
    env_logger::init();
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| BackdropBlur { art: art() }),
        )
        .unwrap();
        cx.activate(true);
    });
}
