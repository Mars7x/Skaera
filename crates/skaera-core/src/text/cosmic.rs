use crate::collections::HashMap;
use crate::{
    Bounds, DevicePixels, Font, FontFeatures, FontId, FontMetrics, FontRun, FontStyle, FontWeight,
    GlyphId, LineLayout, Pixels, PlatformTextSystem, Point, RenderGlyphParams, ShapedGlyph,
    ShapedRun, SharedString, Size, point, size,
};
use anyhow::{Context as _, Ok, Result};
use cosmic_text::{
    Attrs, AttrsList, CacheKey, Family, Font as CosmicTextFont, FontFeatures as CosmicFontFeatures,
    FontSystem, ShapeBuffer, ShapeLine, SwashCache, SwashImage,
};

use parking_lot::RwLock;
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
};

/// A [`PlatformTextSystem`](crate::platform::PlatformTextSystem) on
/// cosmic-text: the system's fonts, shaped with rustybuzz and rasterized
/// with swash. Skaera's Wayland platform uses it.
pub struct CosmicTextSystem(RwLock<CosmicTextSystemState>);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FontKey {
    family: SharedString,
    features: FontFeatures,
}

impl FontKey {
    fn new(family: SharedString, features: FontFeatures) -> Self {
        Self { family, features }
    }
}

/// The font the app's windows are set in, where it brings its own.
static INTERFACE_FONT: OnceLock<(&'static [u8], &'static str)> = OnceLock::new();

/// Has `font`, an app's own of the name `family`, loaded and made ready with
/// the system's fonts as the app starts. To be called before making the
/// `Application`; the font is still to be added (`TextSystem::add_fonts`),
/// which then finds it there.
pub fn expect_interface_font(font: &'static [u8], family: &'static str) {
    let _ = INTERFACE_FONT.set((font, family));
}

struct CosmicTextSystemState {
    /// The [`INTERFACE_FONT`] loaded already, not to be added again.
    interface_font: Option<&'static [u8]>,
    swash_cache: SwashCache,
    /// The glyph `raster_bounds` last rendered, for `rasterize_glyph`.
    last_image: Option<(RenderGlyphParams, SwashImage)>,
    font_system: FontSystem,
    scratch: ShapeBuffer,
    /// Kept between lines for their allocations (`layout_line`).
    attrs_list: AttrsList,
    /// The attributes of a line all in one font, by that font. Most lines
    /// are, and a font's attributes never change. They're the list's
    /// defaults, not a span over the line, so there's one fewer copy to
    /// make and compare for each word.
    font_attrs: HashMap<FontId, AttrsList>,
    shape_line: ShapeLine,
    layout_lines: Vec<cosmic_text::LayoutLine>,
    /// Lines laid out since cosmic-text's shaped words were last trimmed.
    lines_since_trim: u32,
    /// Contains all already loaded fonts, including all faces. Indexed by `FontId`.
    loaded_fonts: Vec<LoadedFont>,
    /// Caches the `FontId`s associated with a specific family to avoid iterating the font database
    /// for every font face in a family.
    font_ids_by_family_cache: HashMap<FontKey, SmallVec<[FontId; 4]>>,
    /// The family fontconfig's configuration gives for sans-serif, read
    /// when the system's fonts were loaded: what `.SystemUIFont` names.
    system_sans: String,
}

struct LoadedFont {
    font: Arc<CosmicTextFont>,
    features: CosmicFontFeatures,
    /// Whether its glyphs are in colour (it has a COLR, CBDT, sbix or SVG
    /// table, as colour emoji fonts do): drawn as pictures rather than
    /// masks in the text's colour.
    is_colour: bool,
    /// The weight it's drawn at: a static face's own, or for a variable
    /// face (one file for every weight, as Inter's), the weight asked for,
    /// which shaping and drawing set its `wght` axis to.
    weight: cosmic_text::Weight,
    /// The fonts of `Font::fallbacks`, tried for characters this one has no
    /// glyph for (`CosmicTextSystemState::with_fallbacks`).
    fallbacks: SmallVec<[FontId; 2]>,
}

impl CosmicTextSystem {
    /// A text system with the system's fonts loaded.
    pub fn new() -> Self {
        // The database is loaded here rather than by `FontSystem::new`,
        // which sets sans-serif to Open Sans after fontconfig has named the
        // desktop's own.
        let (db, weight_axes) = super::system_fonts::load();
        let system_sans = db.family_name(&Family::SansSerif).to_owned();
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
        let mut font_system = FontSystem::new_with_locale_and_db(locale, db);
        font_system.know_weight_axes(weight_axes);
        let attrs_list = AttrsList::new(&Attrs::new());
        let shape_line = ShapeLine::new(
            &mut font_system,
            "",
            &attrs_list,
            cosmic_text::Shaping::Advanced,
            4,
        );

        Self(RwLock::new(CosmicTextSystemState {
            interface_font: None,
            font_system,
            system_sans,
            swash_cache: SwashCache::new(),
            last_image: None,
            scratch: ShapeBuffer::default(),
            attrs_list,
            font_attrs: HashMap::default(),
            shape_line,
            layout_lines: Vec::new(),
            lines_since_trim: 0,
            loaded_fonts: Vec::new(),
            font_ids_by_family_cache: HashMap::default(),
        }))
    }

    /// With the interface's font ([`expect_interface_font`]'s, or else the
    /// system's) found and matched against every other in the weights
    /// nearly every window has: better on the thread loading them than in
    /// the first frame.
    pub fn ready_for_windows(self) -> Self {
        let mut family = SYSTEM_UI_FONT;
        if let Some(&(font, name)) = INTERFACE_FONT.get()
            && self.add_fonts(vec![Cow::Borrowed(font)]).is_ok()
        {
            self.0.write().interface_font = Some(font);
            family = name;
        }
        for weight in [
            FontWeight::NORMAL,
            FontWeight::MEDIUM,
            FontWeight::SEMIBOLD,
            FontWeight::BOLD,
        ] {
            let font = Font {
                weight,
                ..crate::font(family)
            };
            if let Result::Ok(font_id) = self.font_id(&font) {
                let words = "Aa 0";
                let len = words.len();
                self.layout_line(words, crate::px(14.), &[FontRun { len, font_id }]);
            }
        }
        self
    }
}

