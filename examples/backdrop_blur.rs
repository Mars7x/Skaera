//! Frosted-glass pills over busy art, with `Styled::backdrop_blur`.
//!
//! The art is generated (stripes, rings and a checkerboard, so the blur is
//! easy to judge). Each pill blurs what's beneath it by its radius and tints
//! it with its own translucent background; the bar at the bottom blurs the
//! art and the button above it too. Shadows stay outside their elements, as
//! in CSS, so the glass isn't darkened by its own shadow. A click on the art
//! opens a menu on glass there, and a right click a card.
//!
//! `cargo run -p skaera-examples --example backdrop_blur`

use std::sync::Arc;

use skaera::widgets::{Desktop, Menu, MenuItem, Popover, PopoverMenu, Style};
use skaera::{
    App, Application, Bounds, Context, Div, Hsla, ImageSource, MouseButton, MouseDownEvent, Pixels,
    Point, RenderImage, SharedString, Window, WindowBounds, WindowOptions, div, hsla, img,
    prelude::*, px, rgb, size,
};
use image::{Frame, RgbaImage};

const ART_WIDTH: u32 = 960;
const ART_HEIGHT: u32 = 600;

/// The art, in the BGRA order Skaera's images are in.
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
    /// Where the menu and the card are open.
    menu: Option<Point<Pixels>>,
    card: Option<Point<Pixels>>,
}

impl BackdropBlur {
    /// What opens on the art, on glass.
    fn opened(&self, cx: &mut Context<Self>) -> [Option<skaera::AnyElement>; 2] {
        let style = cx.global::<Style>().on_glass();
        let menu = self.menu.map(|at| {
            let speeds = ["0.5x", "1x", "1.5x", "2x"];
            let items = speeds.map(|speed| MenuItem::check(speed, speed, speed == "1x"));
            let view = cx.entity().downgrade();
            PopoverMenu::new("menu", Menu::new().section(Some("Speed"), Menu::new().items(items)))
                .at(at)
                .glass(true)
                .on_close(move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.menu = None;
                        cx.notify();
                    });
                })
                .into_any_element()
        });
        let card = self.card.map(|at| {
            let view = cx.entity().downgrade();
            Popover::new("card")
                .at(at)
                .glass(true)
                .on_close(move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.card = None;
                        cx.notify();
                    });
                })
                .child("Words on glass")
                .child(div().text_color(style.muted).child("The quieter ones read too"))
                .into_any_element()
        });
        [menu, card]
    }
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
        .text_color(skaera::white())
        .child(SharedString::from(format!("{label} · {radius}px")))
}

impl Render for BackdropBlur {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glass = hsla(0., 0., 1., 0.12);
        let dark = hsla(0.6, 0.3, 0.1, 0.35);
        div()
            .size_full()
            .bg(rgb(0x101018))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.menu = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.card = Some(event.position);
                    cx.notify();
                }),
            )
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
                    .text_color(skaera::white())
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
                    .text_color(skaera::white())
                    .child("A bar over the art and the button's edge, blurred by 30px"),
            )
            .children(self.opened(cx).into_iter().flatten())
    }
}

fn main() {
    skaera::sandbox::dispatch();
    env_logger::init();
    let app = Application::new().with_assets(skaera::widgets::icons::Assets);
    app.run(|cx: &mut App| {
        skaera::widgets::init(cx, Desktop::read());
        let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| BackdropBlur {
                    art: art(),
                    menu: None,
                    card: None,
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
