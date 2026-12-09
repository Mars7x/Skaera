//! HDR: the interface at SDR reference white, a PQ gradient and an HDR JPEG
//! XL, to look at on an HDR display (`docs/hdr.md` says what to look for).
//!
//! The top line says what the window is drawn in, and follows the display
//! as it changes (move the window to another monitor, or turn HDR on or
//! off in Settings). `SKAERA_HDR=on` draws the HDR path on an SDR display
//! too, where everything should look exactly as it does with
//! `SKAERA_HDR=off`; `RUST_LOG=skaera_wayland=info` logs what the compositor
//! said about the display.
//!
//! `cargo run -p skaera-examples --example hdr`

use std::sync::Arc;

use image::{Frame, RgbaImage};
use skaera::{
    App, Application, Bounds, Context, DecodeTarget, DecodedImage, DisplayColour, HdrFrame,
    HdrFrames, Hsla, ImageColorSpace, ImageInfo, RenderImage, SharedString, Window, WindowBounds,
    WindowOptions, div, f16, hdr, hsla, img, prelude::*, px, rgb, size,
};

/// A sunset over a sea: a sun at 2000 cd/m², its glow and the sky at
/// 30 to 200, and a card at exactly reference white (203 cd/m²) on the
/// left. 512 × 256, PQ, BT.2020, lossy, made with ffmpeg's libjxl.
const SUNSET: &[u8] = include_bytes!("assets/hdr_sunset.jxl");

const GRADIENT_WIDTH: u32 = 1024;
const GRADIENT_HEIGHT: u32 = 40;

/// Light from 0 to 10 000 cd/m² across the width, in even steps of PQ
/// signal (so in even steps of how bright it looks).
fn pq_gradient() -> Arc<RenderImage> {
    let to_bt709 = hdr::bt2020_to_bt709();
    let peak = hdr::PQ_PEAK / hdr::REFERENCE_WHITE;
    let mut sdr = RgbaImage::new(GRADIENT_WIDTH, GRADIENT_HEIGHT);
    let mut pixels = Vec::new();
    for y in 0..GRADIENT_HEIGHT {
        for x in 0..GRADIENT_WIDTH {
            let signal = x as f32 / (GRADIENT_WIDTH - 1) as f32;
            let v = hdr::pq_eotf(signal) / hdr::REFERENCE_WHITE;
            pixels.extend([v, v, v, 1.0].map(f16::from_f32));
            let [r, g, b] = hdr::hdr_to_sdr([v; 3], peak, &to_bt709);
            let [r, g, b] = [r, g, b].map(|c| (c * 255.0).round() as u8);
            sdr.put_pixel(x, y, image::Rgba([b, g, r, 255]));
        }
    }
    let decoded = DecodedImage {
        frames: vec![Frame::new(sdr)].into(),
        info: ImageInfo {
            width: GRADIENT_WIDTH,
            height: GRADIENT_HEIGHT,
            vector: false,
        },
        color_space: ImageColorSpace::Pq,
        hdr: Some(HdrFrames {
            frames: vec![HdrFrame {
                width: GRADIENT_WIDTH,
                height: GRADIENT_HEIGHT,
                pixels,
            }]
            .into(),
            peak,
        }),
    };
    Arc::new(decoded.into())
}

struct HdrGallery {
    gradient: Arc<RenderImage>,
    sunset: Option<Arc<RenderImage>>,
    _display: skaera::Subscription,
}

fn heading(text: &'static str) -> impl IntoElement {
    div().text_sm().text_color(rgb(0xb8b8c0)).child(text)
}

fn swatch(colour: Hsla, label: &'static str, text: Hsla) -> impl IntoElement {
    div()
        .w(px(88.))
        .h(px(56.))
        .rounded_lg()
        .bg(colour)
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(text)
        .child(label)
}

/// Translucent black and white over a white and a dark card: how alpha
/// blends, which an HDR frame does in linear light.
fn overlays(base: Hsla, tint: Hsla, label: Hsla) -> impl IntoElement {
    div()
        .flex()
        .gap_2()
        .p_3()
        .rounded_xl()
        .bg(base)
        .children([0.05, 0.1, 0.3, 0.5, 0.8].map(|alpha| {
            let mut colour = tint;
            colour.a = alpha;
            div()
                .w(px(56.))
                .h(px(40.))
                .rounded_md()
                .bg(colour)
                .shadow_md()
                .flex()
                .items_end()
                .justify_center()
                .text_xs()
                .text_color(label)
                .child(SharedString::from(format!("{}%", (alpha * 100.) as u32)))
        }))
}

