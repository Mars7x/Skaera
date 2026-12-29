//! What changed on screen from one frame to the next, for the compositor
//! (`wl_surface.damage_buffer`).
//!
//! Every frame is still drawn whole; this only works out which parts of it
//! can differ from the frame before. Each primitive the scene draws is
//! hashed with everything that decides how it looks (its draw order
//! included) and given the rectangle it can touch. A primitive in one frame
//! and not the other damages its rectangle. Another process's frame
//! (`PaintSurface`) is always damaged, as its content changes without the
//! scene changing, and a backdrop blur over any damage is damaged whole, as
//! it shows what's beneath it.

use skaera_core::collections::FxHasher;
use skaera_core::platform::{
    Backdrop, MonochromeSprite, PaintSurface, PolychromeSprite, PrimitiveBatch, Quad, Scene, Shadow,
};
use skaera_core::{
    Bounds, ContentMask, DevicePixels, Path, ScaledPixels, TransformationMatrix, point, size,
};
use std::hash::Hasher;

/// More rectangles than this are merged into their union.
const MAX_RECTS: usize = 16;

/// A rectangle of the frame, in whole pixels: x, y, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    /// `bounds` rounded out, and a pixel more each way for antialiasing.
    fn around(bounds: &Bounds<ScaledPixels>) -> Self {
        Self {
            x0: bounds.origin.x.0.floor() as i32 - 1,
            y0: bounds.origin.y.0.floor() as i32 - 1,
            x1: (bounds.origin.x.0 + bounds.size.width.0).ceil() as i32 + 1,
            y1: (bounds.origin.y.0 + bounds.size.height.0).ceil() as i32 + 1,
        }
    }

    fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    fn intersect(&self, other: &Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    fn union(&self, other: &Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    fn intersects(&self, other: &Self) -> bool {
        !self.intersect(other).is_empty()
    }

    fn to_bounds(self) -> Bounds<DevicePixels> {
        Bounds {
            origin: skaera_core::point(DevicePixels(self.x0), DevicePixels(self.y0)),
            size: skaera_core::size(
                DevicePixels(self.x1 - self.x0),
                DevicePixels(self.y1 - self.y0),
            ),
        }
    }
}

/// The damage between frames (`BladeRenderer::take_damage`).
#[derive(Default)]
pub(crate) struct Damage {
    /// The last frame's primitives: their hashes, sorted, and rectangles.
    previous: Vec<(u64, Rect)>,
    /// Damage not yet taken, or None when it's the whole frame.
    pending: Option<Vec<Rect>>,
}

impl Damage {
    pub(crate) fn new() -> Self {
        Self {
            previous: Vec::new(),
            pending: None,
        }
    }

    /// The next frame is damaged whole: the first, or after a change to
    /// the frames themselves (size, format, transparency, output).
    pub(crate) fn whole(&mut self) {
        self.pending = None;
    }

    /// Notes a frame drawn from `scene`, `width` × `height` pixels.
    pub(crate) fn frame(&mut self, scene: &Scene, width: u32, height: u32) {
        let frame = Rect {
            x0: 0,
            y0: 0,
            x1: width as i32,
            y1: height as i32,
        };
        let (mut current, backdrops) = primitives(scene);
        current.retain(|(_, rect)| rect.intersects(&frame));
        current.sort_unstable_by_key(|(hash, _)| *hash);
        let mut changed = diff(&self.previous, &current);
        // A backdrop over damage shows it blurred: damaged whole. One
        // backdrop can lie over another's damage, so again until nothing
        // more is added.
        let mut added = true;
        let mut backdrops: Vec<Rect> = backdrops;
        while added {
            added = false;
            backdrops.retain(|backdrop| {
                let over = changed.iter().any(|rect| rect.intersects(backdrop));
                if over {
                    changed.push(*backdrop);
                    added = true;
                }
                !over
            });
        }
        self.previous = current;
        if let Some(pending) = &mut self.pending {
            pending.extend(
                changed
                    .iter()
                    .map(|rect| rect.intersect(&frame))
                    .filter(|rect| !rect.is_empty()),
            );
            if pending.len() > MAX_RECTS {
                let union = pending.iter().copied().reduce(|a, b| a.union(&b));
                *pending = union.into_iter().collect();
            }
        }
    }

    /// The damage since the last call, within a `width` × `height` frame,
    /// and none from here.
    pub(crate) fn take(&mut self, width: u32, height: u32) -> Vec<Bounds<DevicePixels>> {
        let rects = self.pending.replace(Vec::new()).unwrap_or_else(|| {
            vec![Rect {
                x0: 0,
                y0: 0,
                x1: width as i32,
                y1: height as i32,
            }]
        });
        rects.into_iter().map(Rect::to_bounds).collect()
    }
}

/// What's in one sorted list and not the other (counting repeats).
fn diff(previous: &[(u64, Rect)], current: &[(u64, Rect)]) -> Vec<Rect> {
    let mut changed = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < previous.len() && j < current.len() {
        let (a, b) = (&previous[i], &current[j]);
        match a.0.cmp(&b.0) {
            std::cmp::Ordering::Less => {
                changed.push(a.1);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                changed.push(b.1);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    changed.extend(previous[i..].iter().map(|(_, rect)| *rect));
    changed.extend(current[j..].iter().map(|(_, rect)| *rect));
    changed
}

/// Every primitive's hash and rectangle, and the backdrops' rectangles.
fn primitives(scene: &Scene) -> (Vec<(u64, Rect)>, Vec<Rect>) {
    let mut all = Vec::new();
    let mut backdrops = Vec::new();
    for batch in scene.batches() {
        match batch {
            PrimitiveBatch::Quads(quads) => {
                all.extend(
                    quads
                        .iter()
                        .map(|quad| (hash_pod(quad, 1), quad_rect(quad))),
                );
            }
            PrimitiveBatch::Shadows(shadows) => {
                all.extend(
                    shadows
                        .iter()
                        .map(|shadow| (hash_pod(shadow, 2), shadow_rect(shadow))),
                );
            }
            PrimitiveBatch::Underlines(underlines) => all.extend(
                underlines
                    .iter()
                    .map(|line| (hash_pod(line, 3), clipped(&line.bounds, &line.content_mask))),
            ),
            PrimitiveBatch::MonochromeSprites { sprites, .. } => {
                all.extend(
                    sprites
                        .iter()
                        .map(|sprite| (hash_pod(sprite, 4), mono_rect(sprite))),
                );
            }
            PrimitiveBatch::PolychromeSprites { sprites, .. } => {
                all.extend(sprites.iter().map(|sprite| {
                    (
                        poly_hash(sprite),
                        clipped(&sprite.bounds, &sprite.content_mask),
                    )
                }))
            }
            PrimitiveBatch::Paths(paths) => all.extend(
                paths
                    .iter()
                    .map(|path| (path_hash(path), Rect::around(&path.clipped_bounds()))),
            ),
            PrimitiveBatch::Surfaces(surfaces_batch) => {
                // Never the same twice: always damaged.
                all.extend(surfaces_batch.iter().map(|surface: &PaintSurface| {
                    let mut hasher = FxHasher::default();
                    hasher.write_u8(8);
                    hasher.write_u64(unique());
                    (
                        hasher.finish(),
                        clipped(&surface.bounds, &surface.content_mask),
                    )
                }));
            }
            PrimitiveBatch::Backdrops(batch) => {
                for backdrop in batch {
                    let rect = clipped(&backdrop.bounds, &backdrop.content_mask);
                    all.push((backdrop_hash(backdrop), rect));
                    backdrops.push(rect);
                }
            }
        }
    }
    (all, backdrops)
}

/// A value that differs from call to call, so a surface's hash never
/// matches the last frame's.
fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn clipped(bounds: &Bounds<ScaledPixels>, mask: &ContentMask<ScaledPixels>) -> Rect {
    Rect::around(bounds).intersect(&Rect::around(&mask.bounds))
}

fn quad_rect(quad: &Quad) -> Rect {
    clipped(&quad.bounds, &quad.content_mask)
}

fn shadow_rect(shadow: &Shadow) -> Rect {
    // The shaders draw a shadow three deviations past its rectangle: its
    // blur radius is CSS's, twice the deviation (`shadow_sigma`).
    let margin = 1.5 * shadow.blur_radius.0.max(0.);
    let mut bounds = shadow.bounds;
    bounds.origin.x.0 -= margin;
    bounds.origin.y.0 -= margin;
    bounds.size.width.0 += 2. * margin;
    bounds.size.height.0 += 2. * margin;
    clipped(&bounds, &shadow.content_mask)
}

/// What's round `bounds` once `by` has turned or scaled it.
fn turned(bounds: &Bounds<ScaledPixels>, by: &TransformationMatrix) -> Bounds<ScaledPixels> {
    let ([[a, b], [c, d]], [x, y]) = (by.rotation_scale, by.translation);
    let centre = bounds.center();
    let (wide, tall) = (bounds.size.width.0 / 2., bounds.size.height.0 / 2.);
    let half = size(
        ScaledPixels(a.abs() * wide + b.abs() * tall),
        ScaledPixels(c.abs() * wide + d.abs() * tall),
    );
    let to = point(
        ScaledPixels(a * centre.x.0 + b * centre.y.0 + x),
        ScaledPixels(c * centre.x.0 + d * centre.y.0 + y),
    );
    Bounds::from_corners(
        point(to.x - half.width, to.y - half.height),
        point(to.x + half.width, to.y + half.height),
    )
}

fn mono_rect(sprite: &MonochromeSprite) -> Rect {
    if sprite.transformation == TransformationMatrix::unit() {
        clipped(&sprite.bounds, &sprite.content_mask)
    } else {
        clipped(&turned(&sprite.bounds, &sprite.transformation), &sprite.content_mask)
    }
}

/// A hash of `value`'s bytes, with `kind` so different primitives with the
/// same bytes differ.
///
/// For the primitives laid out as the shaders' structs (`Quad`, `Shadow`,
/// `Underline`, `MonochromeSprite`): `repr(C)` and made only of 4-byte
/// fields (f32, u32, i32 and `repr(C)` field-less enums, nested), so they
/// have no padding and every byte is initialized.
fn hash_pod<T>(value: &T, kind: u8) -> u64 {
    let bytes = unsafe {
        std::slice::from_raw_parts((value as *const T).cast::<u8>(), std::mem::size_of::<T>())
    };
    let mut hasher = FxHasher::default();
    hasher.write_u8(kind);
    hasher.write(bytes);
    hasher.finish()
}

fn write_bounds(hasher: &mut FxHasher, bounds: &Bounds<ScaledPixels>) {
    for v in [
        bounds.origin.x.0,
        bounds.origin.y.0,
        bounds.size.width.0,
        bounds.size.height.0,
    ] {
        hasher.write_u32(v.to_bits());
    }
}

fn write_mask(hasher: &mut FxHasher, mask: &ContentMask<ScaledPixels>) {
    write_bounds(hasher, &mask.bounds);
    write_bounds(hasher, &mask.corner_bounds);
    let r = &mask.corner_radii;
    for v in [r.top_left, r.top_right, r.bottom_right, r.bottom_left] {
        hasher.write_u32(v.0.to_bits());
    }
}

/// Field by field: its `grayscale` is a `bool`, padded.
fn poly_hash(sprite: &PolychromeSprite) -> u64 {
    let mut hasher = FxHasher::default();
    hasher.write_u8(5);
    hasher.write_u32(sprite.order);
    hasher.write_u32(sprite.hdr_peak.to_bits());
    hasher.write_u8(sprite.grayscale as u8);
    hasher.write_u32(sprite.angle.to_bits());
    hasher.write_u32(sprite.opacity.to_bits());
    write_bounds(&mut hasher, &sprite.bounds);
    write_mask(&mut hasher, &sprite.content_mask);
    let r = &sprite.corner_radii;
    for v in [r.top_left, r.top_right, r.bottom_right, r.bottom_left] {
        hasher.write_u32(v.0.to_bits());
    }
    hasher.write(&hash_pod(&sprite.tile, 0).to_le_bytes());
    hasher.finish()
}

fn path_hash(path: &Path<ScaledPixels>) -> u64 {
    let mut hasher = FxHasher::default();
    hasher.write_u8(6);
    hasher.write_u32(path.order());
    write_bounds(&mut hasher, path.bounds());
    write_mask(&mut hasher, path.content_mask());
    // `Background` is `repr(C)` of 4-byte fields too.
    for (vertices, color) in path.fills() {
        hasher.write_usize(vertices.end);
        hasher.write_u64(hash_pod(color, 0));
    }
    // Two to a word: a drawing can have thousands.
    let pair = |a: f32, b: f32| u64::from(a.to_bits()) << 32 | u64::from(b.to_bits());
    for vertex in path.vertices() {
        hasher.write_u64(pair(vertex.xy_position.x.0, vertex.xy_position.y.0));
        hasher.write_u64(pair(vertex.st_position.x, vertex.st_position.y));
    }
    hasher.finish()
}

fn backdrop_hash(backdrop: &Backdrop) -> u64 {
    let mut hasher = FxHasher::default();
    hasher.write_u8(7);
    hasher.write_u32(backdrop.order);
    hasher.write_u32(backdrop.blur_radius.0.to_bits());
    write_bounds(&mut hasher, &backdrop.bounds);
    write_mask(&mut hasher, &backdrop.content_mask);
    let r = &backdrop.corner_radii;
    for v in [r.top_left, r.top_right, r.bottom_right, r.bottom_left] {
        hasher.write_u32(v.0.to_bits());
    }
    hasher.write_u32(backdrop.opacity.to_bits());
    hasher.write_u32(backdrop.saturation.to_bits());
    hasher.write_u32(backdrop.dither.to_bits());
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    #[test]
    fn what_is_in_one_frame_only_is_damaged() {
        let a = (1, rect(0, 0, 10, 10));
        let b = (2, rect(20, 20, 30, 30));
        let c = (3, rect(40, 40, 50, 50));
        assert_eq!(diff(&[a, b], &[a, b]), vec![]);
        assert_eq!(diff(&[a, b], &[a, c]), vec![b.1, c.1]);
        // A repeat counts: one of two the same gone is damage.
        assert_eq!(diff(&[a, a], &[a]), vec![a.1]);
    }

    #[test]
    fn the_first_frame_is_damaged_whole_then_only_what_changed() {
        let mut damage = Damage::new();
        let scene = Scene::default();
        damage.frame(&scene, 100, 50);
        assert_eq!(damage.take(100, 50), vec![rect(0, 0, 100, 50).to_bounds()]);
        damage.frame(&scene, 100, 50);
        assert_eq!(damage.take(100, 50), vec![]);
        damage.whole();
        damage.frame(&scene, 100, 50);
        assert_eq!(damage.take(100, 50).len(), 1);
    }

    #[test]
    fn what_is_turned_is_damaged_as_far_as_its_corners_reach() {
        let bounds = Bounds {
            origin: point(ScaledPixels(10.), ScaledPixels(20.)),
            size: size(ScaledPixels(8.), ScaledPixels(2.)),
        };
        // A quarter round about the origin.
        let quarter = TransformationMatrix {
            rotation_scale: [[0., -1.], [1., 0.]],
            translation: [100., 0.],
        };
        let to = turned(&bounds, &quarter);
        assert_eq!((to.origin.x.0, to.origin.y.0), (78., 10.));
        assert_eq!((to.size.width.0, to.size.height.0), (2., 8.));
    }

    #[test]
    fn rects_round_out_with_a_pixel_for_antialiasing() {
        let bounds = Bounds {
            origin: skaera_core::point(ScaledPixels(1.5), ScaledPixels(2.)),
            size: skaera_core::size(ScaledPixels(3.), ScaledPixels(4.)),
        };
        assert_eq!(Rect::around(&bounds), rect(0, 1, 6, 7));
    }
}
