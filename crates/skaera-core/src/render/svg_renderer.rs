use crate::{AssetSource, DevicePixels, IsZero, Result, SharedString, Size};
use resvg::tiny_skia::Pixmap;
use std::{hash::Hash, sync::Arc};

/// When rendering SVGs, we render them at twice the size to get a higher-quality result.
pub const SMOOTH_SVG_SCALE_FACTOR: f32 = 2.;

/// An icon rasterized at a size: an atlas key.
#[derive(Clone, PartialEq, Hash, Eq)]
pub struct RenderSvgParams {
    pub(crate) path: SharedString,
    pub(crate) size: Size<DevicePixels>,
}

#[derive(Clone)]
/// Renderer for bundled SVG assets.
pub struct SvgRenderer {
    asset_source: Arc<dyn AssetSource>,
    usvg_options: Arc<usvg::Options<'static>>,
}

/// Raster dimensions for an SVG asset.
pub enum SvgSize {
    /// Explicit device-pixel dimensions.
    Size(Size<DevicePixels>),
    /// Multiplier of intrinsic dimensions.
    ScaleFactor(f32),
}

impl SvgRenderer {
    /// Create a renderer with the supplied asset source.
    pub fn new(asset_source: Arc<dyn AssetSource>) -> Self {
        let default_font_resolver = usvg::FontResolver::default_font_selector();
        let font_resolver = Box::new(
            move |font: &usvg::Font, db: &mut Arc<usvg::fontdb::Database>| {
                // The same copy of the system's fonts as SVG pictures use.
                if db.is_empty() {
                    *db = skaera_decode::system_fonts();
                }
                default_font_resolver(font, db)
            },
        );
        let options = usvg::Options {
            font_resolver: usvg::FontResolver {
                select_font: font_resolver,
                select_fallback: usvg::FontResolver::default_fallback_selector(),
            },
            // usvg's default reads any file an `<image>` names; only what's
            // in the icon itself is drawn, as in a picture.
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        Self {
            asset_source,
            usvg_options: Arc::new(options),
        }
    }

    pub(crate) fn render(
        &self,
        params: &RenderSvgParams,
    ) -> Result<Option<(Size<DevicePixels>, Vec<u8>)>> {
        anyhow::ensure!(!params.size.is_zero(), "can't render at a zero size");

        // Load the tree.
        let Some(bytes) = self.asset_source.load(&params.path)? else {
            return Ok(None);
        };

        let pixmap = self.render_pixmap(&bytes, SvgSize::Size(params.size))?;

        // Convert the pixmap's pixels into an alpha mask.
        let size = Size::new(
            DevicePixels(pixmap.width() as i32),
            DevicePixels(pixmap.height() as i32),
        );
        let alpha_mask = pixmap
            .pixels()
            .iter()
            .map(|p| p.alpha())
            .collect::<Vec<_>>();
        Ok(Some((size, alpha_mask)))
    }

    /// Rasterize a trusted application-owned SVG into a pixmap.
    pub fn render_pixmap(&self, bytes: &[u8], size: SvgSize) -> Result<Pixmap, usvg::Error> {
        let tree = self.parse(bytes)?;
        let svg_size = tree.size();
        let scale = match size {
            SvgSize::Size(size) => size.width.0 as f32 / svg_size.width(),
            SvgSize::ScaleFactor(scale) => scale,
        };
        Self::render_tree(&tree, scale)
    }

    /// Parses an SVG with this renderer's fonts.
    pub(crate) fn parse(&self, bytes: &[u8]) -> Result<usvg::Tree, usvg::Error> {
        usvg::Tree::from_data(bytes, &self.usvg_options)
    }

    /// Draws a parsed SVG at `scale` times its own size.
    pub(crate) fn render_tree(tree: &usvg::Tree, scale: f32) -> Result<Pixmap, usvg::Error> {
        let svg_size = tree.size();
        // Render the SVG to a pixmap with the specified width and height.
        let mut pixmap = resvg::tiny_skia::Pixmap::new(
            (svg_size.width() * scale) as u32,
            (svg_size.height() * scale) as u32,
        )
        .ok_or(usvg::Error::InvalidSize)?;

        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);

        resvg::render(tree, transform, &mut pixmap.as_mut());

        Ok(pixmap)
    }
}
