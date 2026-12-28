//! Apple's emoji, drawn by Core Text. The font's pictures are in a format of
//! Apple's own on iOS (`emjc`, in the `sbix` table), which swash doesn't read:
//! it gave nothing, so an emoji took its room and wasn't seen. This can go if
//! swash comes to read them.

use cosmic_text::{SwashContent, SwashImage};
use parking_lot::Mutex;
use std::{
    ffi::c_void,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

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
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        path: *const u8,
        length: isize,
        is_folder: u8,
    ) -> *const c_void;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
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
    fn CTFontManagerCreateFontDescriptorsFromURL(file: *const c_void) -> *const c_void;
    fn CTFontCreateWithFontDescriptor(
        descriptor: *const c_void,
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

// SAFETY: a Core Text font can be used on any thread.
unsafe impl Send for Owned {}

/// The font at the sizes last drawn, by its file, index and size. Opening it takes far
/// longer than drawing from it, and each new emoji did.
static OPEN: Mutex<Vec<((PathBuf, u32, u32), Owned)>> = Mutex::new(Vec::new());
const MOST_OPEN: usize = 8;

/// The device pixels in a point on an iPhone.
const SCALE: f32 = 3.;

/// How much larger than the letters round it iOS draws an emoji, at `size` device pixels
/// to the em: by a quarter up to 16 points, and by less and less up to 24.
pub(super) fn larger(size: f32) -> f32 {
    1. + 0.25 * ((24. - size / SCALE) / 8.).clamp(0., 1.)
}

/// Whether the font called `name` is Apple's emoji.
pub(super) fn draws(name: &str) -> bool {
    name.starts_with(NAME)
}

/// The font in `file`, its `index`th, `size` device pixels to the em. Asked for
/// by name, Core Text gave another copy, whose glyphs are numbered otherwise:
/// one emoji was drawn as another.
fn font(file: &Path, index: u32, size: f32) -> Option<Owned> {
    let path = file.as_os_str().as_bytes();
    // SAFETY: the functions' own types. The path is as long as it's said to
    // be, and what's in the array is used while the array is there.
    unsafe {
        let url = Owned::new(CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            path.as_ptr(),
            path.len() as isize,
            0,
        ))?;
        let fonts = Owned::new(CTFontManagerCreateFontDescriptorsFromURL(url.0))?;
        let last = CFArrayGetCount(fonts.0) - 1;
        if last < 0 {
            return None;
        }
        let descriptor = CFArrayGetValueAtIndex(fonts.0, (index as isize).min(last));
        Owned::new(CTFontCreateWithFontDescriptor(
            descriptor,
            size.into(),
            std::ptr::null(),
        ))
    }
}

/// The glyph of Apple's emoji in `file`, `size` device pixels to the em, as
/// swash gives a colour glyph: RGBA, not premultiplied.
pub(super) fn image(file: &Path, index: u32, glyph: u16, size: f32) -> Option<SwashImage> {
    /// RGBA in memory, premultiplied: a context draws in no other way.
    const RGBA: u32 = (4 << 12) | 1;

    let key = (file.to_owned(), index, size.to_bits());
    let mut open = OPEN.lock();
    if !open.iter().any(|(there, _)| *there == key) {
        let font = font(file, index, size)?;
        if open.len() == MOST_OPEN {
            open.remove(0);
        }
        open.push((key.clone(), font));
    }
    let (_, font) = open.iter().find(|(there, _)| *there == key)?;
    let mut rect = Rect::default();
    // SAFETY: the function's own types, with one glyph and one rectangle, as
    // it's told.
    unsafe {
        CTFontGetBoundingRectsForGlyphs(font.0, 0, &glyph, &mut rect, 1);
    }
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
