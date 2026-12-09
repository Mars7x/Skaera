//! Backdrop blur ("frosted glass", CSS `backdrop-filter: blur()`).
//!
//! As the Filter Effects 2 draft specifies, a backdrop's input is what's
//! painted beneath its *clipped border box* (bounds and content mask), and the
//! Gaussian reads past that box's edges in mirror edge mode. Content outside
//! the element never bleeds in, and nothing outside it needs to be read.
//!
//! A batch of backdrops (one draw order, one blur radius: disjoint boxes) is
//! drawn in four steps, between two halves of the main render pass, the way
//! paths leave it for their intermediate texture:
//!
//! 1. **Copy** each box, rounded out to whole pixels, out of the frame into
//!    a scratch atlas (shelf-packed, aligned so every downsampled level lands
//!    on whole texels). The copy is kept unchanged: the final step mixes it
//!    with the blurred one for antialiased edges and opacity.
//! 2. **Downsample** `levels` times by two with the dual-Kawase down filter
//!    (a 4×4-texel tent from five bilinear samples).
//! 3. **Blur** the smallest level with a separable Gaussian, horizontal then
//!    vertical, whose standard deviation is what is left of the radius.
//! 4. **Draw** each backdrop as a quad in the resumed main pass: the blurred
//!    copy where the rounded box covers a pixel, the unblurred copy mixed in
//!    by the rest of the coverage and the opacity, written without blending.
//!
//! Every blur pass draws one instanced quad per box and mirrors its samples
//! at that box's edges, so a batch costs one copy and `levels + 2` small
//! passes however many backdrops it holds, and the work follows the blurred
//! area, not the window. Frames without backdrops do none of this, and the
//! scratch textures are released after a while without them.

use super::renderer::{PodBounds, PodContentMask};
use blade_graphics as gpu;
use bytemuck::{Pod, Zeroable};
use skaero_core::platform::Backdrop;
use skaero_core::{Bounds, ScaledPixels};