impl Default for CosmicTextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformTextSystem for CosmicTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.write().add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        let mut result = self
            .0
            .read()
            .font_system
            .db()
            .faces()
            .filter_map(|face| face.families.first().map(|family| family.0.clone()))
            .collect::<Vec<_>>();
        result.sort();
        result.dedup();
        result
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        self.0.write().font_id(font)
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        let state = self.0.read();
        let Some(loaded) = state.loaded_font(font_id).ok() else {
            return NO_FONT_METRICS;
        };
        let metrics = loaded.font.as_swash().metrics(&[]);

        FontMetrics {
            units_per_em: metrics.units_per_em as u32,
            ascent: metrics.ascent,
            descent: -metrics.descent, // todo(linux) confirm this is correct
            line_gap: metrics.leading,
            underline_position: metrics.underline_offset,
            underline_thickness: metrics.stroke_size,
            cap_height: metrics.cap_height,
            x_height: metrics.x_height,
            // todo(linux): Compute this correctly
            bounding_box: Bounds {
                origin: point(0.0, 0.0),
                size: size(metrics.max_width, metrics.ascent + metrics.descent),
            },
        }
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        let lock = self.0.read();
        let glyph_metrics = lock
            .loaded_font(font_id)?
            .font
            .as_swash()
            .glyph_metrics(&[]);
        let glyph_id = glyph_id.0 as u16;
        // todo(linux): Compute this correctly
        // see https://github.com/servo/font-kit/blob/master/src/loaders/freetype.rs#L614-L620
        Ok(Bounds {
            origin: point(0.0, 0.0),
            size: size(
                glyph_metrics.advance_width(glyph_id),
                glyph_metrics.advance_height(glyph_id),
            ),
        })
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        self.0.read().advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.0.read().glyph_for_char(font_id, ch)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.write().raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.write().rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.0.write().layout_line(text, font_size, runs)
    }
}

impl CosmicTextSystemState {
    /// The font `font_id` names. An error for an id the text system never
    /// gave out: `TextSystem::resolve_font`'s when no font at all could be
    /// loaded, which lays out and draws as nothing rather than panicking.
    fn loaded_font(&self, font_id: FontId) -> Result<&LoadedFont> {
        self.loaded_fonts
            .get(font_id.0)
            .with_context(|| format!("no font {font_id:?}"))
    }

    fn font_id(&mut self, font: &Font) -> Result<FontId> {
        let state = self;
        let key = FontKey::new(font.family.clone(), font.features.clone());
        let candidates = if let Some(font_ids) = state.font_ids_by_family_cache.get(&key) {
            font_ids.as_slice()
        } else {
            let font_ids = state.load_family(&font.family, &font.features)?;
            state.font_ids_by_family_cache.insert(key.clone(), font_ids);
            state.font_ids_by_family_cache[&key].as_ref()
        };

        // Matched by the CSS rules in `best_font_match`, without font-kit
        // and the FreeType and fontconfig it brings.
        let candidate_properties = candidates
            .iter()
            .map(|font_id| {
                let database_id = state.loaded_fonts[font_id.0].font.id();
                state
                    .font_system
                    .db()
                    .face(database_id)
                    .map(face_info_into_properties)
                    .unwrap_or(font_into_properties(font))
            })
            .collect::<SmallVec<[_; 4]>>();

        let ix = crate::best_font_match(&candidate_properties, font_into_properties(font))
            .context("requested font family contains no font matching the other parameters")?;
        let chosen = candidates[ix];
        let chosen = state.at_weight(chosen, font.weight.into());
        Ok(state.with_fallbacks(chosen, font))
    }

    /// `font_id` with `font`'s own fallbacks (`Font::fallbacks`): the
    /// faces of those families at its weight and style, which characters
    /// it has no glyph for are shaped in before cosmic-text looks through
    /// the system's fonts. A separate id from the font without them, as
    /// the same face may be asked for with other fallbacks.
    fn with_fallbacks(&mut self, font_id: FontId, font: &Font) -> FontId {
        let Some(fallbacks) = font.fallbacks.as_ref() else {
            return font_id;
        };
        let fallbacks: SmallVec<[FontId; 2]> = fallbacks
            .fallback_list()
            .iter()
            .filter(|family| family.as_str() != font.family.as_ref())
            .filter_map(|family| {
                self.font_id(&Font {
                    family: family.clone().into(),
                    fallbacks: None,
                    ..font.clone()
                })
                .ok()
            })
            .collect();
        if fallbacks.is_empty() {
            return font_id;
        }
        let base = &self.loaded_fonts[font_id.0];
        if let Some(ix) = self.loaded_fonts.iter().position(|other| {
            Arc::ptr_eq(&other.font, &base.font)
                && other.weight == base.weight
                && other.features == base.features
                && other.fallbacks == fallbacks
        }) {
            return FontId(ix);
        }
        let loaded = LoadedFont {
            font: base.font.clone(),
            features: base.features.clone(),
            is_colour: base.is_colour,
            weight: base.weight,
            fallbacks,
        };
        self.loaded_fonts.push(loaded);
        FontId(self.loaded_fonts.len() - 1)
    }

