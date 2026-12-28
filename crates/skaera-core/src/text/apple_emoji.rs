//! Apple's emoji, drawn by Core Text. The font's pictures are in a format of
//! Apple's own on iOS (`emjc`, in the `sbix` table), which swash doesn't read:
//! it gave nothing, so an emoji took its room and wasn't seen. This can go if
//! swash comes to read them.

use cosmic_text::{SwashContent, SwashImage};
use std::ffi::{c_char, c_void};

/// What the font's PostScript name starts with.
const NAME: &str = "AppleColorEmoji";

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    origin: Point,
    width: f64,
    height: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *const c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *const c_void,
        info: u32,
    ) -> *const c_void;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontCreateWithName(
        name: *const c_void,
        size: f64,
        matrix: *const c_void,
    ) -> *const c_void;
    fn CTFontGetBoundingRectsForGlyphs(
        font: *const c_void,
        orientation: u32,
        glyphs: *const u16,
        rects: *mut Rect,
        count: isize,
    ) -> Rect;
    fn CTFontDrawGlyphs(
        font: *const c_void,
        glyphs: *const u16,
        positions: *const Point,
        count: usize,
        context: *const c_void,
    );
}

/// Something Core Foundation counts the uses of, let go of when dropped.
struct Owned(*const c_void);

impl Owned {
    fn new(object: *const c_void) -> Option<Owned> {
        (!object.is_null()).then_some(Owned(object))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: it came from a function that gives its caller a use of it,
        // and isn't null.
        unsafe { CFRelease(self.0) }
    }
}

/// Whether the font called `name` is Apple's emoji.
pub(super) fn draws(name: &str) -> bool {
    name.starts_with(NAME)
}

/// The glyph of Apple's emoji, `size` device pixels to the em, as swash gives
/// a colour glyph: RGBA, not premultiplied.
pub(super) fn image(glyph: u16, size: f32) -> Option<SwashImage> {
    /// UTF-8.
    const ENCODING: u32 = 0x0800_0100;
    /// RGBA in memory, premultiplied: a context draws in no other way.
    const RGBA: u32 = (4 << 12) | 1;

    let mut rect = Rect::default();
    // SAFETY: the functions' own types; the name ends in a zero, and one glyph
    // and one rectangle are what's said to be there.
    let font = unsafe {
        let name = c"AppleColorEmoji";
        let name = Owned::new(CFStringCreateWithCString(
            std::ptr::null(),
            name.as_ptr(),
            ENCODING,
        ))?;
        let font = Owned::new(CTFontCreateWithName(
            name.0,
            size.into(),
            std::ptr::null(),
        ))?;
        CTFontGetBoundingRectsForGlyphs(font.0, 0, &glyph, &mut rect, 1);
        font
    };
    let (left, bottom) = (rect.origin.x.floor(), rect.origin.y.floor());
    let width = ((rect.origin.x + rect.width).ceil() - left) as usize;
    let height = ((rect.origin.y + rect.height).ceil() - bottom) as usize;

    let mut image = SwashImage::new();
    image.content = SwashContent::Color;
    image.placement.left = left as i32;
    image.placement.top = bottom as i32 + height as i32;
    image.placement.width = width as u32;
    image.placement.height = height as u32;
    image.data = vec![0; width * height * 4];
    if image.data.is_empty() {
        return Some(image);
    }
    // SAFETY: as above. The context draws in `image.data`, which has the size
    // it's told and outlives it.
    unsafe {
        let space = Owned::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        let context = Owned::new(CGBitmapContextCreate(
            image.data.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            space.0,
            RGBA,
        ))?;
        let at = Point {
            x: -left,
            y: -bottom,
        };
        CTFontDrawGlyphs(font.0, &glyph, &at, 1, context.0);
    }
    for pixel in image.data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 {
            for part in &mut pixel[..3] {
                *part = ((u32::from(*part) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    Some(image)
}