/// Downsample at most 2^5 = 32 times; wider blurs widen the Gaussian.
pub(crate) const MAX_LEVELS: u32 = 5;
/// The Gaussian samples at most this many texels on either side.
const MAX_TAPS: f32 = 32.0;
/// Shelves are at most this wide, unless a box is wider.
const ATLAS_WIDTH: u32 = 2048;
/// A batch needing a taller atlas is blurred in several parts.
const MAX_ATLAS_HEIGHT: u32 = 4096;
/// Scratch textures grow in steps of this many texels.
const GROWTH: u32 = 128;
/// Drawn frames without backdrops before the scratch textures are freed.
const IDLE_FRAMES: u32 = 120;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct BlurParams {
    pub src_size: [f32; 2],
    pub dst_size: [f32; 2],
    pub direction: [f32; 2],
    pub src_scale: f32,
    pub dst_scale: f32,
    pub sigma: f32,
    pub taps: u32,
    pub pad: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct BackdropParams {
    /// The blurred texture's size, in texels.
    pub texture_size: [f32; 2],
    /// The blurred level's scale, 1 / 2^levels.
    pub scale: f32,
    pub pad: u32,
}

/// A box in the scratch atlas, in level-0 texels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct BlurRegion {
    pub origin: [f32; 2],
    pub size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct BackdropInstance {
    pub bounds: PodBounds,
    pub content_mask: PodContentMask,
    pub corner_radii: [f32; 4],
    /// Where the copied box starts in the frame...
    pub frame_origin: [f32; 2],
    /// ...and in the level-0 atlas.
    pub atlas_origin: [f32; 2],
    pub region_size: [f32; 2],
    pub opacity: f32,
    pub pad: u32,
}

/// An integer rectangle in frame or atlas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// How (part of) a batch of backdrops is blurred.
#[derive(Debug, PartialEq)]
pub(crate) struct BlurPlan {
    /// Times to halve the copy before the Gaussian.
    pub levels: u32,
    /// The Gaussian's standard deviation at the smallest level, in texels.
    pub sigma: f32,
    pub taps: u32,
    /// Each drawn backdrop's index in the batch, its box in the frame and
    /// where that goes in the atlas.
    pub boxes: Vec<(usize, Rect, Rect)>,
    /// The level-0 atlas size the boxes need.
    pub atlas_size: (u32, u32),
}

/// Downsampling steps for a blur radius: enough that the Gaussian left at
/// the smallest level has a standard deviation of 2–4 texels.
pub(crate) fn blur_levels(blur_radius: f32) -> u32 {
    if blur_radius < 4.0 {
        0
    } else {
        ((blur_radius / 2.0).log2().floor() as u32).min(MAX_LEVELS)
    }
}

/// A backdrop's clipped border box, rounded out to whole pixels and clamped
/// to the frame, or `None` when nothing of it is visible.
fn backdrop_box(backdrop: &Backdrop, frame_width: u32, frame_height: u32) -> Option<Rect> {
    let frame = Bounds {
        origin: Default::default(),
        size: skaero_core::size(
            ScaledPixels(frame_width as f32),
            ScaledPixels(frame_height as f32),
        ),
    };
    let visible = backdrop
        .bounds
        .intersect(&backdrop.content_mask.bounds)
        .intersect(&frame);
    if visible.is_empty() {
        return None;
    }
    let x = visible.origin.x.0.floor().max(0.) as u32;
    let y = visible.origin.y.0.floor().max(0.) as u32;
    let right = (visible.bottom_right().x.0.ceil() as u32).min(frame_width);
    let bottom = (visible.bottom_right().y.0.ceil() as u32).min(frame_height);
    (right > x && bottom > y).then(|| Rect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}

/// Plans blurring a leading part of `backdrops`, which share one blur radius
/// and draw order. Returns how many backdrops it covers (at least one), and
/// the plan, if any of them is visible.
pub(crate) fn plan(
    backdrops: &[Backdrop],
    frame_width: u32,
    frame_height: u32,
) -> (usize, Option<BlurPlan>) {
    let Some(first) = backdrops.first() else {
        return (0, None);
    };
    let blur_radius = first.blur_radius.0;
    let boxes: Vec<(usize, Rect)> = backdrops
        .iter()
        .enumerate()
        .filter_map(|(i, b)| Some((i, backdrop_box(b, frame_width, frame_height)?)))
        .collect();
    if boxes.is_empty() {
        return (backdrops.len(), None);
    }

    // Downsample no further than leaves the smallest box 4 texels across,
    // so its mirrored edges stay where they are.
    let smallest = boxes.iter().map(|(_, r)| r.w.min(r.h)).min().unwrap();
    let size_levels = (smallest / 4).max(1).ilog2();
    let levels = blur_levels(blur_radius).min(size_levels);
    let scale = (1u32 << levels) as f32;
    let low_sigma = blur_radius / scale;
    // Downsampling (a 4×4 tent per step) and the final bilinear upsample
    // blur too, by about 0.25 and 1/6 texel² at the smallest level; take
    // that out of the Gaussian.
    let spent = if levels > 0 { 0.25 + 1.0 / 6.0 } else { 0.0 };
    let sigma = (low_sigma * low_sigma - spent).max(0.25).sqrt();
    let taps = (3.0 * sigma).ceil().min(MAX_TAPS) as u32;

    // Shelf-pack in batch order, so a batch too big for one atlas splits
    // into leading parts.
    let align = 1u32 << levels;
    let aligned = |n: u32| n.div_ceil(align) * align;
    let width = boxes
        .iter()
        .map(|(_, r)| aligned(r.w))
        .max()
        .unwrap()
        .max(ATLAS_WIDTH.min(boxes.iter().map(|(_, r)| aligned(r.w)).sum()));
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    let mut planned = Vec::with_capacity(boxes.len());
    let mut consumed = backdrops.len();
    for (index, rect) in boxes {
        let (w, h) = (aligned(rect.w), aligned(rect.h));
        if x + w > width {
            y += shelf;
            x = 0;
            shelf = 0;
        }
        if !planned.is_empty() && y + h > MAX_ATLAS_HEIGHT {
            consumed = index;
            break;
        }
        planned.push((
            index,
            rect,
            Rect {
                x,
                y,
                w: rect.w,
                h: rect.h,
            },
        ));
        x += w;
        shelf = shelf.max(h);
    }
    (
        consumed,
        Some(BlurPlan {
            levels,
            sigma,
            taps,
            boxes: planned,
            atlas_size: (width, y + shelf),
        }),
    )
}

struct Level {
    texture: gpu::Texture,
    view: gpu::TextureView,
    size: gpu::Extent,
}

/// What a scratch texture is for.
#[derive(Clone, Copy)]
enum Role {
    /// Level 0 is the unblurred copy; the rest are its downsamples (and the
    /// blurred result, written back over the smallest).
    Down,
    /// The Gaussian's horizontal pass, at the smallest level.
    Horizontal,
    /// The blurred result when nothing was downsampled (it can't go over
    /// the copy, which is still needed).
    Blurred,
}

/// The blur's working textures' format: half floats, so the passes don't
/// round to 8 bits between them, which banded soft gradients (a blur of a
/// smooth backdrop came out in steps). The copy of the frame keeps the
/// frame's format, as it's copied from it.
pub(crate) const SCRATCH_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba16Float;

/// Scratch textures, each made on first use at the size it needs, kept
/// across frames, and grown (never per frame) when a bigger atlas comes.
pub(crate) struct BackdropTextures {
    format: gpu::TextureFormat,
    down: Vec<Option<Level>>,
    horizontal: Vec<Option<Level>>,
    blurred: Option<Level>,
    /// Textures replaced this frame, destroyed once the GPU is done with it.
    retired: Vec<Level>,
    /// Textures replaced last frame.
    retired_before: Vec<Level>,
    idle_frames: u32,
    used: bool,
}

impl BackdropTextures {
    pub(crate) fn new(format: gpu::TextureFormat) -> Self {
        let levels = MAX_LEVELS as usize + 1;
        Self {
            format,
            down: (0..levels).map(|_| None).collect(),
            horizontal: (0..levels).map(|_| None).collect(),
            blurred: None,
            retired: Vec::new(),
            retired_before: Vec::new(),
            idle_frames: 0,
            used: false,
        }
    }

    /// Makes sure the textures `plan` needs exist and are big enough,
    /// recording any new ones' initialization.
    pub(crate) fn prepare(
        &mut self,
        gpu: &gpu::Context,
        encoder: &mut gpu::CommandEncoder,
        plan: &BlurPlan,
    ) {
        self.used = true;
        let (width, height) = plan.atlas_size;
        for level in 0..=plan.levels {
            self.ensure(gpu, encoder, Role::Down, level, width, height);
        }
        self.ensure(gpu, encoder, Role::Horizontal, plan.levels, width, height);
        if plan.levels == 0 {
            self.ensure(gpu, encoder, Role::Blurred, 0, width, height);
        }
    }

    fn ensure(
        &mut self,
        gpu: &gpu::Context,
        encoder: &mut gpu::CommandEncoder,
        role: Role,
        level: u32,
        width: u32,
        height: u32,
    ) {
        let want = (
            width.div_ceil(1 << level).max(1),
            height.div_ceil(1 << level).max(1),
        );
        let format = match (role, level) {
            (Role::Down, 0) => self.format,
            _ => SCRATCH_FORMAT,
        };
        let slot = match role {
            Role::Down => &mut self.down[level as usize],
            Role::Horizontal => &mut self.horizontal[level as usize],
            Role::Blurred => &mut self.blurred,
        };
        if let Some(existing) = slot
            && existing.size.width >= want.0
            && existing.size.height >= want.1
        {
            return;
        }
        let old = slot.take();
        let grow = |want: u32, old: u32| want.max(old).div_ceil(GROWTH) * GROWTH;
        let size = gpu::Extent {
            width: grow(want.0, old.as_ref().map_or(0, |l| l.size.width)),
            height: grow(want.1, old.as_ref().map_or(0, |l| l.size.height)),
            depth: 1,
        };
        self.retired.extend(old);
        // The copy is only copied into and sampled; the rest are drawn into
        // and sampled.
        let usage = match (role, level) {
            (Role::Down, 0) => gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE,
            _ => gpu::TextureUsage::TARGET | gpu::TextureUsage::RESOURCE,
        };
        let name = "backdrop scratch";
        let texture = gpu.create_texture(gpu::TextureDesc {
            name,
            format,
            size,
            array_layer_count: 1,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            usage,
            external: None,
        });
        let view = gpu.create_texture_view(
            texture,
            gpu::TextureViewDesc {
                name,
                format,
                dimension: gpu::ViewDimension::D2,
                subresources: &Default::default(),
            },
        );
        encoder.init_texture(texture);
        let slot = match role {
            Role::Down => &mut self.down[level as usize],
            Role::Horizontal => &mut self.horizontal[level as usize],
            Role::Blurred => &mut self.blurred,
        };
        *slot = Some(Level {
            texture,
            view,
            size,
        });
    }

    fn get(&self, role: Role, level: u32) -> &Level {
        match role {
            Role::Down => &self.down[level as usize],
            Role::Horizontal => &self.horizontal[level as usize],
            Role::Blurred => &self.blurred,
        }
        .as_ref()
        .expect("backdrop textures are prepared")
    }

    /// The unblurred copy.
    pub(crate) fn copy(&self) -> (gpu::Texture, gpu::TextureView) {
        let level = self.get(Role::Down, 0);
        (level.texture, level.view)
    }

    /// A downsampled level (0 is the copy).
    pub(crate) fn down(&self, level: u32) -> (gpu::TextureView, gpu::Extent) {
        let level = self.get(Role::Down, level);
        (level.view, level.size)
    }

    /// The Gaussian's horizontal pass at `level`.
    pub(crate) fn horizontal(&self, level: u32) -> (gpu::TextureView, gpu::Extent) {
        let level = self.get(Role::Horizontal, level);
        (level.view, level.size)
    }

    /// Where the blurred result goes for a plan with `levels` downsamples.
    pub(crate) fn blurred(&self, levels: u32) -> (gpu::TextureView, gpu::Extent) {
        let level = if levels == 0 {
            self.get(Role::Blurred, 0)
        } else {
            self.get(Role::Down, levels)
        };
        (level.view, level.size)
    }

    fn take_all(&mut self) -> Vec<Level> {
        self.down
            .iter_mut()
            .chain(self.horizontal.iter_mut())
            .chain(std::iter::once(&mut self.blurred))
            .filter_map(Option::take)
            .collect()
    }

    /// Call once a frame, after waiting for the previous frame: textures
    /// replaced during it are no longer in use, and after a while without
    /// backdrops the rest go too.
    pub(crate) fn after_frame(&mut self, gpu: &gpu::Context) {
        if std::mem::take(&mut self.used) {
            self.idle_frames = 0;
        } else if self.idle_frames < IDLE_FRAMES {
            self.idle_frames += 1;
            if self.idle_frames == IDLE_FRAMES {
                let all = self.take_all();
                self.retired.extend(all);
            }
        }
        for level in self.retired_before.drain(..) {
            gpu.destroy_texture_view(level.view);
            gpu.destroy_texture(level.texture);
        }
        std::mem::swap(&mut self.retired, &mut self.retired_before);
    }

    pub(crate) fn destroy(&mut self, gpu: &gpu::Context) {
        let mut all = self.take_all();
        all.append(&mut self.retired);
        all.append(&mut self.retired_before);
        for level in all {
            gpu.destroy_texture_view(level.view);
            gpu.destroy_texture(level.texture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaero_core::{ContentMask, Corners, point, size};

    fn backdrop(x: f32, y: f32, w: f32, h: f32, blur_radius: f32) -> Backdrop {
        Backdrop {
            order: 0,
            blur_radius: ScaledPixels(blur_radius),
            bounds: Bounds {
                origin: point(ScaledPixels(x), ScaledPixels(y)),
                size: size(ScaledPixels(w), ScaledPixels(h)),
            },
            content_mask: ContentMask {
                bounds: Bounds {
                    origin: point(ScaledPixels(0.), ScaledPixels(0.)),
                    size: size(ScaledPixels(10000.), ScaledPixels(10000.)),
                },
                ..Default::default()
            },
            corner_radii: Corners::default(),
            opacity: 1.,
        }
    }

    #[test]
    fn levels_leave_a_small_gaussian() {
        assert_eq!(blur_levels(2.0), 0);
        assert_eq!(blur_levels(4.0), 1);
        assert_eq!(blur_levels(12.0), 2);
        assert_eq!(blur_levels(16.0), 3);
        assert_eq!(blur_levels(1000.0), MAX_LEVELS);
    }

    #[test]
    fn boxes_are_the_clipped_border_box_rounded_out() {
        let mut clipped = backdrop(10.5, 10.25, 100., 30., 12.);
        clipped.content_mask.bounds.size = size(ScaledPixels(60.), ScaledPixels(1000.));
        let (consumed, plan) = plan(&[clipped], 800, 600);
        let plan = plan.unwrap();
        assert_eq!(consumed, 1);
        assert_eq!(
            plan.boxes[0].1,
            Rect {
                x: 10,
                y: 10,
                w: 50,
                h: 31
            }
        );
        assert_eq!(plan.levels, 2);
    }

    #[test]
    fn small_boxes_limit_downsampling() {
        // 64px wants 5 levels; a 20px-tall pill keeps 2 (5 texels across).
        let (_, plan) = plan(&[backdrop(0., 0., 200., 20., 64.)], 800, 600);
        let plan = plan.unwrap();
        assert_eq!(plan.levels, 2);
        assert!(plan.sigma > 15.0);
        assert_eq!(plan.taps, 32);
    }

    #[test]
    fn boxes_pack_aligned_without_overlap() {
        let (_, plan) = plan(
            &[
                backdrop(100., 100., 50., 20., 8.),
                backdrop(500., 400., 51., 21., 8.),
            ],
            800,
            600,
        );
        let plan = plan.unwrap();
        let (a, b) = (plan.boxes[0].2, plan.boxes[1].2);
        assert_eq!(plan.levels, 2);
        assert!(a.x + a.w <= b.x || b.x + b.w <= a.x);
        assert_eq!(b.x % 4, 0);
        assert_eq!(plan.atlas_size, (52 + 52, 24));
    }

    #[test]
    fn a_batch_too_big_for_one_atlas_splits() {
        let many: Vec<_> = (0..40)
            .map(|i| backdrop(0., i as f32 * 210., 4000., 200., 8.))
            .collect();
        let (consumed, plan) = plan(&many, 4000, 9000);
        assert!(consumed > 1 && consumed < 40);
        assert!(plan.unwrap().atlas_size.1 <= MAX_ATLAS_HEIGHT);
    }

    #[test]
    fn offscreen_backdrops_are_skipped() {
        assert_eq!(
            plan(&[backdrop(900., 700., 50., 20., 8.)], 800, 600),
            (1, None)
        );
    }
}