    /// The attributes `font_id` is shaped with, its id as their metadata;
    /// None for an id no font has.
    fn attrs(&self, font_id: FontId) -> Option<Attrs<'_>> {
        let loaded_font = self.loaded_font(font_id).ok()?;
        let face = self.font_system.db().face(loaded_font.font.id())?;
        let (family, _) = face.families.first()?;
        Some(
            Attrs::new()
                .metadata(font_id.0)
                .family(Family::Name(family))
                .stretch(face.stretch)
                .style(face.style)
                .weight(loaded_font.weight)
                .font_features(loaded_font.features.clone()),
        )
    }

    /// The attributes of a line all in `font_id`, taken from those kept (put
    /// them back once the line is shaped). None for a font with fallbacks
    /// of its own, which a line may change to partway.
    fn whole_line_attrs(&mut self, font_id: FontId) -> Option<AttrsList> {
        if let Some(kept) = self.font_attrs.remove(&font_id) {
            return Some(kept);
        }
        if !self.loaded_font(font_id).ok()?.fallbacks.is_empty() {
            return None;
        }
        self.attrs(font_id).map(|attrs| AttrsList::new(&attrs))
    }

    /// Adds `run`'s attributes to `attrs_list` over `range` of `text`: its
    /// font's, and where it has fallbacks of its own, theirs over each
    /// stretch of characters it has no glyph for and one of them has. A
    /// character keeps the font the one before it took while that font
    /// has it, so a cluster (a letter and its marks) stays in one font.
    fn add_run_attrs(
        &self,
        attrs_list: &mut AttrsList,
        text: &str,
        range: std::ops::Range<usize>,
        font_id: FontId,
    ) {
        let Some(attrs) = self.attrs(font_id) else {
            return;
        };
        let fallbacks = &self.loaded_fonts[font_id.0].fallbacks;
        if fallbacks.is_empty() {
            attrs_list.add_span(range, &attrs);
            return;
        }
        let has = |font_id: FontId, c: char| self.glyph_for_char(font_id, c).is_some();
        let mut span_start = range.start;
        let mut span_font = font_id;
        for (ix, c) in text[range.clone()].char_indices() {
            let ix = range.start + ix;
            let chosen = if has(span_font, c) || c.is_whitespace() || c.is_control() {
                span_font
            } else if has(font_id, c) {
                font_id
            } else {
                fallbacks
                    .iter()
                    .copied()
                    .find(|fallback| has(*fallback, c))
                    .unwrap_or(font_id)
            };
            if chosen != span_font {
                if ix > span_start {
                    attrs_list.add_span(
                        span_start..ix,
                        &self.attrs(span_font).unwrap_or(attrs.clone()),
                    );
                }
                span_start = ix;
                span_font = chosen;
            }
        }
        if range.end > span_start {
            attrs_list.add_span(
                span_start..range.end,
                &self.attrs(span_font).unwrap_or(attrs),
            );
        }
    }

    /// The family `.SystemUIFont` stands for: the first installed of
    /// GNOME's interface fonts, the sans-serif fontconfig's configuration
    /// names, and the common sans families; else any family at all.
    ///
    /// GNOME's come first because fontdb's reading of fontconfig takes
    /// the last `sans-serif` alias among every configuration file, not the
    /// one fontconfig would match (on Fedora, FreeSans), so it can't be
    /// trusted ahead of a desktop's own. The desktop's actual choice is
    /// the settings portal's `font-name`, which nothing reads yet.
    fn system_ui_family(&self) -> String {
        let db = self.font_system.db();
        let installed = |family: &str| {
            db.faces()
                .any(|face| face.families.iter().any(|(name, _)| name == family))
        };
        [
            // The widgets' own, once they've added it: iOS has nothing like
            // Adwaita Sans, and doesn't name San Francisco to apps.
            #[cfg(target_os = "ios")]
            "Inter Variable",
            "Adwaita Sans",
            "Cantarell",
            self.system_sans.as_str(),
            "Noto Sans",
            "DejaVu Sans",
            "Liberation Sans",
        ]
        .into_iter()
        .find(|family| installed(family))
        .map(str::to_owned)
        .or_else(|| {
            db.faces()
                .find(|face| !face.post_script_name.contains("Emoji"))
                .and_then(|face| face.families.first())
                .map(|(name, _)| name.clone())
        })
        .unwrap_or_else(|| self.system_sans.clone())
    }

    /// `font_id`'s face at `weight`: itself for a static face (its weight
    /// is its own), or for a variable one the same face with its `wght`
    /// axis at `weight`, loaded once per weight asked for.
    fn at_weight(&mut self, font_id: FontId, weight: cosmic_text::Weight) -> FontId {
        let loaded = &self.loaded_fonts[font_id.0];
        let variable = loaded
            .font
            .as_swash()
            .variations()
            .find_by_tag(u32::from_be_bytes(*b"wght"))
            .is_some();
        if !variable || loaded.weight == weight {
            return font_id;
        }
        let (id, features, emoji) = (loaded.font.id(), loaded.features.clone(), loaded.is_colour);
        if let Some(ix) = self.loaded_fonts.iter().position(|other| {
            other.font.id() == id
                && other.weight == weight
                && other.features == features
                && other.fallbacks.is_empty()
        }) {
            return FontId(ix);
        }
        let Some(font) = self.font_system.get_font(id, weight) else {
            return font_id;
        };
        self.loaded_fonts.push(LoadedFont {
            font,
            features,
            is_colour: emoji,
            weight,
            fallbacks: SmallVec::new(),
        });
        FontId(self.loaded_fonts.len() - 1)
    }

    fn add_fonts(&mut self, mut fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        let there = self.interface_font;
        fonts.retain(|font| !there.is_some_and(|there| std::ptr::eq(there, &**font)));
        if fonts.is_empty() {
            // Changing the database would forget what's been matched.
            return Ok(());
        }
        let db = self.font_system.db_mut();
        for bytes in fonts {
            match bytes {
                Cow::Borrowed(embedded_font) => {
                    db.load_font_data(embedded_font.to_vec());
                }
                Cow::Owned(bytes) => {
                    db.load_font_data(bytes);
                }
            }
        }
        // One of them may be the system's interface font from now on
        // (`system_ui_family`).
        #[cfg(target_os = "ios")]
        self.font_ids_by_family_cache.retain(|key, _| key.family != SYSTEM_UI_FONT);
        Ok(())
    }

    fn load_family(
        &mut self,
        name: &str,
        features: &FontFeatures,
    ) -> Result<SmallVec<[FontId; 4]>> {
        let system_ui;
        let name = if name == SYSTEM_UI_FONT {
            system_ui = self.system_ui_family();
            system_ui.as_str()
        } else {
            name
        };

        let families = self
            .font_system
            .db()
            .faces()
            .filter(|face| face.families.iter().any(|family| *name == family.0))
            .map(|face| (face.id, face.weight))
            .collect::<SmallVec<[_; 4]>>();

        let mut loaded_font_ids = SmallVec::new();
        for (font_id, weight) in families {
            let font = self
                .font_system
                .get_font(font_id, weight)
                .context("Could not load font")?;

            // A face with no glyph for 'm' (a symbol or icon font) is no
            // use for text, so it's not one of the family's.
            // It stays in the database: taken out, a colour emoji font asked
            // for by name once drew no emoji again until the app restarted.
            if font.as_swash().charmap().map('m') == 0 {
                continue;
            };

            let is_colour = has_colour_glyphs(&font);
            let font_id = FontId(self.loaded_fonts.len());
            loaded_font_ids.push(font_id);
            self.loaded_fonts.push(LoadedFont {
                font,
                features: features.try_into()?,
                is_colour,
                weight,
                fallbacks: SmallVec::new(),
            });
        }

        Ok(loaded_font_ids)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        let glyph_metrics = self
            .loaded_font(font_id)?
            .font
            .as_swash()
            .glyph_metrics(&[]);
        Ok(Size {
            width: glyph_metrics.advance_width(glyph_id.0 as u16),
            height: glyph_metrics.advance_height(glyph_id.0 as u16),
        })
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        let glyph_id = self
            .loaded_font(font_id)
            .ok()?
            .font
            .as_swash()
            .charmap()
            .map(ch);
        if glyph_id == 0 {
            None
        } else {
            Some(GlyphId(glyph_id.into()))
        }
    }

    /// The glyph `params` asks for, rendered: the one `raster_bounds` just
    /// rendered for its placement if it's that glyph, else rendered now.
    /// Nothing is kept past that: the atlas keeps what's drawn, and
    /// cosmic-text's own image cache would keep every glyph ever rendered.
    fn glyph_image(&mut self, params: &RenderGlyphParams) -> Result<SwashImage> {
        if let Some((last, image)) = self.last_image.take()
            && last == *params
        {
            return Ok(image);
        }
        let loaded = self.loaded_font(params.font_id)?;
        let (id, weight) = (loaded.font.id(), loaded.weight);
        #[cfg(target_os = "ios")]
        if loaded.is_colour
            && let Some(face) = self.font_system.db().face(id)
            && super::apple_emoji::draws(&face.post_script_name)
            && let cosmic_text::fontdb::Source::File(file)
                | cosmic_text::fontdb::Source::SharedFile(file, _) = &face.source
        {
            let size = f32::from(params.font_size) * params.scale_factor;
            let size = size * super::apple_emoji::larger(size);
            return super::apple_emoji::image(file, face.index, params.glyph_id.0 as u16, size)
                .with_context(|| format!("no image for {params:?}"));
        }
        // Every glyph is drawn on a whole device pixel (its advances are
        // whole device pixels, `layout_line_scaled`), so none is rendered
        // shifted within one.
        let key = CacheKey::new(
            id,
            params.glyph_id.0 as u16,
            (params.font_size * params.scale_factor).into(),
            (0., 0.),
            weight,
            cosmic_text::CacheKeyFlags::empty(),
        )
        .0;
        self.swash_cache
            .get_image_uncached(&mut self.font_system, key)
            .with_context(|| format!("no image for {params:?}"))
    }

    fn raster_bounds(&mut self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        let image = self.glyph_image(params)?;
        let bounds = Bounds {
            origin: point(image.placement.left.into(), (-image.placement.top).into()),
            size: size(image.placement.width.into(), image.placement.height.into()),
        };
        // Kept for the `rasterize_glyph` that follows when the glyph
        // isn't in the atlas yet.
        self.last_image = Some((params.clone(), image));
        Ok(bounds)
    }

    fn rasterize_glyph(
        &mut self,
        params: &RenderGlyphParams,
        glyph_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        if glyph_bounds.size.width.0 == 0 || glyph_bounds.size.height.0 == 0 {
            anyhow::bail!("glyph bounds are empty");
        }
        let image = self.glyph_image(params)?;
        Ok((glyph_bounds.size, atlas_pixels(image, params.is_emoji)))
    }

    /// This is used when cosmic_text has chosen a fallback font instead of using the requested
    /// font, typically to handle some unicode characters. When this happens, `loaded_fonts` may not
    /// yet have an entry for this fallback font, and so one is added.
    ///
    /// Note that callers shouldn't use this `FontId` somewhere that will retrieve the corresponding
    /// `LoadedFont.features`, as it will have an arbitrarily chosen or empty value. The only
    /// current use of this field is for the *input* of `layout_line`, and so it's fine to use
    /// `font_id_for_cosmic_id` when computing the *output* of `layout_line`.
    fn font_id_for_cosmic_id(
        &mut self,
        id: cosmic_text::fontdb::ID,
        weight: cosmic_text::Weight,
    ) -> Option<FontId> {
        if let Some(ix) = self
            .loaded_fonts
            .iter()
            .position(|loaded_font| loaded_font.font.id() == id && loaded_font.weight == weight)
        {
            Some(FontId(ix))
        } else {
            // A face that can't be loaded (its file gone since the
            // database was read) has its glyphs left out.
            let font = self.font_system.get_font(id, weight)?;
            let is_colour = has_colour_glyphs(&font);

            let font_id = FontId(self.loaded_fonts.len());
            self.loaded_fonts.push(LoadedFont {
                font,
                features: CosmicFontFeatures::new(),
                is_colour,
                weight,
                fallbacks: SmallVec::new(),
            });

            Some(font_id)
        }
    }

    fn layout_line(&mut self, text: &str, font_size: Pixels, font_runs: &[FontRun]) -> LineLayout {
        // The shaped words cosmic-text keeps (`shape-run-cache`) are trimmed
        // every so many lines to those shaped or reused since the last trim
        // or the one before: a platform text system has no frames to trim on.
        self.lines_since_trim += 1;
        if self.lines_since_trim >= LINES_PER_SHAPE_TRIM {
            self.lines_since_trim = 0;
            self.font_system.shape_run_cache.trim(1);
        }

        // With no font at all (a sandbox with no font folder to read),
        // cosmic-text panics for want of one to fall back to: the line is
        // nothing instead.
        if self.font_system.db().is_empty() {
            return LineLayout {
                font_size,
                len: text.len(),
                ..LineLayout::default()
            };
        }
        // cosmic-text asserts that a line is one paragraph, and panics when
        // a second one runs the other way ("abc\rשלום").
        let one_paragraph = one_paragraph(text);
        let text = &*one_paragraph;

        // The attributes list, shaped line and laid-out lines are kept
        // between lines, so laying one out reuses their allocations.
        let in_one_font = match font_runs {
            [run] if run.len == text.len() => self.whole_line_attrs(run.font_id),
            _ => None,
        };
        let whole = in_one_font.is_some();
        let attrs_list = in_one_font.unwrap_or_else(|| {
            let mut attrs_list =
                std::mem::replace(&mut self.attrs_list, AttrsList::new(&Attrs::new()));
            attrs_list.clear_spans();
            let mut offs = 0;
            for run in font_runs {
                let range = offs..(offs + run.len);
                offs += run.len;
                // A run in no font (see `loaded_font`) shapes in the default
                // attributes.
                self.add_run_attrs(&mut attrs_list, text, range, run.font_id);
            }
            attrs_list
        });

        self.shape_line.build(
            &mut self.font_system,
            text,
            &attrs_list,
            cosmic_text::Shaping::Advanced,
            4,
        );
        if whole {
            self.font_attrs.insert(font_runs[0].font_id, attrs_list);
        } else {
            self.attrs_list = attrs_list;
        }
        let mut layout_lines = std::mem::take(&mut self.layout_lines);
        self.shape_line.layout_to_buffer(
            &mut self.scratch,
            font_size.0,
            None, // We do our own wrapping
            cosmic_text::Wrap::None,
            cosmic_text::Ellipsize::None,
            None,
            &mut layout_lines,
            None,
            // Whole-pixel advances are Skaera's own (below), the same for
            // every glyph, so cosmic-text's metrics hinting stays off.
            cosmic_text::Hinting::Disabled,
        );
        let layout = self.glyphs_of(&layout_lines, font_size, text.len());
        self.layout_lines = layout_lines;
        layout
    }

    /// The `LineLayout` of the line cosmic-text laid out (the first of
    /// `layout_lines`), its advances rounded to whole pixels.
    fn glyphs_of(
        &mut self,
        layout_lines: &[cosmic_text::LayoutLine],
        font_size: Pixels,
        len: usize,
    ) -> LineLayout {
        let Some(layout) = layout_lines.first() else {
            return LineLayout {
                font_size,
                len,
                ..LineLayout::default()
            };
        };
        // Each glyph's advance is rounded to a whole pixel, so every
        // glyph lands on the pixel grid and draws equally crisp, and a pair
        // of letters is always the same distance apart: each moves by the
        // difference between the sums of the rounded and the exact advances
        // before it.
        let (mut exact, mut rounded) = (0f32, 0f32);
        let mut runs: Vec<ShapedRun> = Vec::new();
        for glyph in &layout.glyphs {
            let shift = rounded - exact;
            exact += glyph.w;
            let mut font_id = FontId(glyph.metadata);
            let shaped_in_it = self.loaded_font(font_id).is_ok_and(|loaded| {
                loaded.font.id() == glyph.font_id && loaded.weight == glyph.font_weight
            });
            if !shaped_in_it {
                let Some(id) = self.font_id_for_cosmic_id(glyph.font_id, glyph.font_weight) else {
                    rounded += glyph.w.round();
                    continue;
                };
                font_id = id;
            }
            let is_emoji = self.loaded_fonts[font_id.0].is_colour;
            #[cfg(target_os = "ios")]
            let larger = if is_emoji { super::apple_emoji::larger(font_size.0) } else { 1. };
            #[cfg(not(target_os = "ios"))]
            let larger = 1.;
            rounded += (glyph.w * larger).round();

            // Workaround, from gpui: a variation selector after an emoji
            // shapes to glyph 3 of the emoji font, which crashed when
            // rasterized, so it's left out (it draws nothing). It can go
            // once a variation selector shapes to no glyph in cosmic-text.
            if glyph.glyph_id == 3 && is_emoji {
                continue;
            }

            let shaped_glyph = ShapedGlyph {
                id: GlyphId(glyph.glyph_id as u32),
                position: point((glyph.x + shift).into(), glyph.y.into()),
                index: glyph.start,
                is_emoji,
            };

            if let Some(last_run) = runs
                .last_mut()
                .filter(|last_run| last_run.font_id == font_id)
            {
                last_run.glyphs.push(shaped_glyph);
            } else {
                let mut glyphs = Vec::with_capacity(if runs.is_empty() {
                    layout.glyphs.len()
                } else {
                    1
                });
                glyphs.push(shaped_glyph);
                runs.push(ShapedRun { font_id, glyphs });
            }
        }
        let width = crate::laid_out_width(exact, rounded - exact);

        LineLayout {
            font_size,
            width: width.into(),
            ascent: layout.max_ascent.into(),
            descent: layout.max_descent.into(),
            runs,
            len,
        }
    }
}

