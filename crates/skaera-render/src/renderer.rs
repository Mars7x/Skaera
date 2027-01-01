// Doing `if let` gives you nice scoping with passes/encoders
#![allow(irrefutable_let_patterns)]

use super::backdrop::{
    self, BackdropInstance, BackdropParams, BackdropTextures, BlurParams, BlurRegion,
};
use super::damage::Damage;
use super::{BladeAtlas, BladeContext, FrameFormat};
use blade_graphics as gpu;
use blade_util::{BufferBelt, BufferBeltDescriptor};
use bytemuck::{Pod, Zeroable};
use skaera_core::platform::{
    Backdrop, MonochromeSprite, PolychromeSprite, PrimitiveBatch, Quad, Scene, Shadow, Underline,
    SurfaceSource,
};
use skaera_core::{
    Background, Bounds, ContentMask, DevicePixels, GpuSpecs, Path, Point, ScaledPixels, Size,
};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobalParams {
    viewport_size: [f32; 2],
    premultiplied_alpha: u32,
    /// 1 when frames are HDR (`OutputColour::Hdr`): linear BT.2020.
    hdr_output: u32,
    /// What reference white is written as, in HDR.
    output_white: f32,
    /// How far above reference white HDR pictures may go, in HDR.
    output_headroom: f32,
    pad: [u32; 2],
}

/// What a window's frames hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutputColour {
    /// 8-bit sRGB-encoded values, blended as they are: SDR, as always.
    Sdr,
    /// 16-bit float, linear light with BT.2020 primaries: HDR. The scene is
    /// drawn and blended in sRGB-encoded values, exactly as in SDR, into
    /// a 16-bit target (HDR pictures encoded past 1.0), and a last pass
    /// converts it into the frame (`shaders.wgsl`, `fs_output`).
    Hdr {
        /// The value reference white is written as: the frames are
        /// described as extended linear from the display's minimum to its
        /// peak luminance, so this is (reference − min) / (peak − min).
        white: f32,
        /// How far above reference white HDR pictures may go: 1 / `white`.
        headroom: f32,
    },
}

//Note: we can't use `Bounds` directly here because
// it doesn't implement Pod + Zeroable
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PodBounds {
    origin: [f32; 2],
    size: [f32; 2],
}

impl From<Bounds<ScaledPixels>> for PodBounds {
    fn from(bounds: Bounds<ScaledPixels>) -> Self {
        Self {
            origin: [bounds.origin.x.0, bounds.origin.y.0],
            size: [bounds.size.width.0, bounds.size.height.0],
        }
    }
}

/// A content mask, as the shaders take it: its bounds and corner radii.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PodContentMask {
    bounds: PodBounds,
    corner_radii: [f32; 4],
    corner_bounds: PodBounds,
}

