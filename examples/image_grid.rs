//! A benchmark: a scrolling grid of hundreds of covers and photos (JPEG,
//! PNG, WebP, JPEG XL and SVG), loaded through `img()`.
//!
//! It prints how long the first screen took to be fully drawn, then scrolls
//! to the bottom a screen a frame, waits for that screen, and prints the
//! totals and the process's memory, and quits.
//!
//! `cargo run --release -p skaera-examples --example image_grid [-- --full] [--count N] [--workers N]`
//!
//! Pictures are decoded in sandboxed workers (`--workers` of them;
//! `SKAERA_NO_SANDBOX=1` decodes in-process instead).
//!
//! `--full` loads through an image cache (`retain_all`) instead, which is
//! how every picture loaded before the shared loader: decoded at full size
//! as soon as it's laid out, on or off screen. The pictures are made once,
//! in the temporary folder, and reused.

use image::{ImageEncoder, Rgba, RgbaImage};
use skaera::{
    App, Application, Bounds, Context, Entity, ObjectFit, RetainAllImageCache, ScrollHandle,
    Window, WindowBounds, WindowOptions, div, img, point, prelude::*, px, size,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const COVER: (f32, f32) = (120., 180.);
const GAP: f32 = 8.;
const UNIQUE: usize = 40;

/// One distinct picture of each kind is made per slot in `UNIQUE`; the rest
/// of the grid is copies under other names (each still decoded on its own).
fn make_picture(index: usize, path: &Path) {
    let (width, height) = match index % 10 {
        0..=4 => (1600, 2400), // JPEG covers
        5..=7 => (2400, 1600), // PNG photos
        _ => (1000, 1500),     // WebP covers
    };
    let seed = index as f32 * 0.37;
    let pixels = RgbaImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
        let stripes = ((fx * 40. + fy * 13. + seed).sin() * 0.5 + 0.5) * 80.;
        let ring = (((fx - 0.5).powi(2) + (fy - 0.4).powi(2)).sqrt() * 60. + seed).sin() * 40.;
        Rgba([
            (fx * 170. + stripes) as u8,
            (fy * 150. + ring + 60.) as u8,
            ((1. - fx) * 120. + seed * 20.) as u8,
            255,
        ])
    });
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let rgb = image::ExtendedColorType::Rgb8;
    match path.extension().and_then(|e| e.to_str()) {
        Some("jpg") => {
            let rgb_pixels = image::DynamicImage::ImageRgba8(pixels).into_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(file, 85)
                .write_image(&rgb_pixels, width, height, rgb)
                .unwrap();
        }
        Some("png") => {
            let rgb_pixels = image::DynamicImage::ImageRgba8(pixels).into_rgb8();
            image::codecs::png::PngEncoder::new(file)
                .write_image(&rgb_pixels, width, height, rgb)
                .unwrap();
        }
        _ => {
            image::codecs::webp::WebPEncoder::new_lossless(file)
                .write_image(&pixels, width, height, image::ExtendedColorType::Rgba8)
                .unwrap();
        }
    }
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="180">
<rect width="120" height="180" fill="#2a6f97"/>
<circle cx="60" cy="70" r="40" fill="#f2c14e"/>
<path d="M10 170 L60 110 L110 170 Z" fill="#e76f51"/>
</svg>"##;

/// The grid's pictures, made on first run.
fn pictures(count: usize) -> Vec<PathBuf> {
    let folder = std::env::temp_dir().join("skaera-image-grid");
    std::fs::create_dir_all(&folder).unwrap();
    let jxl = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/skaera-decode/tests/fixtures/still.jxl"
    );
    let extension = |index: usize| match index % 20 {
        18 => "svg",
        19 => "jxl",
        n => match n % 10 {
            0..=4 => "jpg",
            5..=7 => "png",
            _ => "webp",
        },
    };
    let unique: Vec<PathBuf> = (0..UNIQUE)
        .map(|index| {
            let path = folder.join(format!("unique-{index}.{}", extension(index)));
            if !path.exists() {
                match extension(index) {
                    "svg" => std::fs::write(&path, SVG).unwrap(),
                    "jxl" => {
                        std::fs::copy(jxl, &path).unwrap();
                    }
                    _ => make_picture(index, &path),
                }
            }
            path
        })
        .collect();
    (0..count)
        .map(|index| {
            let source = &unique[index % UNIQUE];
            let extension = source.extension().unwrap().to_str().unwrap();
            let path = folder.join(format!("picture-{index}.{extension}"));
            if !path.exists() {
                std::fs::copy(source, &path).unwrap();
            }
            path
        })
        .collect()
}

fn resident_megabytes() -> f64 {
    process_resident_megabytes("self")
}

/// The sandboxed decode workers' resident memory, all together (pages they
/// share, such as the program's, are counted in each).
fn workers_resident_megabytes() -> f64 {
    let Ok(threads) = std::fs::read_dir("/proc/self/task") else {
        return 0.;
    };
    threads
        .flatten()
        .filter_map(|thread| std::fs::read_to_string(thread.path().join("children")).ok())
        .flat_map(|children| {
            children
                .split_whitespace()
                .map(process_resident_megabytes)
                .collect::<Vec<_>>()
        })
        .fold(0., |total, megabytes| total + megabytes)
}