/// `text` with each character that starts a new paragraph for the bidi
/// algorithm (a line or paragraph separator; class B) replaced by a space
/// of the same length in bytes, so every index into the text still holds.
fn one_paragraph(text: &str) -> Cow<'_, str> {
    let ends_paragraph =
        |c: char| matches!(c, '\n' | '\r' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2029}');
    if !text.contains(ends_paragraph) {
        return Cow::Borrowed(text);
    }
    text.chars()
        .map(|c| match c {
            '\u{85}' => '\u{a0}',
            '\u{2029}' => '\u{2002}',
            c if ends_paragraph(c) => ' ',
            c => c,
        })
        .collect::<String>()
        .into()
}

impl TryFrom<&FontFeatures> for CosmicFontFeatures {
    type Error = anyhow::Error;

    fn try_from(features: &FontFeatures) -> Result<Self> {
        let mut result = CosmicFontFeatures::new();
        for feature in features.0.iter() {
            let name_bytes: [u8; 4] = feature
                .0
                .as_bytes()
                .try_into()
                .context("Incorrect feature flag format")?;

            let tag = cosmic_text::FeatureTag::new(&name_bytes);

            result.set(tag, feature.1);
        }
        Ok(result)
    }
}

impl From<FontWeight> for cosmic_text::Weight {
    fn from(value: FontWeight) -> Self {
        cosmic_text::Weight(value.0 as u16)
    }
}