fn status(colour: DisplayColour) -> SharedString {
    if colour.hdr {
        format!(
            "HDR on: reference white {:.0} cd/m², peak {:.0} cd/m², {:.1} times headroom",
            colour.reference_white,
            colour.max_luminance,
            colour.headroom()
        )
    } else {
        format!(
            "SDR: reference white {:.0} cd/m² (HDR is off, or this display, compositor or GPU \
             can't show it)",
            colour.reference_white
        )
    }
    .into()
}

impl Render for HdrGallery {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let white = hsla(0., 0., 1., 1.);
        let black = hsla(0., 0., 0., 1.);
        let dark = hsla(0.65, 0.08, 0.12, 1.);
        // Where some luminances fall on the gradient.
        let ticks = [100.0, 203.0, 400.0, 1000.0, 4000.0].map(|nits: f32| {
            let x = hdr::pq_inverse_eotf(nits) * GRADIENT_WIDTH as f32 * 0.75;
            div()
                .absolute()
                .left(px(x - 30.))
                .w(px(60.))
                .flex()
                .justify_center()
                .text_xs()
                .text_color(rgb(0xb8b8c0))
                .child(SharedString::from(format!("{nits:.0}")))
        });
        div()
            .size_full()
            .bg(rgb(0x16161c))
            .text_color(white)
            .p_6()
            .flex()
            .flex_col()
            .gap_5()
            .child(div().text_lg().child(status(window.display_colour())))
            .child(heading(
                "The interface, at SDR reference white: it should look the same in HDR as in SDR",
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(swatch(white, "White", black))
                    .child(swatch(hsla(0., 0., 0.75, 1.), "75%", black))
                    .child(swatch(hsla(0., 0., 0.5, 1.), "50%", white))
                    .child(swatch(hsla(0., 0., 0.25, 1.), "25%", white))
                    .child(swatch(hsla(0.6, 0.7, 0.55, 1.), "Accent", white))
                    .child(
                        div()
                            .w(px(240.))
                            .p_3()
                            .rounded_lg()
                            .bg(white)
                            .text_color(black)
                            .text_sm()
                            .child("Small dark text on white keeps its weight."),
                    )
                    .child(
                        div()
                            .w(px(240.))
                            .p_3()
                            .rounded_lg()
                            .bg(dark)
                            .text_sm()
                            .child("Small light text on dark keeps its weight."),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(overlays(white, black, white))
                    .child(overlays(dark, white, black)),
            )
            .child(heading(
                "A PQ gradient, 0 to 10 000 cd/m², in cd/m²: brighter than the white card past \
                 203, up to the display's peak, then flat",
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .child(
                                img(self.gradient.clone())
                                    .w(px(GRADIENT_WIDTH as f32 * 0.75))
                                    .h(px(GRADIENT_HEIGHT as f32))
                                    .object_fit(skaera::ObjectFit::Fill),
                            )
                            .child(swatch(white, "UI white", black)),
                    )
                    .child(div().relative().h(px(16.)).children(ticks)),
            )
            .child(heading(
                "An HDR JPEG XL: the card on the left is reference white, the sun ten times brighter",
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .children(self.sunset.clone().map(|sunset| {
                        img(sunset).w(px(512.)).h(px(256.)).rounded_xl()
                    }))
                    .child(swatch(white, "UI white", black)),
            )
    }
}

fn main() {
    skaera::sandbox::dispatch();
    env_logger::init();
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1180.), px(820.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    // Compiled into the app, so decoded in-process.
                    let sunset = skaera::decode_trusted_image(SUNSET, DecodeTarget::ORIGINAL)
                        .map(|decoded| Arc::new(RenderImage::from(decoded)))
                        .inspect_err(|error| eprintln!("the sunset didn't decode: {error}"))
                        .ok();
                    HdrGallery {
                        gradient: pq_gradient(),
                        sunset,
                        _display: cx.observe_display_colour(window, |_, _, cx| cx.notify()),
                    }
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