fn process_resident_megabytes(pid: &str) -> f64 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| {
            rest.trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<f64>()
                .ok()
        })
        .map_or(0., |kilobytes| kilobytes / 1024.)
}

enum Phase {
    FirstScreen,
    Scrolling,
    LastScreen,
    Done,
}

struct Grid {
    pictures: Vec<PathBuf>,
    /// With `--full`: the image cache every picture loads through.
    full: Option<Entity<RetainAllImageCache>>,
    scroll: ScrollHandle,
    started: Instant,
    phase: Phase,
    frames: u32,
}

impl Grid {
    /// Whether every picture the window shows has been drawn.
    fn screen_ready(&self, window: &mut Window, cx: &mut App) -> bool {
        match &self.full {
            Some(cache) => {
                // The cache decodes everything laid out: wait for all.
                self.pictures.iter().all(|path| {
                    let resource = skaera::Resource::Path(path.as_path().into());
                    cache
                        .update(cx, |cache, cx| cache.load(&resource, window, cx))
                        .is_some()
                })
            }
            None => {
                let stats = cx.image_loader_stats();
                stats.queued == 0 && stats.running == 0 && stats.decoded > 0
            }
        }
    }

    fn report(&self, what: &str, cx: &mut App) {
        let elapsed = self.started.elapsed();
        let stats = cx.image_loader_stats();
        println!(
            "{what}: {:.0} ms, {} frames, resident {:.0} MB (workers {:.0} MB), loader: {} decoded, {} cancelled, {} cached ({:.1} MB)",
            elapsed.as_secs_f64() * 1000.,
            self.frames,
            resident_megabytes(),
            workers_resident_megabytes(),
            stats.decoded,
            stats.cancelled,
            stats.images,
            stats.bytes as f64 / (1024. * 1024.),
        );
    }
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        match self.phase {
            Phase::FirstScreen if self.frames > 1 && self.screen_ready(window, cx) => {
                self.report("first screen", cx);
                self.phase = Phase::Scrolling;
            }
            Phase::Scrolling => {
                let offset = self.scroll.offset();
                let bottom = -self.scroll.max_offset().height;
                let next = (offset.y - window.viewport_size().height).max(bottom);
                self.scroll.set_offset(point(offset.x, next));
                if offset.y <= bottom {
                    self.phase = Phase::LastScreen;
                }
            }
            Phase::LastScreen if self.screen_ready(window, cx) => {
                self.report("scrolled to the end", cx);
                self.phase = Phase::Done;
                cx.quit();
            }
            _ => {}
        }
        if !matches!(self.phase, Phase::Done) {
            window.request_animation_frame();
        }

        let covers = self.pictures.iter().map(|path| {
            let cover = img(path.clone())
                .w(px(COVER.0))
                .h(px(COVER.1))
                .object_fit(ObjectFit::Cover);
            match &self.full {
                Some(cache) => cover.image_cache(cache),
                None => cover,
            }
        });
        div()
            .id("grid")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(skaera::rgb(0x1e1e22))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(GAP))
                    .p(px(GAP))
                    .children(covers),
            )
    }
}

fn main() {
    // First: the pictures are decoded in sandboxed workers, which are this
    // program started again. `SKAERA_NO_SANDBOX=1` decodes in-process.
    skaera::sandbox::dispatch();
    env_logger::init();
    let args: Vec<String> = std::env::args().collect();
    let full = args.iter().any(|arg| arg == "--full");
    let count = args
        .iter()
        .position(|arg| arg == "--count")
        .and_then(|index| args.get(index + 1))
        .and_then(|count| count.parse().ok())
        .unwrap_or(400);
    if let Some(workers) = args
        .iter()
        .position(|arg| arg == "--workers")
        .and_then(|index| args.get(index + 1))
        .and_then(|workers| workers.parse().ok())
    {
        skaera::sandbox::set_limits(skaera::sandbox::Limits {
            workers,
            ..Default::default()
        });
    }

    let made = Instant::now();
    let pictures = pictures(count);
    eprintln!(
        "{count} pictures ready in {:.1} s ({})",
        made.elapsed().as_secs_f64(),
        if full {
            "full-size image cache"
        } else {
            "shared loader"
        }
    );

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let started = Instant::now();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |_, cx| {
                let full = full.then(|| RetainAllImageCache::new(cx));
                cx.new(|_| Grid {
                    pictures,
                    full,
                    scroll: ScrollHandle::new(),
                    started,
                    phase: Phase::FirstScreen,
                    frames: 0,
                })
            },
        )
        .unwrap();
        cx.activate(true);
        // Don't hang if something never finishes.
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(300))
                .await;
            eprintln!("gave up after 300 s");
            cx.update(|cx| cx.quit()).ok();
        })
        .detach();
    });
}