impl From<FontStyle> for cosmic_text::Style {
    fn from(style: FontStyle) -> Self {
        match style {
            FontStyle::Normal => cosmic_text::Style::Normal,
            FontStyle::Italic => cosmic_text::Style::Italic,
            FontStyle::Oblique => cosmic_text::Style::Oblique,
        }
    }
}

fn font_into_properties(font: &crate::Font) -> crate::FaceTraits {
    crate::FaceTraits {
        style: font.style,
        weight: font.weight.0,
        stretch: 1.0,
    }
}

fn face_info_into_properties(face_info: &cosmic_text::fontdb::FaceInfo) -> crate::FaceTraits {
    crate::FaceTraits {
        style: match face_info.style {
            cosmic_text::Style::Normal => crate::FontStyle::Normal,
            cosmic_text::Style::Italic => crate::FontStyle::Italic,
            cosmic_text::Style::Oblique => crate::FontStyle::Oblique,
        },
        weight: face_info.weight.0.into(),
        // CSS's widths for the nine OpenType width classes.
        stretch: [0.5, 0.625, 0.75, 0.875, 1.0, 1.125, 1.25, 1.5, 2.0]
            [usize::from(face_info.stretch.to_number()).clamp(1, 9) - 1],
    }
}

/// The metrics of no font, for an id no font was loaded for (see
/// `CosmicTextSystemState::loaded_font`): nothing above or below the line.
const NO_FONT_METRICS: FontMetrics = FontMetrics {
    units_per_em: 1000,
    ascent: 0.,
    descent: 0.,
    line_gap: 0.,
    underline_position: 0.,
    underline_thickness: 0.,
    cap_height: 0.,
    x_height: 0.,
    bounding_box: Bounds {
        origin: Point { x: 0., y: 0. },
        size: Size {
            width: 0.,
            height: 0.,
        },
    },
};