impl From<&ContentMask<ScaledPixels>> for PodContentMask {
    fn from(mask: &ContentMask<ScaledPixels>) -> Self {
        let radii = &mask.corner_radii;
        Self {
            bounds: mask.bounds.into(),
            corner_radii: [
                radii.top_left.0,
                radii.top_right.0,
                radii.bottom_right.0,
                radii.bottom_left.0,
            ],
            corner_bounds: mask.corner_bounds.into(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceParams {
    bounds: PodBounds,
    // The whole mask, so a frame clips to rounded corners (the
    // window's own) as everything else drawn does.
    content_mask: PodContentMask,
    corner_radii: [f32; 4],
    opacity: f32,
    /// How the fourth channel is meant: 0 premultiplied, 1 straight, 2 not at all.
    alpha: u32,
    grayscale: u32,
    hdr_peak: f32,
}

#[derive(blade_macros::ShaderData)]
struct ShaderQuadsData {
    globals: GlobalParams,
    b_quads: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderShadowsData {
    globals: GlobalParams,
    b_shadows: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderPathRasterizationData {
    globals: GlobalParams,
    b_path_vertices: gpu::BufferPiece,
    b_path_fills: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderPathsData {
    globals: GlobalParams,
    /// Where in the frame the path texture's top left is.
    path_origin: [f32; 2],
    t_sprite: gpu::TextureView,
    s_sprite: gpu::Sampler,
    b_path_sprites: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderUnderlinesData {
    globals: GlobalParams,
    b_underlines: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderMonoSpritesData {
    globals: GlobalParams,
    gamma_ratios: [f32; 4],
    grayscale_enhanced_contrast: f32,
    t_sprite: gpu::TextureView,
    s_sprite: gpu::Sampler,
    b_mono_sprites: gpu::BufferPiece,
}

#[derive(blade_macros::ShaderData)]
struct ShaderPolySpritesData {
    globals: GlobalParams,
    t_sprite: gpu::TextureView,
    s_sprite: gpu::Sampler,
    b_poly_sprites: gpu::BufferPiece,
}

/// An imported frame's texture to draw (`fs_surface_rgba`).
#[derive(blade_macros::ShaderData)]
struct ShaderRgbaSurfaceData {
    globals: GlobalParams,
    surface_locals: SurfaceParams,
    t_surface: gpu::TextureView,
    s_surface: gpu::Sampler,
}

/// How a video frame's samples become colours (`fs_video`).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VideoParams {
    levels: [f32; 4],
    matrix: [f32; 4],
    curve: u32,
    primaries: u32,
    turn: u32,
    angle: f32,
}
impl VideoParams {
    fn of(frame: &skaera_core::VideoFrame) -> Self {
        let colour = &frame.colour;
        let [levels, matrix] = colour.conversion(frame.deep, frame.height);
        VideoParams {
            levels,
            matrix,
            curve: match colour.transfer {
                16 => 1,
                18 => 2,
                _ => 0,
            },
            primaries: match colour.primaries {
                9 => 1,
                11 | 12 => 2,
                _ => 0,
            },
            turn: u32::from(frame.turn % 4),
            angle: frame.angle,
        }
    }
}

#[derive(blade_macros::ShaderData)]
struct ShaderVideoData {
    globals: GlobalParams,
    surface_locals: SurfaceParams,
    video: VideoParams,
    t_luma: gpu::TextureView,
    t_chroma: gpu::TextureView,
    s_surface: gpu::Sampler,
}

/// CPU-composed RGBA, sampled from the renderer's coherent buffer.
#[derive(blade_macros::ShaderData)]
struct ShaderMappedSurfaceData {
    globals: GlobalParams,
    surface_locals: SurfaceParams,
    mapped_extent: [u32; 2],
    b_mapped_pixels: gpu::BufferPiece,
}

/// A dma-buf imported as a texture, kept while its producer may
/// hand it over again.
struct DmaBufImport {
    texture: gpu::Texture,
    view: gpu::TextureView,
    /// The frame it was last drawn in.
    used: u64,
}

/// A video frame's two planes, kept while its decoder may use the buffer
/// again: that is, while it has the descriptor open too.
struct VideoImport {
    planes: [(gpu::Texture, gpu::TextureView); 2],
    fd: std::sync::Arc<std::os::fd::OwnedFd>,
    /// The frame it was last drawn in.
    used: u64,
}

/// Frames an import goes undrawn before it's freed. Producers cycle
/// a few buffers; one they've retired is long done on the GPU by then.
const DMA_BUF_KEPT_FRAMES: u64 = 120;

#[derive(blade_macros::ShaderData)]
struct ShaderBlurData {
    blur_params: BlurParams,
    t_blur: gpu::TextureView,
    s_blur: gpu::Sampler,
    b_blur_regions: gpu::BufferPiece,
}

/// HDR's last pass: the scene, drawn in encoded values, into the frame.
#[derive(blade_macros::ShaderData)]
struct ShaderOutputData {
    globals: GlobalParams,
    t_output: gpu::TextureView,
}

#[derive(blade_macros::ShaderData)]
struct ShaderBackdropsData {
    globals: GlobalParams,
    backdrop_params: BackdropParams,
    t_blur: gpu::TextureView,
    t_backdrop_copy: gpu::TextureView,
    s_blur: gpu::Sampler,
    b_backdrops: gpu::BufferPiece,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[repr(C)]
struct PathSprite {
    bounds: Bounds<ScaledPixels>,
}

#[derive(Clone, Debug)]
#[repr(C)]
struct PathRasterizationVertex {
    xy_position: Point<ScaledPixels>,
    st_position: Point<f32>,
    /// Which of the batch's fills it's in.
    fill: u32,
    pad: u32,
}

/// One colour of a path, and what its triangles share.
#[derive(Clone, Debug)]
#[repr(C)]
struct PathFill {
    color: Background,
    /// Clip rectangle: the path bounds intersected with its content mask.
    bounds: Bounds<ScaledPixels>,
    /// Gradient reference box: the whole path, so a clipped path keeps its
    /// gradient stops where the unclipped path would have them.
    gradient_bounds: Bounds<ScaledPixels>,
    /// The content mask, for its rounded corners.
    content_mask: ContentMask<ScaledPixels>,
}

/// Every window's pipelines, made once per context for each kind of frame
/// (format, alpha and path samples) and shared: a second window, or a
/// popup menu, opening draws at once instead of compiling the shaders
/// again (14 ms in a release build, about 95 ms in a debug one).
#[derive(Default)]
pub(super) struct PipelineCache {
    pipelines: std::cell::RefCell<
        std::collections::HashMap<(gpu::TextureFormat, gpu::AlphaMode, u32), Rc<BladePipelines>>,
    >,
    gpu: std::cell::OnceCell<Arc<gpu::Context>>,
    /// The usual window's, being made since the context was.
    early: std::cell::Cell<Option<std::thread::JoinHandle<BladePipelines>>>,
}

impl PipelineCache {
    /// Starts making the pipelines of the usual window (SDR, with rounded
    /// corners to see through) on a thread of their own: they're done by
    /// the time its first frame has been laid out.
    pub(super) fn start(gpu: &Arc<gpu::Context>) -> Self {
        let context = gpu.clone();
        let early = std::thread::Builder::new()
            .name("skaera shaders".into())
            .spawn(move || {
                let samples = RenderingParameters::from_env(&context).path_sample_count;
                let pipelines = BladePipelines::new(&context, Self::USUAL, samples);
                skaera_core::mark_startup("shaders ready");
                pipelines
            });
        let cache = Self::default();
        cache.gpu.get_or_init(|| gpu.clone());
        cache.early.set(early.ok());
        cache
    }

    const USUAL: gpu::SurfaceInfo = gpu::SurfaceInfo {
        format: FrameFormat::Bgra8.texture_format(),
        // An iPhone's window is never see-through.
        alpha: match cfg!(target_os = "ios") {
            true => gpu::AlphaMode::Ignored,
            false => gpu::AlphaMode::PreMultiplied,
        },
    };

    /// Waits for the pipelines [`start`](Self::start) began, if they
    /// haven't been taken yet. None left if making them panicked: they're
    /// then made (and the panic met) where they're needed.
    fn take_early(&self, gpu: &gpu::Context) {
        let Some(Ok(pipelines)) = self.early.take().map(|early| early.join()) else {
            return;
        };
        let samples = RenderingParameters::from_env(gpu).path_sample_count;
        let key = (Self::USUAL.format, Self::USUAL.alpha, samples);
        self.pipelines.borrow_mut().insert(key, Rc::new(pipelines));
    }

    fn get(
        &self,
        gpu: &Arc<gpu::Context>,
        surface_info: gpu::SurfaceInfo,
        path_sample_count: u32,
    ) -> Rc<BladePipelines> {
        self.gpu.get_or_init(|| gpu.clone());
        self.take_early(gpu);
        self.pipelines
            .borrow_mut()
            .entry((surface_info.format, surface_info.alpha, path_sample_count))
            .or_insert_with(|| Rc::new(BladePipelines::new(gpu, surface_info, path_sample_count)))
            .clone()
    }
}

impl Drop for PipelineCache {
    fn drop(&mut self) {
        // Every renderer holds the cache, so the pipelines are the cache's
        // alone by now.
        let Some(gpu) = self.gpu.get().cloned() else {
            return;
        };
        self.take_early(&gpu);
        for (_, pipelines) in self.pipelines.get_mut().drain() {
            if let Ok(mut pipelines) = Rc::try_unwrap(pipelines) {
                pipelines.destroy(&gpu);
            }
        }
    }
}

struct BladePipelines {
    quads: gpu::RenderPipeline,
    shadows: gpu::RenderPipeline,
    path_rasterization: gpu::RenderPipeline,
    paths: gpu::RenderPipeline,
    underlines: gpu::RenderPipeline,
    mono_sprites: gpu::RenderPipeline,
    poly_sprites: gpu::RenderPipeline,
    rgba_surfaces: gpu::RenderPipeline,
    mapped_surfaces: gpu::RenderPipeline,
    video: gpu::RenderPipeline,
    blur_down: gpu::RenderPipeline,
    blur_gaussian: gpu::RenderPipeline,
    backdrops: gpu::RenderPipeline,
    output: gpu::RenderPipeline,
}

impl BladePipelines {
    fn new(gpu: &gpu::Context, surface_info: gpu::SurfaceInfo, path_sample_count: u32) -> Self {
        use gpu::ShaderData as _;

        log::info!(
            "Initializing Blade pipelines for surface {:?}",
            surface_info
        );
        let shader = &crate::shaders::SHADERS;
        shader.check_struct_size::<GlobalParams>();
        shader.check_struct_size::<SurfaceParams>();
        shader.check_struct_size::<VideoParams>();
        shader.check_struct_size::<Quad>();
        shader.check_struct_size::<Shadow>();
        shader.check_struct_size::<PathRasterizationVertex>();
        shader.check_struct_size::<PathFill>();
        shader.check_struct_size::<PathSprite>();
        shader.check_struct_size::<Underline>();
        shader.check_struct_size::<MonochromeSprite>();
        shader.check_struct_size::<PolychromeSprite>();
        shader.check_struct_size::<BlurParams>();
        shader.check_struct_size::<BlurRegion>();
        shader.check_struct_size::<BackdropParams>();
        shader.check_struct_size::<BackdropInstance>();

        // Backdrop blur passes write the scratch textures (half floats:
        // `SCRATCH_FORMAT`) without blending.
        let blur_pipeline = |entry: &str| {
            gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: entry,
                data_layouts: &[&ShaderBlurData::layout()],
                vertex: shader.at("vs_blur"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at(entry)),
                color_targets: &[gpu::ColorTargetState {
                    format: backdrop::SCRATCH_FORMAT,
                    blend: None,
                    write_mask: gpu::ColorWrites::default(),
                }],
                multisample_state: gpu::MultisampleState::default(),
            })
        };

        // See https://apoorvaj.io/alpha-compositing-opengl-blending-and-premultiplied-alpha/
        let blend_mode = match surface_info.alpha {
            gpu::AlphaMode::Ignored => gpu::BlendState::ALPHA_BLENDING,
            gpu::AlphaMode::PreMultiplied => gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            gpu::AlphaMode::PostMultiplied => gpu::BlendState::ALPHA_BLENDING,
        };
        let color_targets = &[gpu::ColorTargetState {
            format: surface_info.format,
            blend: Some(blend_mode),
            write_mask: gpu::ColorWrites::default(),
        }];

        Self {
            quads: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "quads",
                data_layouts: &[&ShaderQuadsData::layout()],
                vertex: shader.at("vs_quad"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_quad")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            shadows: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "shadows",
                data_layouts: &[&ShaderShadowsData::layout()],
                vertex: shader.at("vs_shadow"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_shadow")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            path_rasterization: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "path_rasterization",
                data_layouts: &[&ShaderPathRasterizationData::layout()],
                vertex: shader.at("vs_path_rasterization"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_path_rasterization")),
                // The original implementation was using ADDITIVE blende mode,
                // I don't know why
                // color_targets: &[gpu::ColorTargetState {
                //     format: PATH_TEXTURE_FORMAT,
                //     blend: Some(gpu::BlendState::ADDITIVE),
                //     write_mask: gpu::ColorWrites::default(),
                // }],
                color_targets: &[gpu::ColorTargetState {
                    format: surface_info.format,
                    blend: Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: gpu::ColorWrites::default(),
                }],
                multisample_state: gpu::MultisampleState {
                    sample_count: path_sample_count,
                    ..Default::default()
                },
            }),
            paths: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "paths",
                data_layouts: &[&ShaderPathsData::layout()],
                vertex: shader.at("vs_path"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_path")),
                color_targets: &[gpu::ColorTargetState {
                    format: surface_info.format,
                    // Over what's there, alpha too. Added, as GPUI's was,
                    // a path's alpha went past 1 wherever it lay on
                    // something opaque: an 8-bit frame clamps it, but an
                    // HDR frame (half floats) kept it, and the compositor
                    // drew a play mark's triangle as a hole in the window.
                    blend: Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: gpu::ColorWrites::default(),
                }],
                multisample_state: gpu::MultisampleState::default(),
            }),
            underlines: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "underlines",
                data_layouts: &[&ShaderUnderlinesData::layout()],
                vertex: shader.at("vs_underline"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_underline")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            mono_sprites: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "mono-sprites",
                data_layouts: &[&ShaderMonoSpritesData::layout()],
                vertex: shader.at("vs_mono_sprite"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_mono_sprite")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            poly_sprites: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "poly-sprites",
                data_layouts: &[&ShaderPolySpritesData::layout()],
                vertex: shader.at("vs_poly_sprite"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_poly_sprite")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            rgba_surfaces: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "rgba_surfaces",
                data_layouts: &[&ShaderRgbaSurfaceData::layout()],
                vertex: shader.at("vs_surface"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_surface_rgba")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            mapped_surfaces: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "mapped_surfaces",
                data_layouts: &[&ShaderMappedSurfaceData::layout()],
                vertex: shader.at("vs_surface"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_mapped_surface")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            video: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "video",
                data_layouts: &[&ShaderVideoData::layout()],
                vertex: shader.at("vs_surface"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_video")),
                color_targets,
                multisample_state: gpu::MultisampleState::default(),
            }),
            blur_down: blur_pipeline("fs_blur_down"),
            blur_gaussian: blur_pipeline("fs_blur_gaussian"),
            // The shader mixes the blurred and unblurred copies itself (by
            // coverage and opacity) and writes the result as is, exact in
            // opaque and transparent windows alike.
            backdrops: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "backdrops",
                data_layouts: &[&ShaderBackdropsData::layout()],
                vertex: shader.at("vs_backdrop"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_backdrop")),
                color_targets: &[gpu::ColorTargetState {
                    format: surface_info.format,
                    blend: None,
                    write_mask: gpu::ColorWrites::default(),
                }],
                multisample_state: gpu::MultisampleState::default(),
            }),
            output: gpu.create_render_pipeline(gpu::RenderPipelineDesc {
                name: "output",
                data_layouts: &[&ShaderOutputData::layout()],
                vertex: shader.at("vs_output"),
                vertex_fetches: &[],
                primitive: gpu::PrimitiveState {
                    topology: gpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                fragment: Some(shader.at("fs_output")),
                color_targets: &[gpu::ColorTargetState {
                    format: surface_info.format,
                    blend: None,
                    write_mask: gpu::ColorWrites::default(),
                }],
                multisample_state: gpu::MultisampleState::default(),
            }),
        }
    }

    fn destroy(&mut self, gpu: &gpu::Context) {
        gpu.destroy_render_pipeline(&mut self.quads);
        gpu.destroy_render_pipeline(&mut self.shadows);
        gpu.destroy_render_pipeline(&mut self.path_rasterization);
        gpu.destroy_render_pipeline(&mut self.paths);
        gpu.destroy_render_pipeline(&mut self.underlines);
        gpu.destroy_render_pipeline(&mut self.mono_sprites);
        gpu.destroy_render_pipeline(&mut self.poly_sprites);
        gpu.destroy_render_pipeline(&mut self.rgba_surfaces);
        gpu.destroy_render_pipeline(&mut self.mapped_surfaces);
        gpu.destroy_render_pipeline(&mut self.video);
        gpu.destroy_render_pipeline(&mut self.blur_down);
        gpu.destroy_render_pipeline(&mut self.blur_gaussian);
        gpu.destroy_render_pipeline(&mut self.backdrops);
        gpu.destroy_render_pipeline(&mut self.output);
    }
}

pub struct BladeSurfaceConfig {
    pub size: gpu::Extent,
    pub transparent: bool,
}

pub struct BladeRenderer {
    gpu: Arc<gpu::Context>,
    /// On Linux, images handed to the compositor, not a Vulkan surface.
    surface: super::frames::Frames,
    surface_config: gpu::SurfaceConfig,
    command_encoder: gpu::CommandEncoder,
    last_sync_point: Option<gpu::SyncPoint>,
    shared_images: super::shared_images::SharedImages,
    mapped_images: super::mapped_images::MappedImages,
    /// The pipelines for the frames' format and alpha, from the context's
    /// cache; taken at the first frame drawn after they change rather than
    /// when they do, so a window that's set up in steps (made see-through,
    /// then opaque) before its first frame takes one set.
    pipelines: Option<Rc<BladePipelines>>,
    pipeline_cache: Rc<PipelineCache>,
    /// The context's: set once the GPU is lost.
    lost: Arc<AtomicBool>,
    instance_belt: BufferBelt,
    /// The context's, shared by all its windows.
    atlas: Arc<BladeAtlas>,
    atlas_sampler: gpu::Sampler,
    /// Where path batches are rasterized before they're drawn into the
    /// frame: made at the first path batch, as big as the biggest batch's
    /// bounds so far. Small targets survive short gaps between batches.
    path_textures: Option<PathTextures>,
    /// Textures replaced while frames may still use them.
    retired: Retired,
    /// Scratch textures for backdrop blur, created on first use.
    backdrop_textures: BackdropTextures,
    rendering_parameters: RenderingParameters,
    /// Dma-bufs imported, by their key, and the frame count.
    dma_bufs: std::collections::HashMap<u64, DmaBufImport>,
    videos: std::collections::HashMap<u64, VideoImport>,
    frame_count: u64,
    /// What the frames hold: SDR, or HDR (`set_output`).
    output: OutputColour,
    /// In HDR, what the scene is drawn into, in sRGB-encoded values as an
    /// SDR frame would hold them (16-bit float, the frame's size), before
    /// the output pass converts it into the frame.
    hdr_scene: Option<(gpu::Texture, gpu::TextureView)>,
    /// With `SKAERA_MEASUREMENTS`, the frames' times so far.
    frame_times: Option<FrameTimes>,
    /// What changed between the frames drawn (`take_damage`).
    damage: Damage,
}

impl Drop for BladeRenderer {
    fn drop(&mut self) {
        // Normal destroy() retires all leases against their sync point.
        // A panic during submission or an omitted destroy() must not make
        // a slot writable while a submitted command can still sample it.
        if self.shared_images.has_pending_frames() || self.mapped_images.has_pending_frames() {
            self.gpu.wait_for_queue();
        }
    }
}

impl BladeRenderer {
    /// A renderer drawing into images for the compositor, shared as
    /// `sharing` says.
    #[cfg(target_os = "linux")]
    pub fn new(
        context: &BladeContext,
        sharing: super::Sharing,
        layouts: super::Layouts,
        config: BladeSurfaceConfig,
    ) -> anyhow::Result<Self> {
        Self::drawing_into(context, config, |gpu, config| {
            Ok(super::frames::Frames::new(gpu, config, sharing, layouts))
        })
    }

    /// A renderer drawing to `window`, a view whose layer is a
    /// `CAMetalLayer`.
    #[cfg(target_os = "ios")]
    pub fn new(
        context: &BladeContext,
        window: &impl raw_window_handle::HasWindowHandle,
        config: BladeSurfaceConfig,
    ) -> anyhow::Result<Self> {
        Self::drawing_into(context, config, |gpu, config| {
            super::frames::Frames::new(gpu, config, window)
        })
    }

    fn drawing_into(
        context: &BladeContext,
        config: BladeSurfaceConfig,
        frames: impl FnOnce(
            &Arc<gpu::Context>,
            gpu::SurfaceConfig,
        ) -> anyhow::Result<super::frames::Frames>,
    ) -> anyhow::Result<Self> {
        let surface_config = Self::surface_config(&config);
        // The driver makes one thing at a time, on whichever thread. So first
        // what's waited for here, then what's made aside, by when it's wanted.
        let command_encoder = context.gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "main",
            buffer_count: 2,
        });
        context.atlas.get_ready();
        let surface = frames(&context.gpu, surface_config)?;
        let rendering_parameters = RenderingParameters::from_env(&context.gpu);
        let instance_belt = BufferBelt::new(BufferBeltDescriptor {
            memory: gpu::Memory::Shared,
            // A frame's instances fit in one chunk or two, rather than
            // dozens of 4 KiB ones.
            min_chunk_size: 0x40000,
            alignment: 0x40, // Vulkan `minStorageBufferOffsetAlignment` on Intel Xe
            // A huge one-off (a path's vertices) isn't kept after.
            dedicated_size: 0x400000,
            // Chunks a busy moment needed go again after a couple of
            // seconds of frames without them.
            max_idle_flushes: 120,
        });
        let atlas = Arc::clone(&context.atlas);
        let atlas_sampler = context.gpu.create_sampler(gpu::SamplerDesc {
            name: "path rasterization sampler",
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });

        let backdrop_textures = BackdropTextures::new(surface.info().format);
        Ok(Self {
            gpu: Arc::clone(&context.gpu),
            surface,
            surface_config,
            command_encoder,
            last_sync_point: None,
            shared_images: Default::default(),
            mapped_images: super::mapped_images::MappedImages::new(&context.gpu),
            pipelines: None,
            pipeline_cache: context.pipelines.clone(),
            lost: Arc::clone(&context.lost),
            instance_belt,
            atlas,
            atlas_sampler,
            path_textures: None,
            retired: Retired::default(),
            backdrop_textures,
            rendering_parameters,
            dma_bufs: std::collections::HashMap::new(),
            videos: std::collections::HashMap::new(),
            frame_count: 0,
            output: OutputColour::Sdr,
            hdr_scene: None,
            frame_times: skaera_core::measurements_enabled().then(FrameTimes::default),
            damage: Damage::new(),
        })
    }

    fn surface_config(config: &BladeSurfaceConfig) -> gpu::SurfaceConfig {
        gpu::SurfaceConfig {
            size: config.size,
            usage: gpu::TextureUsage::TARGET,
            display_sync: gpu::DisplaySync::Recent,
            // Unused (frames aren't a Vulkan swapchain's): the frames'
            // format is `FrameFormat`, set by `set_output`.
            color_space: gpu::ColorSpace::Srgb,
            allow_exclusive_full_screen: false,
            transparent: config.transparent,
        }
    }

    /// The pipelines for the frames as they are now.
    fn pipelines(&mut self) -> Rc<BladePipelines> {
        self.pipelines
            .get_or_insert_with(|| {
                self.pipeline_cache.get(
                    &self.gpu,
                    self.surface.info(),
                    self.rendering_parameters.path_sample_count,
                )
            })
            .clone()
    }

    /// The shaders' globals for this frame.
    fn globals(&self) -> GlobalParams {
        let (hdr_output, output_white, output_headroom) = match self.output {
            OutputColour::Sdr => (0, 1.0, 1.0),
            OutputColour::Hdr { white, headroom } => (1, white, headroom),
        };
        GlobalParams {
            viewport_size: self.target_size(),
            premultiplied_alpha: match self.surface.info().alpha {
                gpu::AlphaMode::Ignored | gpu::AlphaMode::PostMultiplied => 0,
                gpu::AlphaMode::PreMultiplied => 1,
            },
            hdr_output,
            output_white,
            output_headroom,
            pad: [0; 2],
        }
    }

    /// The size the frame's target is drawn at: the images' (which may
    /// be bigger than the window, `Frames::image_size`), as a render
    /// pass's viewport covers its whole target.
    fn target_size(&self) -> [f32; 2] {
        let (width, height) = self.surface.image_size();
        [width as f32, height as f32]
    }

    /// Whether this window's frames can be HDR (16-bit float): the GPU
    /// can draw and share them, and the compositor takes them.
    pub fn hdr_frames_supported(&self) -> bool {
        self.surface.half_float_supported()
    }

    /// Draws HDR or SDR frames from the next one on, with new images and
    /// pipelines when that changes their format. HDR where the frames
    /// can't be HDR stays SDR. Returns what the frames now hold.
    pub fn set_output(&mut self, output: OutputColour) -> OutputColour {
        let format = match output {
            OutputColour::Sdr => FrameFormat::Bgra8,
            OutputColour::Hdr { .. } if self.hdr_frames_supported() => FrameFormat::Rgba16Float,
            OutputColour::Hdr { .. } => return self.output,
        };
        if output != self.output {
            self.damage.whole();
        }
        self.output = output;
        if format != self.surface.format() {
            self.wait_for_gpu();
            self.surface.set_format(format);
            self.recreate_format_dependents();
        }
        self.output
    }

    /// Everything made in the frames' format: the pipelines, the path
    /// textures and the backdrop blur's copy of the frame.
    fn recreate_format_dependents(&mut self) {
        self.pipelines = None;
        self.backdrop_textures.destroy(&self.gpu);
        self.backdrop_textures = BackdropTextures::new(self.surface.info().format);
        if let Some(textures) = self.path_textures.take() {
            textures.retire(&mut self.retired);
        }
        self.recreate_hdr_scene();
    }

    /// HDR's scene target, at the images' size, or none in SDR.
    fn recreate_hdr_scene(&mut self) {
        let (width, height) = self.surface.image_size();
        if let Some((texture, view)) = self.hdr_scene.take() {
            self.gpu.destroy_texture_view(view);
            self.gpu.destroy_texture(texture);
        }
        if self.surface.format() == FrameFormat::Rgba16Float {
            self.hdr_scene = Some(create_path_intermediate_texture(
                &self.gpu,
                self.surface.info().format,
                width,
                height,
            ));
        }
    }

    /// Waits for the frame submitted last, unless the GPU is lost
    /// (`context::wait_for_gpu`).
    pub fn wait_for_gpu(&mut self) {
        if let Some(last_sp) = self.last_sync_point.take() {
            super::context::wait_for_gpu(&self.gpu, &last_sp, &self.lost);
        }
        self.shared_images.retire();
        self.mapped_images.retire();
    }

    /// Waits until the GPU has done all it was given.
    #[cfg(target_os = "ios")]
    pub fn finish(&self) {
        self.gpu.wait_for_queue();
    }

    /// Whether the GPU was lost, or hung for longer than ten seconds:
    /// from then on `draw` draws nothing (there's no frame to take), and
    /// the window needs a renderer on a new [`BladeContext`] to draw
    /// again. The same for every renderer on one context.
    pub fn device_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    pub fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        self.update_drawable_size_impl(size, false);
    }

    fn update_drawable_size_impl(&mut self, size: Size<DevicePixels>, always_resize: bool) {
        let gpu_size = gpu::Extent {
            width: size.width.0 as u32,
            height: size.height.0 as u32,
            depth: 1,
        };

        if always_resize || gpu_size != self.surface_config.size {
            self.surface_config.size = gpu_size;
            self.damage.whole();
            // Within the images' size step, the images are kept, and so is
            // everything made at their size: no waiting for the GPU, and
            // nothing made again, at each step of an interactive resize.
            if self.reconfigure() {
                self.recreate_hdr_scene();
            }
        }
    }

    /// Hands the frames the new configuration, waiting for the GPU first
    /// if that makes new images. Returns whether it did.
    fn reconfigure(&mut self) -> bool {
        if self.surface.will_remake(self.surface_config) {
            self.wait_for_gpu();
        }
        self.surface.reconfigure(self.surface_config)
    }

    /// The frame drawn last, to attach; the compositor holds it from
    /// here until `release`.
    #[cfg(target_os = "linux")]
    pub fn take_drawn(&mut self) -> Option<super::Drawn> {
        self.surface.take_drawn()
    }

    /// The parts of the frame that changed since the last call, in buffer
    /// pixels within `frames().size()`, for `wl_surface.damage_buffer`:
    /// call it when attaching the frame `take_drawn` gave. Damage from
    /// frames drawn but never taken is included. The whole frame after a
    /// change to the frames themselves (the first frame, a new size,
    /// transparency or output); empty when nothing changed. Every frame
    /// is still drawn whole: this only tells the compositor what it needs
    /// to repaint.
    #[cfg(target_os = "linux")]
    pub fn take_damage(&mut self) -> Vec<Bounds<DevicePixels>> {
        let (width, height) = self.surface.size();
        self.damage.take(width, height)
    }

    /// The compositor let go of a frame; true when a skipped frame
    /// should be drawn now.
    #[cfg(target_os = "linux")]
    pub fn release(&mut self, drawn: super::Drawn) -> bool {
        self.surface.release(drawn.index, drawn.generation)
    }

    /// The frames, to make the compositor's buffers from.
    #[cfg(target_os = "linux")]
    pub fn frames(&self) -> &super::frames::Frames {
        &self.surface
    }

    pub fn update_transparency(&mut self, transparent: bool) {
        if transparent != self.surface_config.transparent {
            self.surface_config.transparent = transparent;
            self.damage.whole();
            self.reconfigure();
            self.pipelines = None;
        }
    }

    pub fn viewport_size(&self) -> gpu::Extent {
        self.surface_config.size
    }

    /// The atlas sprites are drawn from: the context's, so every window
    /// on it shares its glyphs, icons and pictures.
    pub fn sprite_atlas(&self) -> &Arc<BladeAtlas> {
        &self.atlas
    }

    pub fn gpu_specs(&self) -> GpuSpecs {
        let info = self.gpu.device_information();

        GpuSpecs {
            is_software_emulated: info.is_software_emulated,
            device_name: info.device_name.clone(),
            driver_name: info.driver_name.clone(),
            driver_info: info.driver_info.clone(),
        }
    }

    /// Path textures that hold `area`, grown (the old ones retired) if
    /// they're smaller.
    fn path_textures_for(&mut self, area: &PathArea) -> PathTextures {
        if let Some(textures) = &mut self.path_textures
            && textures.size.0 >= area.size.0
            && textures.size.1 >= area.size.1
        {
            textures.used = self.frame_count;
            return *textures;
        }
        let old = self.path_textures.take();
        let old_size = old.map_or((0, 0), |old| old.size);
        if let Some(old) = old {
            old.retire(&mut self.retired);
        }
        // Rounded up, so a batch a little bigger than the last doesn't
        // make new ones.
        let grow = |needed: u32, old: u32| needed.next_multiple_of(PATH_TEXTURE_STEP).max(old);
        let size = (grow(area.size.0, old_size.0), grow(area.size.1, old_size.1));
        let format = self.surface.info().format;
        let (texture, view) = create_path_intermediate_texture(&self.gpu, format, size.0, size.1);
        let msaa = create_msaa_texture_if_needed(
            &self.gpu,
            format,
            size.0,
            size.1,
            self.rendering_parameters.path_sample_count,
        );
        let textures = PathTextures {
            used: self.frame_count,
            size,
            texture,
            view,
            msaa,
        };
        self.path_textures = Some(textures);
        textures
    }

    /// Rasterizes `paths` into the path texture, `area` of the frame at its
    /// top left, so what's cleared and resolved is only as big as the
    /// paths. Returns the texture, to draw them from.
    fn draw_paths_to_intermediate(
        &mut self,
        paths: &[Path<ScaledPixels>],
        area: &PathArea,
    ) -> PathTextures {
        let pipelines = self.pipelines();
        let textures = self.path_textures_for(area);
        self.command_encoder.init_texture(textures.texture);
        if let Some((msaa_texture, _)) = textures.msaa {
            self.command_encoder.init_texture(msaa_texture);
        }

        let target = if let Some((_, msaa_view)) = textures.msaa {
            gpu::RenderTarget {
                view: msaa_view,
                init_op: gpu::InitOp::Clear(gpu::TextureColor::TransparentBlack),
                finish_op: gpu::FinishOp::ResolveTo(textures.view),
            }
        } else {
            gpu::RenderTarget {
                view: textures.view,
                init_op: gpu::InitOp::Clear(gpu::TextureColor::TransparentBlack),
                finish_op: gpu::FinishOp::Store,
            }
        };
        // The intermediate texture is always premultiplied.
        let globals = GlobalParams {
            viewport_size: [textures.size.0 as f32, textures.size.1 as f32],
            premultiplied_alpha: 0,
            ..self.globals()
        };
        // Everything moved by the area's origin, into the texture.
        let origin = Point {
            x: ScaledPixels(area.origin.0 as f32),
            y: ScaledPixels(area.origin.1 as f32),
        };
        let shift = |bounds: Bounds<ScaledPixels>| Bounds {
            origin: bounds.origin - origin,
            size: bounds.size,
        };
        if let mut pass = self.command_encoder.render(
            "rasterize paths",
            gpu::RenderTargetSet {
                colors: &[target],
                depth_stencil: None,
            },
        ) {
            let mut encoder = pass.with(&pipelines.path_rasterization);

            let mut vertices = Vec::with_capacity(paths.iter().map(|path| path.vertices().len()).sum());
            let mut fills = Vec::new();
            for path in paths {
                let mask = path.content_mask();
                let content_mask = ContentMask {
                    bounds: shift(mask.bounds),
                    corner_radii: mask.corner_radii,
                    corner_bounds: shift(mask.corner_bounds),
                };
                let bounds = shift(path.clipped_bounds());
                let gradient_bounds = shift(*path.bounds());
                for (range, color) in path.fills() {
                    let fill = fills.len() as u32;
                    fills.push(PathFill {
                        color: *color,
                        bounds,
                        gradient_bounds,
                        content_mask: content_mask.clone(),
                    });
                    let own = path.vertices()[range].iter();
                    vertices.extend(own.map(|v| PathRasterizationVertex {
                        xy_position: v.xy_position - origin,
                        st_position: v.st_position,
                        fill,
                        pad: 0,
                    }));
                }
            }
            // The pass has cleared the target. No filled triangles need drawing.
            if vertices.is_empty() {
                return textures;
            }
            let vertex_buf = unsafe { self.instance_belt.alloc_typed(&vertices, &self.gpu) };
            let fill_buf = unsafe { self.instance_belt.alloc_typed(&fills, &self.gpu) };
            encoder.bind(
                0,
                &ShaderPathRasterizationData {
                    globals,
                    b_path_vertices: vertex_buf,
                    b_path_fills: fill_buf,
                },
            );
            encoder.draw(0, vertices.len() as u32, 0, 1);
        }
        textures
    }

    /// Imports a dma-buf frame's buffer, keeping it by its key;
    /// None if it can't be imported.
    fn import_dma_buf(
        gpu: &gpu::Context,
        imports: &mut std::collections::HashMap<u64, DmaBufImport>,
        frame_count: u64,
        frame: &skaera_core::DmaBufFrame,
    ) -> Option<gpu::Texture> {
        let (texture, view) = Self::import_plane(
            gpu,
            &frame.fd,
            "dma-buf frame",
            (gpu::TextureFormat::Bgra8Unorm, frame.width, frame.height),
            (frame.modifier, frame.offset, frame.stride),
        )?;
        imports.insert(
            frame.key,
            DmaBufImport {
                texture,
                view,
                used: frame_count,
            },
        );
        Some(texture)
    }

    /// One plane of a shared buffer as a texture: its format and size, and
    /// its modifier, offset and bytes a row.
    fn import_plane(
        gpu: &gpu::Context,
        fd: &std::os::fd::OwnedFd,
        name: &'static str,
        (format, width, height): (gpu::TextureFormat, u32, u32),
        (modifier, offset, stride): (u64, u32, u32),
    ) -> Option<(gpu::Texture, gpu::TextureView)> {
        let desc = gpu::TextureDesc {
            name,
            format,
            size: gpu::Extent {
                width,
                height,
                depth: 1,
            },
            array_layer_count: 1,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            usage: gpu::TextureUsage::RESOURCE,
            external: None,
        };
        // The texture's memory takes the duplicate; the frame keeps its own.
        let fd = fd.try_clone().ok()?;
        let texture = gpu.import_dma_buf_texture(
            desc,
            fd,
            modifier,
            u64::from(offset),
            u64::from(stride),
        )?;
        let view = gpu.create_texture_view(
            texture,
            gpu::TextureViewDesc {
                name,
                format,
                dimension: gpu::ViewDimension::D2,
                subresources: &Default::default(),
            },
        );
        Some((texture, view))
    }

    /// Imports a video frame's planes, each a texture of its own: not every
    /// GPU samples both of a format's planes together.
    fn import_video(
        gpu: &gpu::Context,
        frame: &skaera_core::VideoFrame,
        used: u64,
    ) -> Option<VideoImport> {
        let (one, two) = match frame.deep {
            true => (gpu::TextureFormat::R16Unorm, gpu::TextureFormat::Rg16Unorm),
            false => (gpu::TextureFormat::R8Unorm, gpu::TextureFormat::Rg8Unorm),
        };
        let half = (frame.width.div_ceil(2), frame.height.div_ceil(2));
        let plane = |format, (width, height): (u32, u32), (offset, stride)| {
            Self::import_plane(
                gpu,
                &frame.fd,
                "video frame",
                (format, width, height),
                (frame.modifier, offset, stride),
            )
        };
        let bright = plane(one, (frame.width, frame.height), frame.planes[0])?;
        let Some(colour) = plane(two, half, frame.planes[1]) else {
            gpu.destroy_texture_view(bright.1);
            gpu.destroy_texture(bright.0);
            return None;
        };
        Some(VideoImport {
            planes: [bright, colour],
            fd: frame.fd.clone(),
            used,
        })
    }

    pub fn destroy(&mut self) {
        self.wait_for_gpu();
        self.shared_images = Default::default();
        self.mapped_images = Default::default();
        // The atlas is the context's, shared with its other windows: it
        // goes with the last of them (`BladeAtlas`'s `Drop`).
        self.gpu.destroy_sampler(self.atlas_sampler);
        self.instance_belt.destroy(&self.gpu);
        self.gpu.destroy_command_encoder(&mut self.command_encoder);
        self.surface.destroy();
        if let Some(textures) = self.path_textures.take() {
            textures.retire(&mut self.retired);
        }
        self.retired.destroy(&self.gpu);
        self.backdrop_textures.destroy(&self.gpu);
        if let Some((texture, view)) = self.hdr_scene.take() {
            self.gpu.destroy_texture_view(view);
            self.gpu.destroy_texture(texture);
        }
        for (_, import) in self.videos.drain() {
            for (texture, view) in import.planes {
                self.gpu.destroy_texture_view(view);
                self.gpu.destroy_texture(texture);
            }
        }
        for (_, import) in self.dma_bufs.drain() {
            self.gpu.destroy_texture_view(import.view);
            self.gpu.destroy_texture(import.texture);
        }
    }

    /// Blurs a leading part of `backdrops` (one batch) from the frame into
    /// the scratch textures. Returns how many backdrops that covers, and the
    /// instances drawing them from there with the number of downsamples,
    /// if any is visible. The main pass must be ended.
    fn blur_backdrops(
        &mut self,
        frame: gpu::Texture,
        backdrops: &[Backdrop],
    ) -> (usize, Option<(Vec<BackdropInstance>, u32)>) {
        let size = self.surface_config.size;
        let (consumed, plan) = backdrop::plan(backdrops, size.width, size.height);
        let Some(plan) = plan else {
            return (consumed, None);
        };
        let pipelines = self.pipelines();
        self.backdrop_textures
            .prepare(&self.gpu, &mut self.command_encoder, &plan);

        let (copy, _) = self.backdrop_textures.copy();
        if let mut transfer = self.command_encoder.transfer("backdrop copy") {
            for (_, from, to) in &plan.boxes {
                transfer.copy_texture_to_texture(
                    gpu::TexturePiece {
                        texture: frame,
                        mip_level: 0,
                        array_layer: 0,
                        origin: [from.x, from.y, 0],
                    },
                    gpu::TexturePiece {
                        texture: copy,
                        mip_level: 0,
                        array_layer: 0,
                        origin: [to.x, to.y, 0],
                    },
                    gpu::Extent {
                        width: from.w,
                        height: from.h,
                        depth: 1,
                    },
                );
            }
        }

        let regions: Vec<BlurRegion> = plan
            .boxes
            .iter()
            .map(|(_, _, to)| BlurRegion {
                origin: [to.x as f32, to.y as f32],
                size: [to.w as f32, to.h as f32],
            })
            .collect();
        let regions_buf = unsafe { self.instance_belt.alloc_typed(&regions, &self.gpu) };
        let extent = |e: gpu::Extent| [e.width as f32, e.height as f32];
        let scale = |level: u32| 1.0 / (1u32 << level) as f32;
        // One pass over every box: `src` and `dst` are a texture, its size
        // and the level its boxes are at.
        let blur_pass = |encoder: &mut gpu::CommandEncoder,
                         pipeline: &gpu::RenderPipeline,
                         src: (gpu::TextureView, gpu::Extent, u32),
                         dst: (gpu::TextureView, gpu::Extent, u32),
                         direction: [f32; 2]| {
            if let mut pass = encoder.render(
                "backdrop blur",
                gpu::RenderTargetSet {
                    colors: &[gpu::RenderTarget {
                        view: dst.0,
                        init_op: gpu::InitOp::Load,
                        finish_op: gpu::FinishOp::Store,
                    }],
                    depth_stencil: None,
                },
            ) {
                let mut encoder = pass.with(pipeline);
                encoder.bind(
                    0,
                    &ShaderBlurData {
                        blur_params: BlurParams {
                            src_size: extent(src.1),
                            dst_size: extent(dst.1),
                            direction,
                            src_scale: scale(src.2),
                            dst_scale: scale(dst.2),
                            sigma: plan.sigma,
                            taps: plan.taps,
                            pad: [0; 2],
                        },
                        t_blur: src.0,
                        s_blur: self.atlas_sampler,
                        b_blur_regions: regions_buf,
                    },
                );
                encoder.draw(0, 4, 0, regions.len() as u32);
            }
        };

        let textures = &self.backdrop_textures;
        let at = |(view, size): (gpu::TextureView, gpu::Extent), level: u32| (view, size, level);
        for level in 1..=plan.levels {
            blur_pass(
                &mut self.command_encoder,
                &pipelines.blur_down,
                at(textures.down(level - 1), level - 1),
                at(textures.down(level), level),
                [0.0; 2],
            );
        }
        let smallest = at(textures.down(plan.levels), plan.levels);
        let horizontal = at(textures.horizontal(plan.levels), plan.levels);
        let blurred = at(textures.blurred(plan.levels), plan.levels);
        blur_pass(
            &mut self.command_encoder,
            &pipelines.blur_gaussian,
            smallest,
            horizontal,
            [1.0, 0.0],
        );
        blur_pass(
            &mut self.command_encoder,
            &pipelines.blur_gaussian,
            horizontal,
            blurred,
            [0.0, 1.0],
        );

        let instances = plan
            .boxes
            .iter()
            .map(|&(index, from, to)| {
                let backdrop = &backdrops[index];
                let radii = backdrop.corner_radii;
                BackdropInstance {
                    bounds: backdrop.bounds.into(),
                    content_mask: (&backdrop.content_mask).into(),
                    corner_radii: [
                        radii.top_left.0,
                        radii.top_right.0,
                        radii.bottom_right.0,
                        radii.bottom_left.0,
                    ],
                    frame_origin: [from.x as f32, from.y as f32],
                    atlas_origin: [to.x as f32, to.y as f32],
                    region_size: [to.w as f32, to.h as f32],
                    opacity: backdrop.opacity,
                    dither: backdrop.dither,
                    saturation: backdrop.saturation,
                    pad: 0.,
                }
            })
            .collect();
        (consumed, Some((instances, plan.levels)))
    }

    pub fn draw(&mut self, scene: &Scene) {
        // A lost GPU draws nothing (`device_lost`).
        if self.device_lost() {
            return;
        }
        // An image the compositor isn't holding; with none, the
        // frame waits for the next request.
        #[cfg(target_os = "ios")]
        self.surface.copied_from(scene.has_backdrops());
        let Some(index) = self.surface.acquire() else {
            return;
        };
        let started = std::time::Instant::now();
        let size = self.surface_config.size;
        self.damage
            .frame(scene, size.width.max(1), size.height.max(1));
        // Imports no producer has handed over for a while are done
        // on the GPU (it's never more than a frame behind): freed.
        {
            self.frame_count += 1;
            let now = self.frame_count;
            let stale: Vec<u64> = self
                .dma_bufs
                .iter()
                .filter(|(_, import)| now - import.used > DMA_BUF_KEPT_FRAMES)
                .map(|(key, _)| *key)
                .collect();
            for key in stale {
                if let Some(import) = self.dma_bufs.remove(&key) {
                    self.gpu.destroy_texture_view(import.view);
                    self.gpu.destroy_texture(import.texture);
                }
            }
            // A video's go as soon as its decoder has let go of the buffer:
            // going through a film leaves many behind, and each is large.
            let gpu = &self.gpu;
            self.videos.retain(|_, import| {
                let kept = now - import.used <= 2 || std::sync::Arc::strong_count(&import.fd) > 1;
                if !kept {
                    for (texture, view) in import.planes {
                        gpu.destroy_texture_view(view);
                        gpu.destroy_texture(texture);
                    }
                }
                kept
            });
        }
        self.command_encoder.start();
        if let Some(times) = self.frame_times.as_mut() {
            // The GPU's times for this encoder's last frame, now done.
            times.gpu(self.command_encoder.timings());
        }
        self.atlas.before_frame(&mut self.command_encoder);
        // Dma-bufs new this frame are imported before any drawing,
        // so their textures can be readied for sampling.
        for surface in scene.surfaces() {
            if let SurfaceSource::DmaBuf(frame) = &surface.source
                && !self.dma_bufs.contains_key(&frame.key)
                && let Some(texture) =
                    Self::import_dma_buf(&self.gpu, &mut self.dma_bufs, self.frame_count, frame)
            {
                self.command_encoder.init_texture(texture);
            }
            if let SurfaceSource::Video(frame) = &surface.source
                && !self.videos.contains_key(&frame.key)
                && let Some(import) = Self::import_video(&self.gpu, frame, self.frame_count)
            {
                for (texture, _) in import.planes {
                    self.command_encoder.init_texture(texture);
                }
                self.videos.insert(frame.key, import);
            }
        }

        self.shared_images.acquire(
            &self.gpu,
            &mut self.command_encoder,
            scene.surfaces(),
            self.frame_count,
        );
        let frame = self.surface.frame(index);
        self.command_encoder.init_texture(frame.texture());
        // In HDR the scene is drawn into its own target, then converted
        // into the frame (`fs_output`); in SDR, into the frame itself.
        let (target, target_view) = match self.hdr_scene {
            Some((texture, view)) => {
                self.command_encoder.init_texture(texture);
                (texture, view)
            }
            None => (frame.texture(), frame.texture_view()),
        };

        let globals = self.globals();
        let pipelines = self.pipelines();

        let mut pass = self.command_encoder.render(
            "main",
            gpu::RenderTargetSet {
                colors: &[gpu::RenderTarget {
                    view: target_view,
                    init_op: gpu::InitOp::Clear(gpu::TextureColor::TransparentBlack),
                    finish_op: gpu::FinishOp::Store,
                }],
                depth_stencil: None,
            },
        );

        // What a picture covers isn't drawn under it.
        let cover = cover(scene, |key| self.dma_bufs.contains_key(&key));
        let mut quads_drawn = Drawn::of(scene.quads());
        let mut shadows_drawn = Drawn::of(scene.shadows());
        let mut underlines_drawn = Drawn::of(scene.underlines());
        let mut mono_drawn = Drawn::of(scene.monochrome_sprites());
        let mut poly_drawn = Drawn::of(scene.polychrome_sprites());
        for (at, batch) in scene.batches().enumerate() {
            let hidden = cover.filter(|(over, _)| at < *over).map(|(_, hole)| hole);
            match batch {
                PrimitiveBatch::Quads(quads) => {
                    let (buffer, from) = quads_drawn.next(quads.len(), &mut self.instance_belt, &self.gpu);
                    let hidden = hidden.or_else(|| match quads {
                        [quad] => within_border(quad),
                        _ => None,
                    });
                    let mut encoder = pass.with(&pipelines.quads);
                    encoder.bind_kept(0, quads_drawn.group(None), || ShaderQuadsData {
                        globals,
                        b_quads: buffer,
                    });
                    draw_around(&mut encoder, hidden, size, |encoder| {
                        encoder.draw(0, 4, from, quads.len() as u32);
                    });
                }
                PrimitiveBatch::Shadows(shadows) => {
                    let (buffer, from) = shadows_drawn.next(shadows.len(), &mut self.instance_belt, &self.gpu);
                    let mut encoder = pass.with(&pipelines.shadows);
                    encoder.bind_kept(0, shadows_drawn.group(None), || ShaderShadowsData {
                        globals,
                        b_shadows: buffer,
                    });
                    draw_around(&mut encoder, hidden, size, |encoder| {
                        encoder.draw(0, 4, from, shadows.len() as u32);
                    });
                }
                PrimitiveBatch::Paths(paths) => {
                    let Some(first_path) = paths.first() else {
                        continue;
                    };
                    let size = self.surface_config.size;
                    let Some(area) = PathArea::of(paths, size.width, size.height) else {
                        continue;
                    };
                    drop(pass);
                    let textures = self.draw_paths_to_intermediate(paths, &area);
                    pass = self.command_encoder.render(
                        "main",
                        gpu::RenderTargetSet {
                            colors: &[gpu::RenderTarget {
                                view: target_view,
                                init_op: gpu::InitOp::Load,
                                finish_op: gpu::FinishOp::Store,
                            }],
                            depth_stencil: None,
                        },
                    );
                    let mut encoder = pass.with(&pipelines.paths);
                    // When copying paths from the intermediate texture to the drawable,
                    // each pixel must only be copied once, in case of transparent paths.
                    //
                    // If all paths have the same draw order, then their bounds are all
                    // disjoint, so we can copy each path's bounds individually. If this
                    // batch combines different draw orders, we perform a single copy
                    // for a minimal spanning rect.
                    let sprites = if paths.last().unwrap().order() == first_path.order() {
                        paths
                            .iter()
                            .map(|path| PathSprite {
                                bounds: path.clipped_bounds(),
                            })
                            .collect()
                    } else {
                        let mut bounds = first_path.clipped_bounds();
                        for path in paths.iter().skip(1) {
                            bounds = bounds.union(&path.clipped_bounds());
                        }
                        vec![PathSprite { bounds }]
                    };
                    let instance_buf =
                        unsafe { self.instance_belt.alloc_typed(&sprites, &self.gpu) };
                    encoder.bind(
                        0,
                        &ShaderPathsData {
                            globals,
                            path_origin: [area.origin.0 as f32, area.origin.1 as f32],
                            t_sprite: textures.view,
                            s_sprite: self.atlas_sampler,
                            b_path_sprites: instance_buf,
                        },
                    );
                    encoder.draw(0, 4, 0, sprites.len() as u32);
                }
                PrimitiveBatch::Underlines(underlines) => {
                    let (buffer, from) = underlines_drawn.next(underlines.len(), &mut self.instance_belt, &self.gpu);
                    let mut encoder = pass.with(&pipelines.underlines);
                    encoder.bind_kept(0, underlines_drawn.group(None), || ShaderUnderlinesData {
                        globals,
                        b_underlines: buffer,
                    });
                    encoder.draw(0, 4, from, underlines.len() as u32);
                }
                PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    sprites,
                } => {
                    let (buffer, from) = mono_drawn.next(sprites.len(), &mut self.instance_belt, &self.gpu);
                    let Some(tex_info) = self.atlas.get_texture_info(texture_id) else {
                        continue;
                    };
                    let mut encoder = pass.with(&pipelines.mono_sprites);
                    encoder.bind_kept(0, mono_drawn.group(Some(texture_id)), || ShaderMonoSpritesData {
                        globals,
                        gamma_ratios: self.rendering_parameters.gamma_ratios,
                        grayscale_enhanced_contrast: self
                            .rendering_parameters
                            .grayscale_enhanced_contrast,
                        t_sprite: tex_info.raw_view,
                        s_sprite: self.atlas_sampler,
                        b_mono_sprites: buffer,
                    });
                    encoder.draw(0, 4, from, sprites.len() as u32);
                }
                PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    sprites,
                } => {
                    let (buffer, from) = poly_drawn.next(sprites.len(), &mut self.instance_belt, &self.gpu);
                    let Some(tex_info) = self.atlas.get_texture_info(texture_id) else {
                        continue;
                    };
                    let mut encoder = pass.with(&pipelines.poly_sprites);
                    encoder.bind_kept(0, poly_drawn.group(Some(texture_id)), || ShaderPolySpritesData {
                        globals,
                        t_sprite: tex_info.raw_view,
                        s_sprite: self.atlas_sampler,
                        b_poly_sprites: buffer,
                    });
                    encoder.draw(0, 4, from, sprites.len() as u32);
                }
                PrimitiveBatch::Surfaces(surfaces) => {
                    for surface in surfaces {
                        let radii = &surface.corner_radii;
                        let surface_locals = SurfaceParams {
                            bounds: surface.bounds.into(),
                            content_mask: (&surface.content_mask).into(),
                            corner_radii: [
                                radii.top_left.0,
                                radii.top_right.0,
                                radii.bottom_right.0,
                                radii.bottom_left.0,
                            ],
                            opacity: surface.opacity,
                            alpha: match &surface.source {
                                SurfaceSource::DmaBuf(_) if surface.opaque => 2,
                                SurfaceSource::DmaBuf(_) => 0,
                                _ => 1,
                            },
                            grayscale: u32::from(surface.grayscale),
                            hdr_peak: match &surface.source {
                                SurfaceSource::Mapped(frame) => frame.hdr_peak().unwrap_or(0.0),
                                SurfaceSource::Shared(frame) => frame.descriptor().hdr_peak.unwrap_or(0.0),
                                SurfaceSource::Video(frame) => frame.colour.hdr_peak().unwrap_or(0.0),
                                SurfaceSource::DmaBuf(_) => 0.0,
                            },
                        };
                        let view = match &surface.source {
                            SurfaceSource::Mapped(frame) => {
                                let Some(pixels) = self.mapped_images.bind(frame) else {
                                    continue;
                                };
                                let (width, height) = frame.dimensions();
                                let mut encoder = pass.with(&pipelines.mapped_surfaces);
                                encoder.bind(0, &ShaderMappedSurfaceData {
                                    globals,
                                    surface_locals,
                                    mapped_extent: [width, height],
                                    b_mapped_pixels: pixels,
                                });
                                encoder.draw(0, 4, 0, 1);
                                continue;
                            }
                            SurfaceSource::Video(frame) => {
                                let Some(import) = self.videos.get_mut(&frame.key) else {
                                    continue;
                                };
                                import.used = self.frame_count;
                                let [(_, luma), (_, chroma)] = import.planes;
                                let mut encoder = pass.with(&pipelines.video);
                                encoder.bind(0, &ShaderVideoData {
                                    globals,
                                    surface_locals,
                                    video: VideoParams::of(frame),
                                    t_luma: luma,
                                    t_chroma: chroma,
                                    s_surface: self.atlas_sampler,
                                });
                                encoder.draw(0, 4, 0, 1);
                                continue;
                            }
                            SurfaceSource::DmaBuf(frame) => {
                                let Some(import) = self.dma_bufs.get_mut(&frame.key) else {
                                    continue;
                                };
                                import.used = self.frame_count;
                                import.view
                            }
                            SurfaceSource::Shared(frame) => {
                                let Some(view) = self.shared_images.view(frame, self.frame_count)
                                else {
                                    continue;
                                };
                                view
                            }
                        };
                        let mut encoder = pass.with(&pipelines.rgba_surfaces);
                        encoder.bind(
                            0,
                            &ShaderRgbaSurfaceData {
                                globals,
                                surface_locals,
                                t_surface: view,
                                s_surface: self.atlas_sampler,
                            },
                        );
                        encoder.draw(0, 4, 0, 1);
                    }
                }
                // Like paths: end the main pass, blur from a copy of the
                // frame so far, and resume to draw the blurred copies. A
                // batch too big for one scratch atlas goes in parts (its
                // boxes are disjoint, so the parts don't see each other).
                // Linux only, where frames can be copied from.
                PrimitiveBatch::Backdrops(mut backdrops) => {
                    while !backdrops.is_empty() {
                        drop(pass);
                        let (consumed, blurred) = self.blur_backdrops(target, backdrops);
                        backdrops = &backdrops[consumed..];
                        pass = self.command_encoder.render(
                            "main",
                            gpu::RenderTargetSet {
                                colors: &[gpu::RenderTarget {
                                    view: target_view,
                                    init_op: gpu::InitOp::Load,
                                    finish_op: gpu::FinishOp::Store,
                                }],
                                depth_stencil: None,
                            },
                        );
                        let Some((instances, levels)) = blurred else {
                            continue;
                        };
                        let (view, size) = self.backdrop_textures.blurred(levels);
                        let (_, copy) = self.backdrop_textures.copy();
                        let instance_buf =
                            unsafe { self.instance_belt.alloc_typed(&instances, &self.gpu) };
                        let mut encoder = pass.with(&pipelines.backdrops);
                        encoder.bind(
                            0,
                            &ShaderBackdropsData {
                                globals,
                                backdrop_params: BackdropParams {
                                    texture_size: [size.width as f32, size.height as f32],
                                    scale: 1.0 / (1u32 << levels) as f32,
                                    pad: 0,
                                },
                                t_blur: view,
                                t_backdrop_copy: copy,
                                s_blur: self.atlas_sampler,
                                b_backdrops: instance_buf,
                            },
                        );
                        encoder.draw(0, 4, 0, instances.len() as u32);
                    }
                }
            }
        }
        drop(pass);

        if self.hdr_scene.is_some() {
            if let mut pass = self.command_encoder.render(
                "output",
                gpu::RenderTargetSet {
                    colors: &[gpu::RenderTarget {
                        view: frame.texture_view(),
                        init_op: gpu::InitOp::DontCare,
                        finish_op: gpu::FinishOp::Store,
                    }],
                    depth_stencil: None,
                },
            ) {
                let mut encoder = pass.with(&pipelines.output);
                encoder.bind(
                    0,
                    &ShaderOutputData {
                        globals,
                        t_output: target_view,
                    },
                );
                encoder.draw(0, 3, 0, 1);
            }
        }

        self.shared_images.release(&mut self.command_encoder);
        let (sync_point, fence) = self.surface.submit(&mut self.command_encoder, index);

        self.instance_belt.flush(&sync_point);
        self.instance_belt.trim(&self.gpu);
        self.atlas.after_frame(&sync_point);
        self.retired.submitted(&sync_point);
        self.retired.collect(&self.gpu);

        self.wait_for_gpu();
        self.backdrop_textures.after_frame(&self.gpu);
        // Re-entering a tab should not allocate fresh GPU memory on each
        // transition. Drop large targets on the first pathless frame, when
        // the previous submission has finished, even if the window goes idle.
        if let Some(target) = &self.path_textures
            && expire_paths(
                self.frame_count - target.used,
                target.size,
                self.surface.info().format.block_info().size,
                self.rendering_parameters.path_sample_count,
            )
            && let Some(textures) = self.path_textures.take()
        {
            let mut unused = Retired::default();
            textures.retire(&mut unused);
            unused.destroy(&self.gpu);
        }
        // The compositor gets the image once the GPU has finished it.
        // Where nothing else waits for that (shm frames, older kernels),
        // the CPU does here.
        if self.surface.hand_over(index, fence)
            || super::context::wait_for_gpu(&self.gpu, &sync_point, &self.lost)
        {
            self.surface.finish(index);
        }
        self.shared_images.submitted();
        self.mapped_images.submitted();
        self.last_sync_point = Some(sync_point);
        if let Some(times) = self.frame_times.as_mut() {
            times.cpu(started.elapsed());
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Has nothing left out, to compare with.
    static DRAWS_WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whole pixels: left, top, right and bottom.
type Hole = [i32; 4];

/// The whole pixels that are at least `by` within `bounds`, if they're enough
/// for leaving them out to be worth it.
fn hole(bounds: Bounds<ScaledPixels>, by: f32) -> Option<Hole> {
    #[cfg(test)]
    if DRAWS_WHOLE.get() {
        return None;
    }
    let end = bounds.bottom_right();
    let hole = [
        (bounds.origin.x.0 + by).ceil().max(0.) as i32,
        (bounds.origin.y.0 + by).ceil().max(0.) as i32,
        (end.x.0 - by).floor() as i32,
        (end.y.0 - by).floor() as i32,
    ];
    (hole[2] - hole[0] >= 256 && hole[3] - hole[1] >= 256).then_some(hole)
}

fn widest(radii: &skaera_core::Corners<ScaledPixels>) -> f32 {
    let radii = [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left];
    radii.iter().fold(0., |widest, radius| radius.0.max(widest))
}

/// At the diagonal of a round corner, each coordinate of the circle's
/// radius is r / sqrt(2). Leave one more pixel for antialiasing.
fn corner_inset(radius: f32) -> f32 {
    radius * (1. - std::f32::consts::FRAC_1_SQRT_2) + 1.
}

/// Where the last opaque picture hides all that's under it, and which batch
/// it's in. None if what's under it is blurred before then: a blur's edges
/// show what's further in.
fn cover(scene: &Scene, is_drawn: impl Fn(u64) -> bool) -> Option<(usize, Hole)> {
    // Most frames have no picture.
    scene.surfaces().first()?;
    let mut found = None;
    let mut blurred = false;
    for (at, batch) in scene.batches().enumerate() {
        match batch {
            PrimitiveBatch::Backdrops(_) => blurred = true,
            PrimitiveBatch::Surfaces(surfaces) if !blurred => {
                for surface in surfaces {
                    let SurfaceSource::DmaBuf(frame) = &surface.source else {
                        continue;
                    };
                    if !surface.opaque || surface.opacity < 1. || !is_drawn(frame.key) {
                        continue;
                    }
                    let mask = &surface.content_mask;
                    let seen = surface.bounds.intersect(&mask.bounds);
                    let round = widest(&surface.corner_radii).max(widest(&mask.corner_radii));
                    if let Some(hole) = hole(seen, corner_inset(round)) {
                        found = Some((at, hole));
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The inside of a border with nothing in it, such as a window's outline.
fn within_border(quad: &Quad) -> Option<Hole> {
    if !quad.background.is_transparent() {
        return None;
    }
    let widths = &quad.border_widths;
    let widths = [widths.top, widths.right, widths.bottom, widths.left];
    let widest_border = widths.iter().fold(0., |widest, width| width.0.max(widest));
    hole(quad.bounds, widest_border + corner_inset(widest(&quad.corner_radii)))
}

/// Draws all but what's in `hole`: the GPU works out every pixel of a shape,
/// even those that turn out to be hidden or empty.
fn draw_around(
    encoder: &mut gpu::PipelineEncoder,
    hole: Option<Hole>,
    size: gpu::Extent,
    draw: impl Fn(&mut gpu::PipelineEncoder),
) {
    let Some([left, top, right, bottom]) = hole else {
        return draw(encoder);
    };
    let (width, height) = (size.width as i32, size.height as i32);
    let (right, bottom) = (right.min(width), bottom.min(height));
    // A hole that starts past the edge would make a side begin outside the
    // frame, which Metal doesn't allow.
    let (left, top) = (left.min(width), top.min(height));
    let scissor = |[left, top, right, bottom]: Hole| gpu::ScissorRect {
        x: left,
        y: top,
        w: (right - left).max(0) as u32,
        h: (bottom - top).max(0) as u32,
    };
    let around = [
        [0, 0, width, top],
        [0, top, left, bottom],
        [right, top, width, bottom],
        [0, bottom, width, height],
    ];
    for side in around {
        let side = scissor(side);
        if side.w > 0 && side.h > 0 {
            encoder.set_scissor_rect(&side);
            draw(encoder);
        }
    }
    encoder.set_scissor_rect(&scissor([0, 0, width, height]));
}

/// The frame's shapes of one kind: uploaded together, and each batch of them
/// draws its part of that, so what a batch binds is made once.
struct Drawn<'a, T> {
    all: &'a [T],
    buffer: Option<gpu::BufferPiece>,
    done: usize,
    /// What's bound for them, for each texture they're from.
    groups: Vec<(Option<skaera_core::platform::AtlasTextureId>, Option<gpu::KeptGroup>)>,
}

impl<'a, T> Drawn<'a, T> {
    fn of(all: &'a [T]) -> Self {
        Drawn {
            all,
            buffer: None,
            done: 0,
            groups: Vec::new(),
        }
    }

    /// The next `count` of them: where they all are, and which is the first.
    fn next(
        &mut self,
        count: usize,
        belt: &mut BufferBelt,
        gpu: &gpu::Context,
    ) -> (gpu::BufferPiece, u32) {
        let all = self.all;
        let buffer = *self
            .buffer
            .get_or_insert_with(|| unsafe { belt.alloc_typed(all, gpu) });
        let from = self.done as u32;
        self.done += count;
        (buffer, from)
    }

    fn group(&mut self, texture: Option<skaera_core::platform::AtlasTextureId>) -> &mut Option<gpu::KeptGroup> {
        let at = self.groups.iter().position(|(of, _)| *of == texture);
        let at = at.unwrap_or_else(|| {
            self.groups.push((texture, None));
            self.groups.len() - 1
        });
        &mut self.groups[at].1
    }
}

/// With `SKAERA_MEASUREMENTS`, frames' times, printed to standard error
/// every two seconds of drawing: how long the CPU took to build and submit
/// each frame (and wait, where it does), and how long the GPU took over
/// each pass, on average and at worst.
#[derive(Default)]
struct FrameTimes {
    since: Option<std::time::Instant>,
    frames: u32,
    cpu: std::time::Duration,
    cpu_worst: std::time::Duration,
    gpu_frames: u32,
    gpu: std::time::Duration,
    gpu_worst: std::time::Duration,
    passes: std::collections::BTreeMap<String, std::time::Duration>,
}

impl FrameTimes {
    fn gpu(&mut self, timings: &gpu::Timings) {
        if timings.is_empty() {
            return;
        }
        let mut frame = std::time::Duration::ZERO;
        for (pass, time) in timings {
            *self.passes.entry(pass.clone()).or_default() += *time;
            frame += *time;
        }
        self.gpu_frames += 1;
        self.gpu += frame;
        self.gpu_worst = self.gpu_worst.max(frame);
    }

    fn cpu(&mut self, time: std::time::Duration) {
        let since = *self.since.get_or_insert_with(std::time::Instant::now);
        self.frames += 1;
        self.cpu += time;
        self.cpu_worst = self.cpu_worst.max(time);
        if since.elapsed() < std::time::Duration::from_secs(2) {
            return;
        }
        let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.;
        let gpu_frames = self.gpu_frames.max(1);
        let passes = self
            .passes
            .iter()
            .map(|(pass, time)| format!("{pass} {:.2}", ms(*time) / f64::from(gpu_frames)))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!(
            "frames: {} in {:.1} s, cpu {:.2} ms (worst {:.2}), gpu {:.2} ms (worst {:.2}): {passes}",
            self.frames,
            since.elapsed().as_secs_f64(),
            ms(self.cpu) / f64::from(self.frames),
            ms(self.cpu_worst),
            ms(self.gpu) / f64::from(gpu_frames),
            ms(self.gpu_worst),
        );
        *self = Self::default();
    }
}

/// Path textures grow in steps of this many pixels.
const PATH_TEXTURE_STEP: u32 = 128;

/// Limit the retained texel payload per window, including the resolve target.
fn expire_paths(idle: u64, size: (u32, u32), texel_bytes: u8, samples: u32) -> bool {
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    const KEEP_FRAMES: u64 = 120;
    let copies = if samples > 1 { samples + 1 } else { 1 };
    let bytes = u64::from(size.0) * u64::from(size.1) * u64::from(texel_bytes) * u64::from(copies);
    idle > KEEP_FRAMES || (idle != 0 && bytes > MAX_BYTES)
}

/// Where a path batch is rasterized (`BladeRenderer::path_textures`).
#[derive(Clone, Copy)]
struct PathTextures {
    used: u64,
    size: (u32, u32),
    texture: gpu::Texture,
    view: gpu::TextureView,
    /// Multisampled, resolved into `texture`.
    msaa: Option<(gpu::Texture, gpu::TextureView)>,
}

impl PathTextures {
    fn retire(self, retired: &mut Retired) {
        retired.texture(self.texture, self.view);
        if let Some((texture, view)) = self.msaa {
            retired.texture(texture, view);
        }
    }
}

/// The part of the frame a path batch covers, in whole pixels: the union
/// of its paths' clipped bounds, within the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PathArea {
    origin: (u32, u32),
    size: (u32, u32),
}

impl PathArea {
    /// None when nothing of them is in the frame.
    fn of(paths: &[Path<ScaledPixels>], width: u32, height: u32) -> Option<Self> {
        let bounds = paths
            .iter()
            .map(|path| path.clipped_bounds())
            .reduce(|a, b| a.union(&b))?;
        let clamp = |v: f32, max: u32| v.clamp(0., max as f32) as u32;
        let left = clamp(bounds.origin.x.0.floor(), width);
        let top = clamp(bounds.origin.y.0.floor(), height);
        let right = clamp((bounds.origin.x.0 + bounds.size.width.0).ceil(), width);
        let bottom = clamp((bounds.origin.y.0 + bounds.size.height.0).ceil(), height);
        (right > left && bottom > top).then_some(Self {
            origin: (left, top),
            size: (right - left, bottom - top),
        })
    }
}

/// GPU resources dropped while a frame may still use them, destroyed once
/// the GPU is past the sync point of the first frame submitted after.
#[derive(Default)]
struct Retired {
    /// Retired since the last submission.
    pending: Vec<(gpu::Texture, gpu::TextureView)>,
    waiting: Vec<(gpu::SyncPoint, Vec<(gpu::Texture, gpu::TextureView)>)>,
}

impl Retired {
    fn texture(&mut self, texture: gpu::Texture, view: gpu::TextureView) {
        self.pending.push((texture, view));
    }

    /// Call with each frame's sync point once it's submitted.
    fn submitted(&mut self, sync_point: &gpu::SyncPoint) {
        if !self.pending.is_empty() {
            let pending = std::mem::take(&mut self.pending);
            self.waiting.push((sync_point.clone(), pending));
        }
    }

    /// Destroys what the GPU is done with.
    fn collect(&mut self, gpu: &gpu::Context) {
        self.waiting.retain(|(sync_point, textures)| {
            let done = gpu.wait_for(sync_point, 0) == Ok(true);
            if done {
                for &(texture, view) in textures {
                    gpu.destroy_texture_view(view);
                    gpu.destroy_texture(texture);
                }
            }
            !done
        });
    }

    /// Destroys everything: the GPU must be idle.
    fn destroy(&mut self, gpu: &gpu::Context) {
        let waiting = self.waiting.drain(..).flat_map(|(_, textures)| textures);
        for (texture, view) in waiting.chain(self.pending.drain(..)) {
            gpu.destroy_texture_view(view);
            gpu.destroy_texture(texture);
        }
    }
}

fn create_path_intermediate_texture(
    gpu: &gpu::Context,
    format: gpu::TextureFormat,
    width: u32,
    height: u32,
) -> (gpu::Texture, gpu::TextureView) {
    let texture = gpu.create_texture(gpu::TextureDesc {
        name: "path intermediate",
        format,
        size: gpu::Extent {
            width,
            height,
            depth: 1,
        },
        array_layer_count: 1,
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        usage: gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE | gpu::TextureUsage::TARGET,
        external: None,
    });
    let texture_view = gpu.create_texture_view(
        texture,
        gpu::TextureViewDesc {
            name: "path intermediate view",
            format,
            dimension: gpu::ViewDimension::D2,
            subresources: &Default::default(),
        },
    );
    (texture, texture_view)
}

fn create_msaa_texture_if_needed(
    gpu: &gpu::Context,
    format: gpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<(gpu::Texture, gpu::TextureView)> {
    if sample_count <= 1 {
        return None;
    }
    let texture_msaa = gpu.create_texture(gpu::TextureDesc {
        name: "path intermediate msaa",
        format,
        size: gpu::Extent {
            width,
            height,
            depth: 1,
        },
        array_layer_count: 1,
        mip_level_count: 1,
        sample_count,
        dimension: gpu::TextureDimension::D2,
        usage: gpu::TextureUsage::TARGET,
        external: None,
    });
    let texture_view_msaa = gpu.create_texture_view(
        texture_msaa,
        gpu::TextureViewDesc {
            name: "path intermediate msaa view",
            format,
            dimension: gpu::ViewDimension::D2,
            subresources: &Default::default(),
        },
    );

    Some((texture_msaa, texture_view_msaa))
}

/// A set of parameters that can be set using a corresponding environment variable.
struct RenderingParameters {
    // Env var: SKAERA_PATH_SAMPLE_COUNT
    // The paths' MSAA samples; 0 turns it off, for a driver that fails to
    // draw them multisampled (radv did: zed-industries/zed#26143). A
    // setting rather than a workaround, so it stays.
    path_sample_count: u32,

    // Env var: SKAERA_FONTS_GAMMA
    // Allowed range [1.0, 2.2], other values are clipped
    // Default: 1.0, no correction: a glyph's coverage blended as it is, as
    // GTK draws text, so Skaera's text matches the rest of the desktop.
    // (Zed's 1.8 imitates Windows: it pushed every soft edge of white text
    // on dark brighter, a half-covered pixel to about 0.69, which read
    // heavy and rough beside GTK's.)
    gamma_ratios: [f32; 4],
    // Env var: SKAERA_FONTS_GRAYSCALE_ENHANCED_CONTRAST
    // Allowed range: [0.0, ..), other values are clipped
    // Default: 0.0, none, as GTK (Zed's 1.0 darkens dark text's edges).
    grayscale_enhanced_contrast: f32,
}

impl RenderingParameters {
    fn from_env(gpu: &gpu::Context) -> Self {
        use std::env;

        let path_sample_count = env::var("SKAERA_PATH_SAMPLE_COUNT")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(|n: u32| n.max(1))
            .filter(|n| n.is_power_of_two() && gpu.capabilities().sample_count_mask & n != 0)
            .or_else(|| {
                [4, 2, 1]
                    .into_iter()
                    .find(|&n| (gpu.capabilities().sample_count_mask & n) != 0)
            })
            .unwrap_or(1);
        let gamma = env::var("SKAERA_FONTS_GAMMA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0_f32)
            .clamp(1.0, 2.2);
        let gamma_ratios = Self::get_gamma_ratios(gamma);
        let grayscale_enhanced_contrast = env::var("SKAERA_FONTS_GRAYSCALE_ENHANCED_CONTRAST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0_f32)
            .max(0.0);

        Self {
            path_sample_count,
            gamma_ratios,
            grayscale_enhanced_contrast,
        }
    }

    // Gamma ratios for brightening/darkening edges for better contrast
    // https://github.com/microsoft/terminal/blob/1283c0f5b99a2961673249fa77c6b986efb5086c/src/renderer/atlas/dwrite.cpp#L50
    fn get_gamma_ratios(gamma: f32) -> [f32; 4] {
        const GAMMA_INCORRECT_TARGET_RATIOS: [[f32; 4]; 13] = [
            [0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0], // gamma = 1.0
            [0.0166 / 4.0, -0.0807 / 4.0, 0.2227 / 4.0, -0.0751 / 4.0], // gamma = 1.1
            [0.0350 / 4.0, -0.1760 / 4.0, 0.4325 / 4.0, -0.1370 / 4.0], // gamma = 1.2
            [0.0543 / 4.0, -0.2821 / 4.0, 0.6302 / 4.0, -0.1876 / 4.0], // gamma = 1.3
            [0.0739 / 4.0, -0.3963 / 4.0, 0.8167 / 4.0, -0.2287 / 4.0], // gamma = 1.4
            [0.0933 / 4.0, -0.5161 / 4.0, 0.9926 / 4.0, -0.2616 / 4.0], // gamma = 1.5
            [0.1121 / 4.0, -0.6395 / 4.0, 1.1588 / 4.0, -0.2877 / 4.0], // gamma = 1.6
            [0.1300 / 4.0, -0.7649 / 4.0, 1.3159 / 4.0, -0.3080 / 4.0], // gamma = 1.7
            [0.1469 / 4.0, -0.8911 / 4.0, 1.4644 / 4.0, -0.3234 / 4.0], // gamma = 1.8
            [0.1627 / 4.0, -1.0170 / 4.0, 1.6051 / 4.0, -0.3347 / 4.0], // gamma = 1.9
            [0.1773 / 4.0, -1.1420 / 4.0, 1.7385 / 4.0, -0.3426 / 4.0], // gamma = 2.0
            [0.1908 / 4.0, -1.2652 / 4.0, 1.8650 / 4.0, -0.3476 / 4.0], // gamma = 2.1
            [0.2031 / 4.0, -1.3864 / 4.0, 1.9851 / 4.0, -0.3501 / 4.0], // gamma = 2.2
        ];

        const NORM13: f32 = ((0x10000 as f64) / (255.0 * 255.0) * 4.0) as f32;
        const NORM24: f32 = ((0x100 as f64) / (255.0) * 4.0) as f32;

        let index = ((gamma * 10.0).round() as usize).clamp(10, 22) - 10;
        let ratios = GAMMA_INCORRECT_TARGET_RATIOS[index];

        [
            ratios[0] * NORM13,
            ratios[1] * NORM24,
            ratios[2] * NORM13,
            ratios[3] * NORM24,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera_core::platform::{PaintSurface, PolychromeSprite};
    use skaera_core::{Rgba, point, px, size};

    /// A renderer drawing 300×200 shared-memory frames, where there's a GPU.
    pub(crate) fn renderer() -> Option<BladeRenderer> {
        renderer_of(true)
    }

    /// The same, for a window that's see-through or isn't.
    fn renderer_of(transparent: bool) -> Option<BladeRenderer> {
        let context = BladeContext::new().ok()?;
        BladeRenderer::new(
            &context,
            crate::Sharing::Shm,
            Default::default(),
            BladeSurfaceConfig {
                size: gpu::Extent {
                    width: 300,
                    height: 200,
                    depth: 1,
                },
                transparent,
            },
        )
        .ok()
    }

    #[test]
    fn rounded_cover_leaves_only_the_diagonal_inset_and_antialiasing() {
        // A 40px corner meets the diagonal at 11.72px. The first whole
        // pixel past the antialiasing margin starts 13px from the edge.
        assert_eq!(corner_inset(40.).ceil(), 13.);
        assert_eq!(corner_inset(0.), 1.);
    }

    /// What a picture hides, and the inside of an outline, aren't drawn, and no
    /// pixel is another for it.
    #[test]
    fn whats_left_out_was_never_seen() {
        let Ok(context) = BladeContext::new() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let size_of = gpu::Extent {
            width: 640,
            height: 520,
            depth: 1,
        };
        let config = BladeSurfaceConfig {
            size: size_of,
            transparent: true,
        };
        let sharing = crate::Sharing::Shm;
        let Ok(mut renderer) = BladeRenderer::new(&context, sharing, Default::default(), config)
        else {
            eprintln!("no GPU: skipped");
            return;
        };
        let Some((frame, texture)) = dma_buf_of(&renderer, 1, [10, 200, 30, 0]) else {
            eprintln!("no dma-bufs: skipped");
            return;
        };
        let bounds = |x: f32, y: f32, w: f32, h: f32| Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(w), ScaledPixels(h)),
        };
        let quad = |bounds, fill: Option<u32>, border: f32, radius: f32| Quad {
            order: 0,
            border_style: Default::default(),
            bounds,
            content_mask: ContentMask {
                bounds,
                ..Default::default()
            },
            background: fill.map_or_else(Default::default, |fill| skaera_core::rgb(fill).into()),
            border_color: skaera_core::rgba(0xff00_0080).into(),
            corner_radii: skaera_core::Corners::all(ScaledPixels(radius)),
            border_widths: skaera_core::Edges::all(ScaledPixels(border)),
        };
        let mut drawn = |scene: &Scene, whole| {
            DRAWS_WHOLE.set(whole);
            renderer.draw(scene);
            DRAWS_WHOLE.set(false);
            let drawn = renderer.take_drawn().unwrap();
            renderer.wait_for_gpu();
            let pixels = renderer.frames().pixels(drawn.index).unwrap().to_vec();
            renderer.release(drawn);
            pixels
        };
        // In the window, off its edges, at half pixels, and round or not.
        for at in [
            bounds(32., 24., 576., 470.),
            bounds(-40., -30., 720., 600.),
            bounds(20.5, 17.25, 500.5, 400.5),
        ] {
            for radius in [0., 30., 40., 129.5] {
                let picture = |opacity| PaintSurface {
                    order: 0,
                    bounds: at,
                    content_mask: ContentMask {
                        bounds: at,
                        corner_radii: skaera_core::Corners::all(ScaledPixels(radius)),
                        corner_bounds: at,
                    },
                    source: SurfaceSource::DmaBuf(frame.clone()),
                    corner_radii: Default::default(),
                    opacity,
                    grayscale: false,
                    opaque: true,
                    presentation: None,
                };
                let scene = |opacity, outline: Vec<Quad>| {
                    let under = [
                        quad(at, Some(0x20_40_80), 0., radius),
                        quad(bounds(5., 5., 600., 60.), Some(0xff_ff_ff), 3., 9.),
                    ];
                    Scene::of_picture_between(under, picture(opacity), outline)
                };
                let outline = quad(at, None, 2., radius);
                assert!(within_border(&outline).is_some());
                let faint = scene(0.9, vec![outline.clone()]);
                assert!(cover(&faint, |_| true).is_none());
                let spared = scene(1., vec![outline]);
                assert!(cover(&spared, |_| true).is_some());
                assert!(cover(&spared, |_| false).is_none());
                assert!(drawn(&spared, true) == drawn(&spared, false), "{at:?} {radius}");
            }
        }
        renderer.gpu.destroy_texture(texture);
        renderer.destroy();
    }

    #[test]
    fn an_image_is_made_once_there_is_a_frame_for_it() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let scene = Scene::default();
        assert_eq!(renderer.frames().images(), 1);
        renderer.draw(&scene);
        assert_eq!(renderer.frames().images(), 1);
        let first = renderer.take_drawn().unwrap();
        assert_eq!((first.index, renderer.frames().images()), (0, 2));
        renderer.draw(&scene);
        let second = renderer.take_drawn().unwrap();
        assert_eq!((second.index, renderer.frames().images()), (1, 3));
        renderer.draw(&scene);
        assert_eq!(renderer.take_drawn().unwrap().index, 2);
        assert_eq!(renderer.frames().images(), 3);
        // The compositor holds them all.
        renderer.draw(&scene);
        assert!(renderer.take_drawn().is_none());
        assert!(renderer.release(first));
        renderer.draw(&scene);
        assert_eq!(renderer.take_drawn().unwrap().index, 0);
        renderer.destroy();
    }

    #[test]
    fn a_resize_within_the_images_draws_at_the_new_size_into_the_same_ones() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let scene = Scene::default();
        renderer.draw(&scene);
        let drawn = renderer.take_drawn().unwrap();
        assert_eq!(renderer.frames().pixels(drawn.index).unwrap().len(), 300 * 200 * 4);
        let texture = renderer.frames().frame(0).texture();
        renderer.update_drawable_size(size(DevicePixels(301), DevicePixels(250)));
        assert_eq!(renderer.frames().size(), (301, 250));
        assert_eq!(renderer.frames().image_size(), (384, 256));
        assert!(renderer.frames().frame(0).texture() == texture);
        renderer.draw(&scene);
        let next = renderer.take_drawn().unwrap();
        assert_ne!(next.generation, drawn.generation);
        assert_eq!(renderer.frames().pixels(next.index).unwrap().len(), 301 * 250 * 4);
        // Past the step: new images.
        renderer.update_drawable_size(size(DevicePixels(400), DevicePixels(250)));
        assert_eq!(renderer.frames().image_size(), (512, 256));
        renderer.draw(&scene);
        assert!(renderer.take_drawn().is_some());
        renderer.destroy();
    }

    /// A 64×64 dma-buf all of one BGRA `pixel`, as another program would
    /// hand over, and its texture to free. None where they can't be made.
    fn dma_buf_of(
        renderer: &BladeRenderer,
        key: u64,
        pixel: [u8; 4],
    ) -> Option<(skaera_core::DmaBufFrame, gpu::Texture)> {
        use std::os::fd::{FromRawFd as _, OwnedFd};
        let gpu = &renderer.gpu;
        let size = gpu::Extent {
            width: 64,
            height: 64,
            depth: 1,
        };
        let texture = gpu.create_dma_buf_texture(
            gpu::TextureDesc {
                name: "handed over",
                format: gpu::TextureFormat::Bgra8Unorm,
                size,
                array_layer_count: 1,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                usage: gpu::TextureUsage::TARGET | gpu::TextureUsage::COPY,
                external: Some(gpu::ExternalMemorySource::Dma(None)),
            },
            &[0],
        )?;
        let pixels = pixel.repeat(64 * 64);
        let buffer = gpu.create_buffer(gpu::BufferDesc {
            name: "handed over",
            size: pixels.len() as u64,
            memory: gpu::Memory::Upload,
        });
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), buffer.data(), pixels.len()) };
        gpu.sync_buffer(buffer);
        let mut encoder = gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "handed over",
            buffer_count: 1,
        });
        encoder.start();
        encoder.init_texture(texture);
        encoder
            .transfer("handed over")
            .copy_buffer_to_texture(buffer.into(), 64 * 4, texture.into(), size);
        let done = gpu.submit(&mut encoder);
        assert!(matches!(gpu.wait_for(&done, 10_000), Ok(true)));
        gpu.destroy_command_encoder(&mut encoder);
        gpu.destroy_buffer(buffer);
        let (fd, offset, stride) = gpu.dma_buf_layout(texture)?;
        let frame = skaera_core::DmaBufFrame {
            // The exported descriptor is ours to close.
            fd: std::sync::Arc::new(unsafe { OwnedFd::from_raw_fd(fd) }),
            key,
            width: 64,
            height: 64,
            stride: stride as u32,
            offset: offset as u32,
            modifier: gpu.dma_buf_modifier(texture),
        };
        Some((frame, texture))
    }

    /// A 64×64 video frame in shared memory, as a decoder leaves one: each
    /// pixel's brightness and colour by its place. None where it can't be
    /// made.
    fn video_of(
        deep: bool,
        colour: skaera_core::VideoColour,
        codes: impl Fn(usize, usize) -> [u16; 3],
    ) -> Option<skaera_core::VideoFrame> {
        use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
        use std::os::unix::fs::FileExt as _;
        #[repr(C)]
        struct Create {
            memfd: u32,
            flags: u32,
            offset: u64,
            size: u64,
        }
        const STRIDE: usize = 256;
        const SIZE: u64 = 64 * 1024;
        let device = std::fs::File::options().write(true).open("/dev/udmabuf").ok()?;
        let memory = unsafe {
            let fd = libc::memfd_create(c"video".as_ptr(), libc::MFD_ALLOW_SEALING);
            (fd >= 0).then(|| std::fs::File::from_raw_fd(fd))?
        };
        memory.set_len(SIZE).ok()?;
        let put = |offset: usize, code: u16| {
            // Ten bits are the top of sixteen.
            let bytes = (code << 6).to_le_bytes();
            let done = match deep {
                true => memory.write_all_at(&bytes, offset as u64),
                false => memory.write_all_at(&[code as u8], offset as u64),
            };
            done.unwrap();
        };
        let bytes = 1 + usize::from(deep);
        let chroma = STRIDE * 64;
        for y in 0..64 {
            for x in 0..64 {
                let [bright, cb, cr] = codes(x, y);
                put(y * STRIDE + x * bytes, bright);
                if x % 2 == 0 && y % 2 == 0 {
                    put(chroma + y / 2 * STRIDE + x * bytes, cb);
                    put(chroma + y / 2 * STRIDE + (x + 1) * bytes, cr);
                }
            }
        }
        let buffer = unsafe {
            libc::fcntl(memory.as_raw_fd(), libc::F_ADD_SEALS, libc::F_SEAL_SHRINK);
            let create = Create {
                memfd: memory.as_raw_fd() as u32,
                flags: 1,
                offset: 0,
                size: SIZE,
            };
            // UDMABUF_CREATE
            let fd = libc::ioctl(device.as_raw_fd(), 0x4018_7542, &create);
            (fd >= 0).then(|| OwnedFd::from_raw_fd(fd))?
        };
        Some(skaera_core::VideoFrame {
            fd: std::sync::Arc::new(buffer),
            key: 7,
            width: 64,
            height: 64,
            planes: [(0, STRIDE as u32), (chroma as u32, STRIDE as u32)],
            deep,
            modifier: 0,
            colour,
            turn: 0,
            angle: 0.,
        })
    }

    /// Draws a video frame at its own size; its pixels, as RGB.
    fn drawn_video(
        renderer: &mut BladeRenderer,
        frame: &skaera_core::VideoFrame,
    ) -> impl Fn(usize, usize) -> [u8; 3] + use<> {
        let bounds = Bounds {
            origin: point(ScaledPixels(0.), ScaledPixels(0.)),
            size: size(ScaledPixels(64.), ScaledPixels(64.)),
        };
        renderer.draw(&Scene::of_surfaces([PaintSurface {
            order: 0,
            bounds,
            content_mask: ContentMask {
                bounds,
                ..Default::default()
            },
            source: SurfaceSource::Video(frame.clone()),
            corner_radii: Default::default(),
            opacity: 1.,
            grayscale: false,
            opaque: true,
            presentation: None,
        }]));
        let drawn = renderer.take_drawn().unwrap();
        renderer.wait_for_gpu();
        let pixels = renderer.frames().pixels(drawn.index).unwrap().to_vec();
        renderer.release(drawn);
        move |x, y| {
            let start = (y * 300 + x) * 4;
            [pixels[start + 2], pixels[start + 1], pixels[start]]
        }
    }

    const SAID: skaera_core::VideoColour = skaera_core::VideoColour {
        primaries: 1,
        transfer: 1,
        matrix: 1,
        full: false,
        peak: None,
    };

    /// A decoder's codes come out as the colours they stand for, in eight
    /// bits and in ten, and turned with the picture.
    #[test]
    fn a_video_frame_shows_its_colours_the_right_way_up() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        // Red at the top left, white at the top right, blue at the bottom
        // left, black at the bottom right, in BT.709's codes.
        let codes = |x: usize, y: usize| match (x < 32, y < 32) {
            (true, true) => [63, 102, 240],
            (false, true) => [235, 128, 128],
            (true, false) => [32, 240, 118],
            (false, false) => [16, 128, 128],
        };
        let (red, white, blue, black) = ([255, 0, 0], [255; 3], [0, 0, 255], [0; 3]);
        for deep in [false, true] {
            let up = if deep { 4 } else { 1 };
            let made = video_of(deep, SAID, |x, y| codes(x, y).map(|code| code * up));
            let Some(mut frame) = made else {
                eprintln!("no shared memory: skipped");
                return;
            };
            for (turn, corners) in [
                (0, [red, white, blue, black]),
                (1, [blue, red, black, white]),
                (2, [black, blue, white, red]),
                (3, [white, black, red, blue]),
            ] {
                (frame.turn, frame.key) = (turn, 10 + u64::from(turn));
                let at = drawn_video(&mut renderer, &frame);
                let places = [(8, 8), (55, 8), (8, 55), (55, 55)];
                for ((x, y), wanted) in places.into_iter().zip(corners) {
                    let got = at(x, y);
                    let near = got.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 3);
                    assert!(near, "deep {deep} turn {turn} at {x},{y}: {got:?}, not {wanted:?}");
                }
            }
            // Turned by an angle: a quarter's is the same, and at an eighth
            // the corners are outside it.
            (frame.turn, frame.key) = (0, 20);
            frame.angle = std::f32::consts::FRAC_PI_2;
            let at = drawn_video(&mut renderer, &frame);
            for ((x, y), wanted) in [((8, 8), blue), ((55, 8), red), ((8, 55), black)] {
                let near = at(x, y).iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 3);
                assert!(near, "at an angle, {x},{y}: {:?}, not {wanted:?}", at(x, y));
            }
            frame.angle = std::f32::consts::FRAC_PI_4;
            let at = drawn_video(&mut renderer, &frame);
            let empty = at(1, 1);
            for ((x, y), wanted) in [((32, 14), red), ((50, 32), white), ((14, 32), blue)] {
                let near = at(x, y).iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 3);
                assert!(near, "at an eighth, {x},{y}: {:?}, not {wanted:?}", at(x, y));
            }
            assert_eq!([at(62, 1), at(1, 62), at(62, 62)], [empty; 3]);
        }
        renderer.destroy();
    }

    /// HDR's grey stays grey, its white is near the interface's, and what's
    /// brighter still is told from it, in a window that isn't HDR.
    #[test]
    fn an_hdr_video_is_eased_into_an_ordinary_window() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let colour = skaera_core::VideoColour {
            primaries: 9,
            transfer: 16,
            matrix: 9,
            ..SAID
        };
        // PQ's codes for 0, 20, 203 and 1000 cd/m², in ten bits.
        let codes = [64, 382, 573, 723];
        let made = video_of(true, colour, |x, _| [codes[x / 16], 512, 512]);
        let Some(frame) = made else {
            eprintln!("no shared memory: skipped");
            return;
        };
        let at = drawn_video(&mut renderer, &frame);
        let seen = [8, 24, 40, 56].map(|x| at(x, 32));
        for grey in seen {
            assert!(grey[0].abs_diff(grey[1]) <= 2 && grey[1].abs_diff(grey[2]) <= 2, "{seen:?}");
        }
        let [black, dim, white, bright] = seen.map(|grey| grey[1]);
        assert!(black <= 2 && (75..110).contains(&dim), "{seen:?}");
        assert!((200..250).contains(&white) && bright > white && bright >= 250, "{seen:?}");
        renderer.destroy();
    }

    /// What a decoder has let go of isn't held on to.
    #[test]
    fn a_video_buffer_goes_once_its_decoder_lets_go() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let Some(frame) = video_of(false, SAID, |_, _| [128; 3]) else {
            eprintln!("no shared memory: skipped");
            return;
        };
        let _ = drawn_video(&mut renderer, &frame);
        let empty = |renderer: &mut BladeRenderer| {
            for _ in 0..5 {
                renderer.draw(&Scene::default());
                let drawn = renderer.take_drawn().unwrap();
                renderer.release(drawn);
            }
        };
        empty(&mut renderer);
        assert_eq!(renderer.videos.len(), 1, "its decoder has it still");
        drop(frame);
        empty(&mut renderer);
        assert!(renderer.videos.is_empty());
        renderer.destroy();
    }

    /// A game leaves anything in the fourth byte of a frame with no alpha:
    /// its colour shows all the same. One that has alpha still blends.
    #[test]
    fn an_opaque_frame_shows_whatever_its_fourth_byte_and_others_blend() {
        for transparent in [false, true] {
            let Some(mut renderer) = renderer_of(transparent) else {
                eprintln!("no GPU: skipped");
                return;
            };
            let made = [
                dma_buf_of(&renderer, 1, [10, 200, 30, 0]),
                dma_buf_of(&renderer, 2, [0, 100, 0, 128]),
            ];
            let [Some((world, world_texture)), Some((glass, glass_texture))] = made else {
                eprintln!("no dma-bufs: skipped");
                return;
            };
            let surface = |frame: &skaera_core::DmaBufFrame, x: f32, opaque: bool| {
                let bounds = Bounds {
                    origin: point(ScaledPixels(x), ScaledPixels(0.)),
                    size: size(ScaledPixels(64.), ScaledPixels(64.)),
                };
                PaintSurface {
                    order: 0,
                    bounds,
                    content_mask: ContentMask {
                        bounds,
                        ..Default::default()
                    },
                    source: SurfaceSource::DmaBuf(frame.clone()),
                    corner_radii: Default::default(),
                    opacity: 1.,
                    grayscale: false,
                    opaque,
                    presentation: None,
                }
            };
            // The world alone, then with glass over its right half.
            let scene =
                Scene::of_surfaces([surface(&world, 0., true), surface(&glass, 32., false)]);
            renderer.draw(&scene);
            let drawn = renderer.take_drawn().unwrap();
            renderer.wait_for_gpu();
            let pixels = renderer.frames().pixels(drawn.index).unwrap();
            let at = |x: usize| {
                let start = (32 * 300 + x) * 4;
                <[u8; 4]>::try_from(&pixels[start..start + 4]).unwrap()
            };
            let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(near(at(16), [10, 200, 30, 255]), "{transparent}: {:?}", at(16));
            assert!(near(at(48), [5, 200, 15, 255]), "{transparent}: {:?}", at(48));
            // One fading in over another shows as much of it as it's faded.
            let mut half = surface(&glass, 32., true);
            half.opacity = 0.5;
            renderer.draw(&Scene::of_surfaces([surface(&world, 0., true), half]));
            let drawn = renderer.take_drawn().unwrap();
            renderer.wait_for_gpu();
            let pixels = renderer.frames().pixels(drawn.index).unwrap();
            let start = (32 * 300 + 48) * 4;
            let faded = <[u8; 4]>::try_from(&pixels[start..start + 4]).unwrap();
            assert!(near(faded, [5, 150, 15, 255]), "{transparent}: {faded:?}");
            for texture in [world_texture, glass_texture] {
                renderer.gpu.destroy_texture(texture);
            }
            renderer.destroy();
        }
    }

    /// A six-level fade across 200 rows used to show six broad bands.
    /// Look at the rendered row averages, including the reversed edge.
    #[test]
    fn header_shadows_fade_without_visible_steps() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let bounds = Bounds {
            origin: point(ScaledPixels(0.), ScaledPixels(0.)),
            size: size(ScaledPixels(300.), ScaledPixels(200.)),
        };
        let quad = |background| Quad {
            bounds,
            content_mask: ContentMask { bounds, ..Default::default() },
            background,
            ..Default::default()
        };
        for (edge, tint, page, opacity) in [
            (skaera_core::ShadowEdge::Top, 0, 0x232323, 0.19),
            (skaera_core::ShadowEdge::Bottom, 0x131313, 0x232323, 0.18),
            (skaera_core::ShadowEdge::Top, 0, 0xfafafa, 0.05),
        ] {
            let colour = skaera_core::Hsla::from(skaera_core::rgb(tint)).opacity(opacity);
            let page = skaera_core::Hsla::from(skaera_core::rgb(page));
            let shadow = edge.gradient(colour).dithered_over(page);
            renderer.draw(&Scene::of_quads([quad(page.into()), quad(shadow)]));
            let drawn = renderer.take_drawn().unwrap();
            renderer.wait_for_gpu();
            let pixels = renderer.frames().pixels(drawn.index).unwrap();
            let rows: Vec<f32> = pixels.chunks_exact(300 * 4).map(|row| {
                row.chunks_exact(4).map(|pixel| f32::from(pixel[0])).sum::<f32>() / 300.
            }).collect();
            let drop = rows[199] - rows[0];
            match edge {
                skaera_core::ShadowEdge::Top => assert!(drop > 2.),
                skaera_core::ShadowEdge::Bottom => assert!(drop < -2.),
            }
            for pair in rows.windows(2) {
                assert!((pair[0] - pair[1]).abs() < 0.4, "{edge:?}: {pair:?}");
            }
            renderer.release(drawn);
        }
        renderer.destroy();
    }

    /// A faint round light has no step in its shade from one ring to the next,
    /// each taken over all of its pixels. A GPU may round what's left of the
    /// page, so a ring can be up to half a level out, but not all at once.
    ///
    /// Faint: once more than 25 levels of a page this light go, that rounding
    /// turns from down to up, and there's a step of one level there.
    #[test]
    fn a_round_light_falls_off_evenly() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let red = |alpha| Rgba {
            a: alpha,
            ..skaera_core::rgb(0xe0301c)
        };
        // Lighter than the page in every channel, darker in some, in all.
        for (light, page) in [
            (red(0.2), 0x0f0f0f),
            (red(0.1), 0xfafafa),
            (
                Rgba {
                    a: 0.1,
                    ..skaera_core::rgb(0x202020)
                },
                0xfafafa,
            ),
        ] {
            let page = skaera_core::rgb(page);
            let quad = |background: skaera_core::Background, x: f32, width: f32| {
                let bounds = Bounds {
                    origin: point(ScaledPixels(x), ScaledPixels(0.)),
                    size: size(ScaledPixels(width), ScaledPixels(200.)),
                };
                Quad {
                    bounds,
                    content_mask: ContentMask {
                        bounds,
                        ..Default::default()
                    },
                    background,
                    ..Default::default()
                }
            };
            renderer.draw(&Scene::of_quads([
                quad(page.into(), 0., 300.),
                quad(skaera_core::radial_light(light, page), 50., 200.),
            ]));
            let drawn = renderer.take_drawn().unwrap();
            renderer.wait_for_gpu();
            let pixels = renderer.frames().pixels(drawn.index).unwrap();
            let mut rings = [([0f32; 3], 0f32); 48];
            for (at, pixel) in pixels.chunks_exact(4).enumerate() {
                let (x, y) = ((at % 300) as f32 - 149.5, (at / 300) as f32 - 99.5);
                let out = x.hypot(y) / 100.;
                let Some((off, count)) = rings.get_mut((out * 50.) as usize) else {
                    continue;
                };
                let lit = light.a * (1. - out).powi(2);
                let channels = [
                    (pixel[2], light.r, page.r),
                    (pixel[1], light.g, page.g),
                    (pixel[0], light.b, page.b),
                ];
                for (off, (got, light, page)) in off.iter_mut().zip(channels) {
                    *off += f32::from(got) - (page + (light - page) * lit) * 255.;
                }
                *count += 1.;
                assert_eq!(pixel[3], 255);
            }
            // The first few have too few pixels to go by.
            let off = rings.map(|(off, count)| off.map(|off| off / count));
            for (ring, pair) in off.windows(2).enumerate().skip(4) {
                let near = pair[0].iter().zip(pair[1]).all(|(a, b)| (a - b).abs() < 0.2);
                assert!(near, "{light:?} on {page:?}, from ring {ring}: {pair:?} levels out");
                assert!(pair[0].iter().all(|off| off.abs() < 0.6), "{light:?}: {pair:?}");
            }
            renderer.release(drawn);
        }
        renderer.destroy();
    }

    #[test]
    fn path_targets_survive_tab_switches_within_budget() {
        let size = (512, 768);
        assert!(!expire_paths(120, size, 4, 4));
        assert!(expire_paths(121, size, 4, 4));
        assert!(expire_paths(1, size, 8, 4));
        assert!(!expire_paths(0, size, 8, 4));
        assert!(!expire_paths(1, (2048, 1024), 4, 1));
        assert!(expire_paths(1, (2048, 1025), 4, 1));
    }

    #[test]
    fn paths_rasterize_into_a_texture_only_as_big_as_their_area() {
        let Some(mut renderer) = renderer() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let mut path = Path::new(point(px(10.), px(10.)));
        path.line_to(point(px(50.), px(10.)));
        path.line_to(point(px(50.), px(50.)));
        let paths = [path.scale(1.)];
        let area = PathArea {
            origin: (100, 50),
            size: (40, 300),
        };
        renderer.command_encoder.start();
        let textures = renderer.draw_paths_to_intermediate(&paths, &area);
        assert_eq!(textures.size, (128, 384));
        // Drawn into the frame from there.
        let frame = renderer.surface.frame(0);
        renderer.command_encoder.init_texture(frame.texture());
        let pipelines = renderer.pipelines();
        let globals = renderer.globals();
        let sprites = [PathSprite {
            bounds: Bounds {
                origin: point(ScaledPixels(100.), ScaledPixels(50.)),
                size: size(ScaledPixels(40.), ScaledPixels(100.)),
            },
        }];
        let instance_buf = unsafe { renderer.instance_belt.alloc_typed(&sprites, &renderer.gpu) };
        if let mut pass = renderer.command_encoder.render(
            "main",
            gpu::RenderTargetSet {
                colors: &[gpu::RenderTarget {
                    view: frame.texture_view(),
                    init_op: gpu::InitOp::Clear(gpu::TextureColor::TransparentBlack),
                    finish_op: gpu::FinishOp::Store,
                }],
                depth_stencil: None,
            },
        ) {
            let mut encoder = pass.with(&pipelines.paths);
            encoder.bind(
                0,
                &ShaderPathsData {
                    globals,
                    path_origin: [100., 50.],
                    t_sprite: textures.view,
                    s_sprite: renderer.atlas_sampler,
                    b_path_sprites: instance_buf,
                },
            );
            encoder.draw(0, 4, 0, 1);
        }
        // A smaller area keeps the textures; a bigger one grows them.
        let small = PathArea {
            origin: (0, 0),
            size: (10, 10),
        };
        renderer.frame_count += 60;
        assert_eq!(renderer.path_textures_for(&small).size, (128, 384));
        assert_eq!(renderer.path_textures.unwrap().used, renderer.frame_count);
        let wide = PathArea {
            origin: (0, 0),
            size: (300, 10),
        };
        assert_eq!(renderer.path_textures_for(&wide).size, (384, 384));
        let sync_point = renderer.gpu.submit(&mut renderer.command_encoder);
        renderer.retired.submitted(&sync_point);
        renderer.last_sync_point = Some(sync_point);
        renderer.destroy();
    }

    /// The shaders' structs are the size their Rust mirrors are (each one is
    /// checked when a window opens; this catches it without a GPU), and every
    /// resource has a place of its own in the code.
    #[test]
    fn shader_structs_match_their_rust_mirrors() {
        let shaders = &crate::shaders::SHADERS;
        shaders.check_struct_size::<GlobalParams>();
        shaders.check_struct_size::<PolychromeSprite>();
        shaders.check_struct_size::<SurfaceParams>();
        assert!(!shaders.entry_points.is_empty());
        for entry in shaders.entry_points {
            // What every SPIR-V module begins with.
            assert_eq!(entry.code[0], 0x0723_0203, "{}", entry.name);
            let words = entry.globals.iter();
            let words = words.flat_map(|global| [global.set_word, global.binding_word]);
            let words: std::collections::BTreeSet<_> = words.collect();
            assert_eq!(words.len(), entry.globals.len() * 2, "{}", entry.name);
        }
    }
}