/// How many lines are laid out between trims of cosmic-text's shaped
/// words: those not reused in the last two stretches of this many go.
const LINES_PER_SHAPE_TRIM: u32 = 2048;

/// The family name that stands for the desktop's interface font.
const SYSTEM_UI_FONT: &str = ".SystemUIFont";

/// Whether `font` draws in colour: it has one of OpenType's colour
/// glyph tables (COLR layers, CBDT or sbix bitmaps, or SVG), read from
/// its table directory.
fn has_colour_glyphs(font: &CosmicTextFont) -> bool {
    let swash = font.as_swash();
    let (data, start) = (swash.data, swash.offset as usize);
    let read_u16 = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let Some(tables) = read_u16(start + 4) else {
        return false;
    };
    (0..tables as usize).any(|ix| {
        let at = start + 12 + ix * 16;
        matches!(
            data.get(at..at + 4),
            Some(b"COLR" | b"CBDT" | b"sbix" | b"SVG ")
        )
    })
}

/// A glyph's pixels as the atlas takes them: BGRA for a colour glyph
/// (`is_colour`), one byte of coverage for any other. A glyph rendered
/// otherwise (a colour font's glyph with no colour, or a colour bitmap
/// asked for as a mask) is converted, as the atlas would read RGBA as four
/// times as many single-channel pixels, or one channel as a quarter of the
/// pixels it should be.
fn atlas_pixels(image: SwashImage, is_colour: bool) -> Vec<u8> {
    let four_channel = matches!(
        image.content,
        cosmic_text::SwashContent::Color | cosmic_text::SwashContent::SubpixelMask
    );
    match (four_channel, is_colour) {
        (true, true) => {
            let mut data = image.data;
            for pixel in data.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            data
        }
        (true, false) => image.data.chunks_exact(4).map(|pixel| pixel[3]).collect(),
        // Black, at the mask's coverage (the same premultiplied or not).
        (false, true) => image
            .data
            .iter()
            .flat_map(|&alpha| [0, 0, 0, alpha])
            .collect(),
        (false, false) => image.data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontRun, font, px};

    /// An app's font asked for before it starts is there with the system's,
    /// and adding it after neither loads it twice nor forgets the matching.
    #[test]
    fn an_expected_font_is_loaded_once() {
        static INTER: &[u8] = include_bytes!("../../../skaera-widgets/assets/fonts/InterVariable.ttf");
        expect_interface_font(INTER, "Inter Variable");
        let text_system = CosmicTextSystem::new().ready_for_windows();
        let faces = |system: &CosmicTextSystem| system.0.read().font_system.db().len();
        let there = faces(&text_system);
        text_system.add_fonts(vec![Cow::Borrowed(INTER)]).unwrap();
        assert_eq!(faces(&text_system), there);
        // Another font still is added, and so is this one elsewhere.
        text_system.add_fonts(vec![Cow::Owned(INTER.to_vec())]).unwrap();
        assert_eq!(faces(&text_system), there + 1);
        let other = CosmicTextSystem::new();
        let before = faces(&other);
        other.add_fonts(vec![Cow::Borrowed(INTER)]).unwrap();
        assert_eq!(faces(&other), before + 1);
    }

    /// One variable file draws each weight at that weight: a bolder word
    /// is wider, as its own glyphs are, and isn't the regular one
    /// thickened (which keeps its width).
    #[test]
    fn a_variable_font_draws_each_weight_at_its_own() {
        let text_system = CosmicTextSystem::new();
        text_system
            .add_fonts(vec![Cow::Borrowed(include_bytes!(
                "../../../skaera-widgets/assets/fonts/InterVariable.ttf"
            ))])
            .unwrap();
        let width = |weight: FontWeight| {
            let font = Font {
                weight,
                ..font("Inter Variable")
            };
            let id = text_system.font_id(&font).unwrap();
            let line = text_system.layout_line(
                "Weights",
                px(20.),
                &[FontRun {
                    len: "Weights".len(),
                    font_id: id,
                }],
            );
            (id, f32::from(line.width))
        };
        let (regular, regular_width) = width(FontWeight::NORMAL);
        let (bold, bold_width) = width(FontWeight::BOLD);
        assert_ne!(regular, bold, "each weight its own font");
        assert!(
            bold_width > regular_width + 2.,
            "bold {bold_width} regular {regular_width}"
        );
        // Asked again, the same weight is the same font.
        assert_eq!(width(FontWeight::BOLD).0, bold);
    }

    /// `.SystemUIFont` is an installed family wherever any is installed,
    /// never a name from another platform.
    #[test]
    fn the_system_ui_font_is_installed() {
        let text_system = CosmicTextSystem::new();
        if text_system.0.read().font_system.db().is_empty() {
            return;
        }
        let family = text_system.0.read().system_ui_family();
        assert!(text_system.all_font_names().contains(&family), "{family}");
        assert!(text_system.font_id(&font(SYSTEM_UI_FONT)).is_ok());
    }

    /// An id no font has (`TextSystem::resolve_font`'s when there are
    /// no fonts) lays out as nothing and has no glyphs, without panicking.
    #[test]
    fn an_unknown_font_lays_out_as_nothing() {
        let text_system = CosmicTextSystem::new();
        let none = FontId(usize::MAX);
        let line = text_system.layout_line(
            "abc",
            px(12.),
            &[FontRun {
                len: 3,
                font_id: none,
            }],
        );
        assert!(line.runs.iter().all(|run| run.font_id != none));
        assert_eq!(text_system.glyph_for_char(none, 'a'), None);
        assert!(text_system.advance(none, GlyphId(1)).is_err());
        assert_eq!(text_system.font_metrics(none).ascent, 0.);
    }

    /// A font's own fallbacks draw the characters it has none for, ahead
    /// of whatever cosmic-text would find among the system's fonts.
    #[test]
    fn a_fonts_fallbacks_draw_what_it_lacks() {
        let text_system = CosmicTextSystem::new();
        text_system
            .add_fonts(vec![Cow::Borrowed(include_bytes!(
                "../../../skaera-widgets/assets/fonts/InterVariable.ttf"
            ))])
            .unwrap();
        let inter = text_system.font_id(&font("Inter Variable")).unwrap();
        assert_eq!(text_system.glyph_for_char(inter, '中'), None);
        // The last family (by name) with the character, least likely to be
        // the one cosmic-text falls back to on its own; none installed, no
        // test.
        let Some(family) = text_system
            .all_font_names()
            .into_iter()
            .rev()
            .find(|family| {
                text_system
                    .font_id(&font(family.clone()))
                    .is_ok_and(|id| text_system.glyph_for_char(id, '中').is_some())
            })
        else {
            return;
        };
        let with_fallbacks = Font {
            fallbacks: Some(crate::FontFallbacks::from_fonts(vec![family.clone()])),
            ..font("Inter Variable")
        };
        let id = text_system.font_id(&with_fallbacks).unwrap();
        assert_ne!(id, inter, "its own id, with its fallbacks");
        let fallback = text_system.font_id(&font(family.clone())).unwrap();
        let line = text_system.layout_line(
            "a中",
            px(16.),
            &[FontRun {
                len: "a中".len(),
                font_id: id,
            }],
        );
        let font_of = |index: usize| {
            line.runs
                .iter()
                .find(|run| run.glyphs.iter().any(|glyph| glyph.index == index))
                .map(|run| run.font_id)
        };
        assert_eq!(font_of(0), Some(id));
        let drawn_in = font_of(1).unwrap();
        let loaded = |id: FontId| text_system.0.read().loaded_fonts[id.0].font.id();
        assert_eq!(loaded(drawn_in), loaded(fallback), "{family}");
    }

    /// A separator between a left-to-right and a right-to-left stretch
    /// lays out as a space, each character where it was in the text,
    /// rather than panicking in the shaper.
    #[test]
    fn paragraph_separators_lay_out_as_spaces() {
        assert!(matches!(one_paragraph("plain text"), Cow::Borrowed(_)));
        let text = "a\nb\rc\u{1c}d\u{1d}e\u{1e}f\u{85}g\u{2029}h";
        let spaced = one_paragraph(text);
        assert_eq!(spaced, "a b c d e f\u{a0}g\u{2002}h");
        assert_eq!(spaced.len(), text.len());

        let (text_system, font_id) = inter();
        for separator in ['\n', '\r', '\u{1c}', '\u{85}', '\u{2029}'] {
            for text in [format!("abc{separator}שלום"), format!("שלום{separator}abc")] {
                let len = text.len();
                let line = text_system.layout_line(&text, px(16.), &[FontRun { len, font_id }]);
                assert_eq!(line.len, len);
            }
        }
    }

    /// With no font in the database, text lays out as nothing rather than
    /// panicking for want of a fallback.
    #[test]
    fn text_with_no_font_at_all_lays_out_as_nothing() {
        let text_system = CosmicTextSystem::new();
        {
            let mut state = text_system.0.write();
            let db = state.font_system.db_mut();
            let faces = db.faces().map(|face| face.id).collect::<Vec<_>>();
            for face in faces {
                db.remove_face(face);
            }
        }
        let line = text_system.layout_line(
            "abc",
            px(12.),
            &[FontRun {
                len: 3,
                font_id: FontId(0),
            }],
        );
        assert_eq!((line.len, line.runs.len()), (3, 0));
    }

    /// A family with no letters (an emoji or icon font) asked for by name
    /// isn't a text font, and stays in the database for fallback to find.
    #[test]
    fn a_family_without_letters_stays_in_the_database() {
        let text_system = CosmicTextSystem::new();
        let faces = || text_system.0.read().font_system.db().len();
        let before = faces();
        let names = text_system.all_font_names();
        for family in names.into_iter().filter(|family| family.contains("Emoji")) {
            let _ = text_system.font_id(&font(family));
        }
        assert_eq!(faces(), before);
    }

    fn inter() -> (CosmicTextSystem, FontId) {
        let text_system = CosmicTextSystem::new();
        text_system
            .add_fonts(vec![Cow::Borrowed(include_bytes!(
                "../../../skaera-widgets/assets/fonts/InterVariable.ttf"
            ))])
            .unwrap();
        let id = text_system.font_id(&font("Inter Variable")).unwrap();
        (text_system, id)
    }

    /// A glyph measured for its bounds is drawn from the same rendering
    /// rather than rendered twice, and none is kept once drawn.
    #[test]
    fn a_glyph_is_rendered_once_for_its_bounds_and_pixels() {
        let (text_system, id) = inter();
        let params = RenderGlyphParams {
            font_id: id,
            glyph_id: text_system.glyph_for_char(id, 'g').unwrap(),
            font_size: px(16.),
            scale_factor: 1.5,
            is_emoji: false,
        };
        let bounds = text_system.glyph_raster_bounds(&params).unwrap();
        assert!(text_system.0.read().last_image.is_some());
        let (size, pixels) = text_system.rasterize_glyph(&params, bounds).unwrap();
        assert!(text_system.0.read().last_image.is_none());
        assert_eq!(size, bounds.size);
        assert_eq!(pixels.len(), (size.width.0 * size.height.0) as usize);
        // Asked again without its bounds first, it's rendered afresh.
        let (_, again) = text_system.rasterize_glyph(&params, bounds).unwrap();
        assert_eq!(again, pixels);
    }

    /// Colour fonts are found by their colour tables, whatever their
    /// name, and a glyph reaches the atlas in the channels it expects.
    #[test]
    fn colour_glyphs_are_found_by_their_tables() {
        let (text_system, inter) = inter();
        let mut state = text_system.0.write();
        assert!(!state.loaded_fonts[inter.0].is_colour);
        let emoji: Vec<_> = state
            .font_system
            .db()
            .faces()
            .filter(|face| face.post_script_name == "NotoColorEmoji")
            .map(|face| (face.id, face.weight))
            .collect();
        for (id, weight) in emoji {
            let font = state.font_system.get_font(id, weight);
            assert!(font.is_some_and(|font| has_colour_glyphs(&font)));
        }
        drop(state);

        let image = |content, data: Vec<u8>| {
            let mut image = SwashImage::new();
            image.content = content;
            image.data = data;
            image
        };
        let rgba = || image(cosmic_text::SwashContent::Color, vec![1, 2, 3, 4]);
        let mask = || image(cosmic_text::SwashContent::Mask, vec![9]);
        assert_eq!(atlas_pixels(rgba(), true), [3, 2, 1, 4]);
        assert_eq!(atlas_pixels(rgba(), false), [4]);
        assert_eq!(atlas_pixels(mask(), true), [0, 0, 0, 9]);
        assert_eq!(atlas_pixels(mask(), false), [9]);
    }

    /// At a fractional scale, a letter repeated is the same whole number
    /// of device pixels from the one before every time, so each draws on
    /// the pixel grid and evenly spaced, not 11, 10, 11, 10 apart.
    #[test]
    fn advances_are_whole_device_pixels_at_any_scale() {
        let (text_system, id) = inter();
        for scale in [1., 1.25, 1.5, 2.] {
            let text = "iiiiiiii";
            let line = crate::layout_line_scaled(
                &text_system,
                text,
                px(13.),
                &[FontRun {
                    len: text.len(),
                    font_id: id,
                }],
                scale,
            );
            let xs: Vec<f32> = line.runs[0]
                .glyphs
                .iter()
                .map(|glyph| f32::from(glyph.position.x) * scale)
                .collect();
            let steps: Vec<f32> = xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
            for step in &steps {
                assert!((step - step.round()).abs() < 1e-3, "{scale}: {steps:?}");
                assert!((step - steps[0]).abs() < 1e-3, "{scale}: {steps:?}");
            }
            let width = f32::from(line.width) * scale;
            assert!((width - width.round()).abs() < 1e-3, "{scale}: {width}");
            assert_eq!(line.font_size, px(13.));
        }
    }

    /// A word's min-content width is its letters' advances, as laid out,
    /// not each letter's laid-out width (which has room for drawing on the
    /// pixel grid added past it) summed: no wider than the word laid out.
    #[test]
    fn min_content_width_sums_advances() {
        let (text_system, id) = inter();
        let text_system: Arc<dyn PlatformTextSystem> = Arc::new(text_system);
        for scale in [1., 1.5] {
            let mut wrapper = crate::LineWrapper::new(id, px(16.), scale, text_system.clone());
            let word = "wrapper";
            let laid_out = crate::layout_line_scaled(
                text_system.as_ref(),
                word,
                px(16.),
                &[FontRun {
                    len: word.len(),
                    font_id: id,
                }],
                scale,
            );
            let min = wrapper.min_content_width(word);
            assert!(
                min <= laid_out.width,
                "{scale}: {min:?} {:?}",
                laid_out.width
            );
            assert!(min >= laid_out.width - px(1.), "{scale}: {min:?}");
        }
    }

    /// A line all in one font is shaped with that font's kept attributes, and
    /// comes out as one shaped with a span for each run does.
    #[test]
    fn a_line_in_one_font_lays_out_as_one_of_runs() {
        let (text_system, id) = inter();
        let text = "AV office, 12 kB";
        let run = |len| FontRun { len, font_id: id };
        let lay_out = |runs: &[FontRun]| {
            let line = text_system.layout_line(text, px(14.), runs);
            let glyphs: Vec<(FontId, GlyphId, f32, usize)> = line
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(|glyph| (run.font_id, glyph)))
                .map(|(font, glyph)| (font, glyph.id, glyph.position.x.into(), glyph.index))
                .collect();
            (glyphs, line.width, line.ascent, line.descent)
        };
        let whole = lay_out(&[run(text.len())]);
        assert_eq!(whole.0.len(), text.len());
        // An empty run beside it has the line take the other way.
        assert_eq!(lay_out(&[run(text.len()), run(0)]), whole);
        assert_eq!(lay_out(&[run(text.len())]), whole);
    }

    /// Lines laid out one after another, reusing the shaper's buffers and
    /// its shaped words, come out as each did laid out first; across a
    /// trim of the shaped words too.
    #[test]
    fn reused_buffers_lay_out_each_line_afresh() {
        let (text_system, id) = inter();
        let lay_out = |text: &str| {
            let line = text_system.layout_line(
                text,
                px(14.),
                &[FontRun {
                    len: text.len(),
                    font_id: id,
                }],
            );
            let glyphs: Vec<(u32, f32, usize)> = line
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| (glyph.id.0, f32::from(glyph.position.x), glyph.index))
                .collect();
            (glyphs, line.width, line.len)
        };
        let long = lay_out("A longer line of several words");
        let short = lay_out("Hi");
        assert_eq!(short.0.len(), 2);
        for _ in 0..LINES_PER_SHAPE_TRIM + 1 {
            lay_out("words");
        }
        assert_eq!(lay_out("A longer line of several words"), long);
        assert_eq!(lay_out("Hi"), short);
    }
}
