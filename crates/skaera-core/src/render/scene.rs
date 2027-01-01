use serde::{Deserialize, Serialize};

use crate::{
    AtlasTextureId, AtlasTile, Background, Bounds, BoundsTree, ContentMask, Corners, Edges, Hsla,
    Pixels, Point, Radians, ScaledPixels, Size, point, radians,
};
use std::{
    fmt::Debug,
    iter::Peekable,
    ops::{Add, Range, Sub},
    slice,
};

/// A primitive's place in the order a frame is drawn: later is on top.
pub type DrawOrder = u32;

/// What a window paints in a frame, for the renderer to draw: its
/// primitives, which [`Scene::batches`] gives in drawing order.
#[derive(Default)]
pub struct Scene {
    pub(crate) paint_operations: Vec<PaintOperation>,
    /// How many things weren't painted, as they can't be seen.
    pub(crate) unseen: usize,
    primitive_bounds: BoundsTree<ScaledPixels>,
    layer_stack: Vec<DrawOrder>,
    pub(crate) shadows: Vec<Shadow>,
    pub(crate) quads: Vec<Quad>,
    pub(crate) paths: Vec<Path<ScaledPixels>>,
    pub(crate) underlines: Vec<Underline>,
    pub(crate) monochrome_sprites: Vec<MonochromeSprite>,
    pub(crate) polychrome_sprites: Vec<PolychromeSprite>,
    pub(crate) surfaces: Vec<PaintSurface>,
    pub(crate) backdrops: Vec<Backdrop>,
}

impl Scene {
    /// Whether anything in it shows what's behind it, blurred.
    pub fn has_backdrops(&self) -> bool {
        !self.backdrops.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.paint_operations.clear();
        self.unseen = 0;
        self.primitive_bounds.clear();
        self.layer_stack.clear();
        self.paths.clear();
        self.shadows.clear();
        self.quads.clear();
        self.underlines.clear();
        self.monochrome_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.backdrops.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.paint_operations.len()
    }

    pub(crate) fn push_layer(&mut self, bounds: Bounds<ScaledPixels>) {
        let order = self.primitive_bounds.insert(bounds);
        self.layer_stack.push(order);
        self.paint_operations
            .push(PaintOperation::StartLayer(bounds));
    }

    pub(crate) fn pop_layer(&mut self) {
        self.layer_stack.pop();
        self.paint_operations.push(PaintOperation::EndLayer);
    }

    /// A scene of `surfaces` alone, each over the one before: for a
    /// renderer's own tests.
    pub fn of_surfaces(surfaces: impl IntoIterator<Item = PaintSurface>) -> Self {
        let mut scene = Self::default();
        for surface in surfaces {
            scene.insert_primitive(surface);
        }
        scene.finish();
        scene
    }

    /// A scene of `picture` with quads under it and over it, as
    /// [`Scene::of_surfaces`] is of surfaces.
    pub fn of_picture_between(
        under: impl IntoIterator<Item = Quad>,
        picture: PaintSurface,
        over: impl IntoIterator<Item = Quad>,
    ) -> Self {
        let mut scene = Self::default();
        for quad in under {
            scene.insert_primitive(quad);
        }
        scene.insert_primitive(picture);
        for quad in over {
            scene.insert_primitive(quad);
        }
        scene.finish();
        scene
    }

    /// A scene of `quads` alone, as [`Scene::of_surfaces`] is of surfaces.
    pub fn of_quads(quads: impl IntoIterator<Item = Quad>) -> Self {
        let mut scene = Self::default();
        for quad in quads {
            scene.insert_primitive(quad);
        }
        scene.finish();
        scene
    }

    pub(crate) fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        let primitive = primitive.into();
        let clipped_bounds = primitive
            .bounds()
            .intersect(&primitive.content_mask().bounds);

        if clipped_bounds.is_empty() {
            self.unseen += 1;
            return;
        }

        let order = self
            .layer_stack
            .last()
            .copied()
            .unwrap_or_else(|| self.primitive_bounds.insert(clipped_bounds));
        // Kept once, in its kind's list; the paint operation says where,
        // for `replay` to take it from there next frame.
        let (kind, index) = match primitive {
            Primitive::Shadow(mut shadow) => {
                shadow.order = order;
                self.shadows.push(shadow);
                (PrimitiveKind::Shadow, self.shadows.len())
            }
            Primitive::Quad(mut quad) => {
                quad.order = order;
                self.quads.push(quad);
                (PrimitiveKind::Quad, self.quads.len())
            }
            Primitive::Path(mut path) => {
                path.order = order;
                path.id = PathId(self.paths.len());
                self.paths.push(path);
                (PrimitiveKind::Path, self.paths.len())
            }
            Primitive::Underline(mut underline) => {
                underline.order = order;
                self.underlines.push(underline);
                (PrimitiveKind::Underline, self.underlines.len())
            }
            Primitive::MonochromeSprite(mut sprite) => {
                sprite.order = order;
                self.monochrome_sprites.push(sprite);
                (
                    PrimitiveKind::MonochromeSprite,
                    self.monochrome_sprites.len(),
                )
            }
            Primitive::PolychromeSprite(mut sprite) => {
                sprite.order = order;
                self.polychrome_sprites.push(sprite);
                (
                    PrimitiveKind::PolychromeSprite,
                    self.polychrome_sprites.len(),
                )
            }
            Primitive::Surface(mut surface) => {
                surface.order = order;
                self.surfaces.push(surface);
                (PrimitiveKind::Surface, self.surfaces.len())
            }
            Primitive::Backdrop(mut backdrop) => {
                backdrop.order = order;
                self.backdrops.push(backdrop);
                (PrimitiveKind::Backdrop, self.backdrops.len())
            }
        };
        self.paint_operations
            .push(PaintOperation::Primitive(kind, (index - 1) as u32));
    }

    /// The primitive a paint operation names: `index` in `kind`'s list.
    pub(crate) fn primitive(&self, kind: PrimitiveKind, index: u32) -> Primitive {
        let index = index as usize;
        match kind {
            PrimitiveKind::Shadow => Primitive::Shadow(self.shadows[index].clone()),
            PrimitiveKind::Quad => Primitive::Quad(self.quads[index].clone()),
            PrimitiveKind::Path => Primitive::Path(self.paths[index].clone()),
            PrimitiveKind::Underline => Primitive::Underline(self.underlines[index].clone()),
            PrimitiveKind::MonochromeSprite => {
                Primitive::MonochromeSprite(self.monochrome_sprites[index].clone())
            }
            PrimitiveKind::PolychromeSprite => {
                Primitive::PolychromeSprite(self.polychrome_sprites[index].clone())
            }
            PrimitiveKind::Surface => Primitive::Surface(self.surfaces[index].clone()),
            PrimitiveKind::Backdrop => Primitive::Backdrop(self.backdrops[index].clone()),
        }
    }

    pub(crate) fn replay(&mut self, range: Range<usize>, prev_scene: &Scene) {
        for operation in &prev_scene.paint_operations[range] {
            match operation {
                PaintOperation::Primitive(kind, index) => {
                    self.insert_primitive(prev_scene.primitive(*kind, *index))
                }
                PaintOperation::StartLayer(bounds) => self.push_layer(*bounds),
                PaintOperation::EndLayer => self.pop_layer(),
            }
        }
    }

    /// How much there is in one colour, for [`Self::ink`].
    pub(crate) fn inked(&self) -> (usize, usize) {
        (self.monochrome_sprites.len(), self.underlines.len())
    }

    /// Has the words and icons painted since `from` that are in `base` in
    /// `colour` instead, each as faint beside it as it was.
    pub(crate) fn ink(&mut self, from: (usize, usize), base: Hsla, colour: Hsla) {
        let sprites = self.monochrome_sprites[from.0..].iter_mut();
        let lines = self.underlines[from.1..].iter_mut();
        let colours = sprites.map(|it| &mut it.color).chain(lines.map(|it| &mut it.color));
        for own in colours {
            if (own.h, own.s, own.l) == (base.h, base.s, base.l) && base.a > 0. {
                *own = colour.opacity(own.a / base.a);
            }
        }
    }

    /// Turns the words and icons painted since `from` by `angle`, in radians
    /// clockwise, about `centre`.
    pub(crate) fn turn(&mut self, from: (usize, usize), angle: f32, centre: Point<ScaledPixels>) {
        if angle == 0. {
            return;
        }
        let turn = TransformationMatrix::unit()
            .translate(centre)
            .rotate(radians(angle))
            .translate(point(ScaledPixels(-centre.x.0), ScaledPixels(-centre.y.0)));
        for sprite in &mut self.monochrome_sprites[from.0..] {
            sprite.transformation = turn.compose(sprite.transformation);
        }
    }

    /// Paints `range` of `scene`, `by` further on, as much of it as `clip` shows.
    /// What's over what in it is known already, so it's placed over what's
    /// here as one thing, `depth` orders of its own deep ([`Scene::depth`]).
    pub(crate) fn paint_moved(
        &mut self,
        scene: &Scene,
        range: Range<usize>,
        by: Point<ScaledPixels>,
        clip: &ContentMask<ScaledPixels>,
        depth: u32,
    ) {
        if range.is_empty() {
            return;
        }
        let Some(extent) = scene.primitive_bounds.extent() else {
            return;
        };
        let visible = extent.moved(by).intersect(&clip.bounds);
        if visible.is_empty() {
            self.unseen += 1;
            return;
        }
        let layer = self.layer_stack.last().copied();
        let base = match layer {
            Some(_) => 0,
            None => self.primitive_bounds.insert_deep(visible, depth.max(1)) - 1,
        };
        // Where the clip's rounded corners are out of reach, it's a
        // rectangle.
        let radii = &clip.corner_radii;
        let radius = [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left]
            .into_iter()
            .fold(0., |most: f32, radius| most.max(radius.0));
        let (corners, across) = (&clip.corner_bounds, radius > 0.);
        let clear = |shown: &Bounds<ScaledPixels>| {
            !across
                || shown.top().0 >= corners.top().0 + radius
                    && shown.bottom().0 <= corners.bottom().0 - radius
                || shown.left().0 >= corners.left().0 + radius
                    && shown.right().0 <= corners.right().0 - radius
        };
        macro_rules! paint {
            ($list:ident, $kind:ident, $index:expr) => {{
                let recorded = &scene.$list[$index as usize];
                let mask = recorded.content_mask.bounds;
                let shown = recorded.bounds.intersect(&mask).moved(by);
                let shown = shown.intersect(&clip.bounds);
                if shown.is_empty() {
                    self.unseen += 1;
                    continue;
                }
                let mut primitive = recorded.clone();
                primitive.shift(by);
                primitive.content_mask.shift(by);
                if clear(&shown) {
                    let mask = &mut primitive.content_mask;
                    mask.bounds = mask.bounds.intersect(&clip.bounds);
                } else {
                    primitive.content_mask = primitive.content_mask.intersect(clip);
                }
                primitive.order = layer.unwrap_or(base + recorded.order);
                self.$list.push(primitive);
                self.paint_operations.push(PaintOperation::Primitive(
                    PrimitiveKind::$kind,
                    (self.$list.len() - 1) as u32,
                ));
            }};
        }
        for operation in &scene.paint_operations[range] {
            let PaintOperation::Primitive(kind, index) = operation else {
                // Its orders say what a layer did.
                continue;
            };
            match kind {
                PrimitiveKind::Shadow => paint!(shadows, Shadow, *index),
                PrimitiveKind::Quad => paint!(quads, Quad, *index),
                PrimitiveKind::Path => {
                    paint!(paths, Path, *index);
                    let id = PathId(self.paths.len() - 1);
                    if let Some(path) = self.paths.last_mut() {
                        path.id = id;
                    }
                }
                PrimitiveKind::Underline => paint!(underlines, Underline, *index),
                PrimitiveKind::MonochromeSprite => {
                    paint!(monochrome_sprites, MonochromeSprite, *index)
                }
                PrimitiveKind::PolychromeSprite => {
                    paint!(polychrome_sprites, PolychromeSprite, *index)
                }
                PrimitiveKind::Surface => paint!(surfaces, Surface, *index),
                PrimitiveKind::Backdrop => paint!(backdrops, Backdrop, *index),
            }
        }
    }

    /// How many orders deep it is.
    pub(crate) fn depth(&self) -> u32 {
        self.primitive_bounds.depth()
    }

    /// Whether an HDR picture is drawn, in its HDR frame or its
    /// tone-mapped one: a window on an HDR display is drawn in HDR only
    /// while one is.
    pub fn shows_hdr_pictures(&self) -> bool {
        self.polychrome_sprites
            .iter()
            .any(|sprite| sprite.hdr_peak != 0.0)
            || self.surfaces.iter().any(|surface| {
                matches!(&surface.source, SurfaceSource::Mapped(frame) if frame.hdr_peak().is_some())
                    || matches!(&surface.source, SurfaceSource::Shared(frame) if frame.descriptor().hdr_peak.is_some())
                    || matches!(&surface.source, SurfaceSource::Video(frame) if frame.colour.is_hdr())
            })
    }

    pub(crate) fn finish(&mut self) {
        // Each list is sorted into drawing order, and the paint operations
        // follow their primitives to where they've moved.
        let moved = [
            (
                PrimitiveKind::Shadow,
                sort_tracking(&mut self.shadows, |shadow| shadow.order),
            ),
            (
                PrimitiveKind::Quad,
                sort_tracking(&mut self.quads, |quad| quad.order),
            ),
            (
                PrimitiveKind::Path,
                sort_tracking(&mut self.paths, |path| path.order),
            ),
            (
                PrimitiveKind::Underline,
                sort_tracking(&mut self.underlines, |underline| underline.order),
            ),
            (
                PrimitiveKind::MonochromeSprite,
                sort_tracking(&mut self.monochrome_sprites, |sprite| {
                    (sprite.order, sprite.tile.texture_id.index)
                }),
            ),
            (
                PrimitiveKind::PolychromeSprite,
                sort_tracking(&mut self.polychrome_sprites, |sprite| {
                    (sprite.order, sprite.tile.texture_id.index)
                }),
            ),
            (
                PrimitiveKind::Surface,
                sort_tracking(&mut self.surfaces, |surface| surface.order),
            ),
            (
                PrimitiveKind::Backdrop,
                sort_tracking(&mut self.backdrops, |backdrop| backdrop.order),
            ),
        ];
        if moved.iter().all(|(_, moved)| moved.is_none()) {
            return;
        }
        for operation in &mut self.paint_operations {
            if let PaintOperation::Primitive(kind, index) = operation
                && let Some((_, Some(new_of_old))) = moved.iter().find(|(k, _)| k == kind)
            {
                *index = new_of_old[*index as usize];
            }
        }
    }

    /// The quads, in the order [`Self::batches`] goes through them.
    pub fn quads(&self) -> &[Quad] {
        &self.quads
    }

    /// The shadows, in the order [`Self::batches`] goes through them.
    pub fn shadows(&self) -> &[Shadow] {
        &self.shadows
    }

    /// The underlines, in the order [`Self::batches`] goes through them.
    pub fn underlines(&self) -> &[Underline] {
        &self.underlines
    }

    /// The monochrome sprites, in the order [`Self::batches`] goes through them.
    pub fn monochrome_sprites(&self) -> &[MonochromeSprite] {
        &self.monochrome_sprites
    }

    /// The polychrome sprites, in the order [`Self::batches`] goes through them.
    pub fn polychrome_sprites(&self) -> &[PolychromeSprite] {
        &self.polychrome_sprites
    }

    /// Other processes' GPU frames painted this frame, for the renderer to
    /// import before drawing.
    pub fn surfaces(&self) -> &[PaintSurface] {
        &self.surfaces
    }

    /// The plain fills painted, where each is and its colour, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fills(&self) -> impl Iterator<Item = (Bounds<ScaledPixels>, Hsla)> {
        self.quads
            .iter()
            .map(|quad| (quad.bounds, quad.background.solid))
    }

    /// The frame's primitives in batches of one kind (and one atlas
    /// texture, for sprites), in the order they're drawn.
    pub fn batches(&self) -> impl Iterator<Item = PrimitiveBatch<'_>> {
        BatchIterator {
            shadows: &self.shadows,
            shadows_start: 0,
            shadows_iter: self.shadows.iter().peekable(),
            quads: &self.quads,
            quads_start: 0,
            quads_iter: self.quads.iter().peekable(),
            paths: &self.paths,
            paths_start: 0,
            paths_iter: self.paths.iter().peekable(),
            underlines: &self.underlines,
            underlines_start: 0,
            underlines_iter: self.underlines.iter().peekable(),
            monochrome_sprites: &self.monochrome_sprites,
            monochrome_sprites_start: 0,
            monochrome_sprites_iter: self.monochrome_sprites.iter().peekable(),
            polychrome_sprites: &self.polychrome_sprites,
            polychrome_sprites_start: 0,
            polychrome_sprites_iter: self.polychrome_sprites.iter().peekable(),
            surfaces: &self.surfaces,
            surfaces_start: 0,
            surfaces_iter: self.surfaces.iter().peekable(),
            backdrops: &self.backdrops,
            backdrops_start: 0,
            backdrops_iter: self.backdrops.iter().peekable(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
pub(crate) enum PrimitiveKind {
    Shadow,
    #[default]
    Quad,
    Path,
    Underline,
    MonochromeSprite,
    PolychromeSprite,
    Surface,
    Backdrop,
}

pub(crate) enum PaintOperation {
    /// The primitive at this index in its kind's list.
    Primitive(PrimitiveKind, u32),
    StartLayer(Bounds<ScaledPixels>),
    EndLayer,
}

#[derive(Clone)]
pub(crate) enum Primitive {
    Shadow(Shadow),
    Quad(Quad),
    Path(Path<ScaledPixels>),
    Underline(Underline),
    MonochromeSprite(MonochromeSprite),
    PolychromeSprite(PolychromeSprite),
    Surface(PaintSurface),
    Backdrop(Backdrop),
}

/// Sorts `items` stably by `key`, in place; returns where each item went
/// (its new index, by its old one), or None when none moved.
fn sort_tracking<T, K: Ord>(items: &mut [T], mut key: impl FnMut(&T) -> K) -> Option<Vec<u32>> {
    if items.is_sorted_by_key(&mut key) {
        return None;
    }
    let mut old_of_new: Vec<u32> = (0..items.len() as u32).collect();
    old_of_new.sort_by_key(|&old| key(&items[old as usize]));
    let mut new_of_old = vec![0; items.len()];
    for (new, &old) in old_of_new.iter().enumerate() {
        new_of_old[old as usize] = new as u32;
    }
    // Each item moved to its new place by following the permutation's
    // cycles: no copies.
    let mut placed = vec![false; items.len()];
    for start in 0..items.len() {
        let mut at = start;
        while !placed[at] {
            placed[at] = true;
            let from = old_of_new[at] as usize;
            if from == start {
                break;
            }
            items.swap(at, from);
            at = from;
        }
    }
    Some(new_of_old)
}

/// Moving a primitive without redoing it.
pub(super) trait Shift {
    fn shift(&mut self, by: Point<ScaledPixels>);
}

impl Bounds<ScaledPixels> {
    pub(super) fn moved(mut self, by: Point<ScaledPixels>) -> Self {
        self.origin = self.origin + by;
        self
    }
}

impl Shift for ContentMask<ScaledPixels> {
    fn shift(&mut self, by: Point<ScaledPixels>) {
        self.bounds = self.bounds.moved(by);
        self.corner_bounds = self.corner_bounds.moved(by);
    }
}

impl Shift for Shadow {
    fn shift(&mut self, by: Point<ScaledPixels>) {
        self.bounds = self.bounds.moved(by);
        self.element_bounds = self.element_bounds.moved(by);
    }
}

impl Shift for Path<ScaledPixels> {
    fn shift(&mut self, by: Point<ScaledPixels>) {
        self.bounds = self.bounds.moved(by);
        for vertex in &mut self.vertices {
            vertex.xy_position = vertex.xy_position + by;
        }
    }
}

macro_rules! shift_bounds {
    ($($kind:ty),*) => {
        $(impl Shift for $kind {
            fn shift(&mut self, by: Point<ScaledPixels>) {
                self.bounds = self.bounds.moved(by);
            }
        })*
    };
}
shift_bounds!(Quad, Underline, PolychromeSprite, PaintSurface, Backdrop);

impl Shift for MonochromeSprite {
    fn shift(&mut self, by: Point<ScaledPixels>) {
        self.bounds = self.bounds.moved(by);
        self.transformation = self.transformation.carried(1., by);
    }
}

/// Scaling about a point, in device pixels: a point `p` is drawn at
/// `p * factor + offset`. What a layer grows or shrinks by while it
/// animates ([`crate::Window::with_element_zoom`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zoom {
    pub(crate) factor: f32,
    pub(crate) offset: Point<ScaledPixels>,
}

impl Zoom {
    /// Scaling by `factor` about `centre`.
    pub(crate) fn about(centre: Point<ScaledPixels>, factor: f32) -> Zoom {
        Zoom {
            factor,
            offset: point(
                ScaledPixels(centre.x.0 * (1. - factor)),
                ScaledPixels(centre.y.0 * (1. - factor)),
            ),
        }
    }

    /// This zoom, then `outer` (one it's inside).
    pub(crate) fn then(self, outer: Zoom) -> Zoom {
        Zoom {
            factor: self.factor * outer.factor,
            offset: outer.point(self.offset),
        }
    }

    pub(crate) fn point(&self, p: Point<ScaledPixels>) -> Point<ScaledPixels> {
        point(
            ScaledPixels(p.x.0 * self.factor + self.offset.x.0),
            ScaledPixels(p.y.0 * self.factor + self.offset.y.0),
        )
    }

    fn length(&self, length: ScaledPixels) -> ScaledPixels {
        ScaledPixels(length.0 * self.factor)
    }

    pub(crate) fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        Bounds {
            origin: self.point(bounds.origin),
            size: Size {
                width: self.length(bounds.size.width),
                height: self.length(bounds.size.height),
            },
        }
    }

    pub(crate) fn mask(&self, mask: &ContentMask<ScaledPixels>) -> ContentMask<ScaledPixels> {
        ContentMask {
            bounds: self.bounds(mask.bounds),
            corner_radii: self.corners(mask.corner_radii),
            corner_bounds: self.bounds(mask.corner_bounds),
        }
    }

    /// The mask that's `mask` once it's drawn so.
    pub(crate) fn undone(&self, mask: &ContentMask<ScaledPixels>) -> ContentMask<ScaledPixels> {
        let factor = 1. / self.factor;
        let offset = self.offset.map(|by| ScaledPixels(-by.0 * factor));
        Zoom { factor, offset }.mask(mask)
    }

    fn corners(&self, corners: Corners<ScaledPixels>) -> Corners<ScaledPixels> {
        Corners {
            top_left: self.length(corners.top_left),
            top_right: self.length(corners.top_right),
            bottom_right: self.length(corners.bottom_right),
            bottom_left: self.length(corners.bottom_left),
        }
    }

    fn edges(&self, edges: Edges<ScaledPixels>) -> Edges<ScaledPixels> {
        Edges {
            top: self.length(edges.top),
            right: self.length(edges.right),
            bottom: self.length(edges.bottom),
            left: self.length(edges.left),
        }
    }
}

impl Primitive {
    /// Drawn `opacity` as opaque as it is.
    pub(crate) fn fade(&mut self, opacity: f32) {
        match self {
            Primitive::Shadow(shadow) => shadow.color = shadow.color.opacity(opacity),
            Primitive::Quad(quad) => {
                quad.background = quad.background.opacity(opacity);
                quad.border_color = quad.border_color.opacity(opacity);
            }
            Primitive::Path(path) => path.fade(opacity),
            Primitive::Underline(underline) => {
                underline.color = underline.color.opacity(opacity)
            }
            Primitive::MonochromeSprite(sprite) => sprite.color = sprite.color.opacity(opacity),
            Primitive::PolychromeSprite(sprite) => sprite.opacity *= opacity,
            Primitive::Surface(surface) => surface.opacity *= opacity,
            Primitive::Backdrop(backdrop) => backdrop.opacity *= opacity,
        }
    }

    /// Clipped to `mask` too.
    pub(crate) fn clip(&mut self, mask: &ContentMask<ScaledPixels>) {
        self.set_mask(self.content_mask().intersect(mask));
    }

    /// Clipped to `mask` alone.
    pub(crate) fn set_mask(&mut self, mask: ContentMask<ScaledPixels>) {
        *match self {
            Primitive::Shadow(shadow) => &mut shadow.content_mask,
            Primitive::Quad(quad) => &mut quad.content_mask,
            Primitive::Path(path) => &mut path.content_mask,
            Primitive::Underline(underline) => &mut underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::Surface(surface) => &mut surface.content_mask,
            Primitive::Backdrop(backdrop) => &mut backdrop.content_mask,
        } = mask;
    }

    /// Drawn scaled by `zoom`: where it is, its size, its corners, edges
    /// and blur, and what clips it. A glyph's or picture's raster is
    /// stretched, not drawn afresh: it's for something growing into place.
    pub(crate) fn zoom(&mut self, zoom: Zoom) {
        match self {
            Primitive::Shadow(shadow) => {
                shadow.bounds = zoom.bounds(shadow.bounds);
                shadow.element_bounds = zoom.bounds(shadow.element_bounds);
                shadow.content_mask = zoom.mask(&shadow.content_mask);
                shadow.corner_radii = zoom.corners(shadow.corner_radii);
                shadow.blur_radius = zoom.length(shadow.blur_radius);
            }
            Primitive::Quad(quad) => {
                quad.bounds = zoom.bounds(quad.bounds);
                quad.content_mask = zoom.mask(&quad.content_mask);
                quad.corner_radii = zoom.corners(quad.corner_radii);
                quad.border_widths = zoom.edges(quad.border_widths);
            }
            Primitive::Path(path) => {
                path.bounds = zoom.bounds(path.bounds);
                path.content_mask = zoom.mask(&path.content_mask);
                for vertex in &mut path.vertices {
                    vertex.xy_position = zoom.point(vertex.xy_position);
                }
            }
            Primitive::Underline(underline) => {
                underline.bounds = zoom.bounds(underline.bounds);
                underline.content_mask = zoom.mask(&underline.content_mask);
                underline.thickness = zoom.length(underline.thickness);
            }
            Primitive::MonochromeSprite(sprite) => {
                sprite.bounds = zoom.bounds(sprite.bounds);
                sprite.content_mask = zoom.mask(&sprite.content_mask);
                sprite.transformation = sprite.transformation.carried(zoom.factor, zoom.offset);
            }
            Primitive::PolychromeSprite(sprite) => {
                sprite.bounds = zoom.bounds(sprite.bounds);
                sprite.content_mask = zoom.mask(&sprite.content_mask);
                sprite.corner_radii = zoom.corners(sprite.corner_radii);
            }
            Primitive::Surface(surface) => {
                surface.bounds = zoom.bounds(surface.bounds);
                surface.content_mask = zoom.mask(&surface.content_mask);
            }
            Primitive::Backdrop(backdrop) => {
                backdrop.bounds = zoom.bounds(backdrop.bounds);
                backdrop.content_mask = zoom.mask(&backdrop.content_mask);
                backdrop.corner_radii = zoom.corners(backdrop.corner_radii);
                backdrop.blur_radius = zoom.length(backdrop.blur_radius);
            }
        }
    }

    pub fn bounds(&self) -> &Bounds<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.bounds,
            Primitive::Quad(quad) => &quad.bounds,
            Primitive::Path(path) => &path.bounds,
            Primitive::Underline(underline) => &underline.bounds,
            Primitive::MonochromeSprite(sprite) => &sprite.bounds,
            Primitive::PolychromeSprite(sprite) => &sprite.bounds,
            Primitive::Surface(surface) => &surface.bounds,
            Primitive::Backdrop(backdrop) => &backdrop.bounds,
        }
    }

    pub fn content_mask(&self) -> &ContentMask<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.content_mask,
            Primitive::Quad(quad) => &quad.content_mask,
            Primitive::Path(path) => &path.content_mask,
            Primitive::Underline(underline) => &underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &sprite.content_mask,
            Primitive::Surface(surface) => &surface.content_mask,
            Primitive::Backdrop(backdrop) => &backdrop.content_mask,
        }
    }
}

struct BatchIterator<'a> {
    shadows: &'a [Shadow],
    shadows_start: usize,
    shadows_iter: Peekable<slice::Iter<'a, Shadow>>,
    quads: &'a [Quad],
    quads_start: usize,
    quads_iter: Peekable<slice::Iter<'a, Quad>>,
    paths: &'a [Path<ScaledPixels>],
    paths_start: usize,
    paths_iter: Peekable<slice::Iter<'a, Path<ScaledPixels>>>,
    underlines: &'a [Underline],
    underlines_start: usize,
    underlines_iter: Peekable<slice::Iter<'a, Underline>>,
    monochrome_sprites: &'a [MonochromeSprite],
    monochrome_sprites_start: usize,
    monochrome_sprites_iter: Peekable<slice::Iter<'a, MonochromeSprite>>,
    polychrome_sprites: &'a [PolychromeSprite],
    polychrome_sprites_start: usize,
    polychrome_sprites_iter: Peekable<slice::Iter<'a, PolychromeSprite>>,
    surfaces: &'a [PaintSurface],
    surfaces_start: usize,
    surfaces_iter: Peekable<slice::Iter<'a, PaintSurface>>,
    backdrops: &'a [Backdrop],
    backdrops_start: usize,
    backdrops_iter: Peekable<slice::Iter<'a, Backdrop>>,
}

impl<'a> Iterator for BatchIterator<'a> {
    type Item = PrimitiveBatch<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut orders_and_kinds = [
            (
                self.shadows_iter.peek().map(|s| s.order),
                PrimitiveKind::Shadow,
            ),
            (self.quads_iter.peek().map(|q| q.order), PrimitiveKind::Quad),
            (self.paths_iter.peek().map(|q| q.order), PrimitiveKind::Path),
            (
                self.underlines_iter.peek().map(|u| u.order),
                PrimitiveKind::Underline,
            ),
            (
                self.monochrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::MonochromeSprite,
            ),
            (
                self.polychrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::PolychromeSprite,
            ),
            (
                self.surfaces_iter.peek().map(|s| s.order),
                PrimitiveKind::Surface,
            ),
            (
                self.backdrops_iter.peek().map(|b| b.order),
                PrimitiveKind::Backdrop,
            ),
        ];
        orders_and_kinds.sort_by_key(|(order, kind)| (order.unwrap_or(u32::MAX), *kind));

        let first = orders_and_kinds[0];
        let second = orders_and_kinds[1];
        let (batch_kind, max_order_and_kind) = if first.0.is_some() {
            (first.1, (second.0.unwrap_or(u32::MAX), second.1))
        } else {
            return None;
        };

        match batch_kind {
            PrimitiveKind::Shadow => {
                let shadows_start = self.shadows_start;
                let mut shadows_end = shadows_start + 1;
                self.shadows_iter.next();
                while self
                    .shadows_iter
                    .next_if(|shadow| (shadow.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    shadows_end += 1;
                }
                self.shadows_start = shadows_end;
                Some(PrimitiveBatch::Shadows(
                    &self.shadows[shadows_start..shadows_end],
                ))
            }
            PrimitiveKind::Quad => {
                let quads_start = self.quads_start;
                let mut quads_end = quads_start + 1;
                self.quads_iter.next();
                while self
                    .quads_iter
                    .next_if(|quad| (quad.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    quads_end += 1;
                }
                self.quads_start = quads_end;
                Some(PrimitiveBatch::Quads(&self.quads[quads_start..quads_end]))
            }
            PrimitiveKind::Path => {
                let paths_start = self.paths_start;
                let mut paths_end = paths_start + 1;
                self.paths_iter.next();
                while self
                    .paths_iter
                    .next_if(|path| (path.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    paths_end += 1;
                }
                self.paths_start = paths_end;
                Some(PrimitiveBatch::Paths(&self.paths[paths_start..paths_end]))
            }
            PrimitiveKind::Underline => {
                let underlines_start = self.underlines_start;
                let mut underlines_end = underlines_start + 1;
                self.underlines_iter.next();
                while self
                    .underlines_iter
                    .next_if(|underline| (underline.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    underlines_end += 1;
                }
                self.underlines_start = underlines_end;
                Some(PrimitiveBatch::Underlines(
                    &self.underlines[underlines_start..underlines_end],
                ))
            }
            PrimitiveKind::MonochromeSprite => {
                let texture_id = self.monochrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.monochrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.monochrome_sprites_iter.next();
                while self
                    .monochrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.monochrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    sprites: &self.monochrome_sprites[sprites_start..sprites_end],
                })
            }
            PrimitiveKind::PolychromeSprite => {
                let texture_id = self.polychrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.polychrome_sprites_start;
                let mut sprites_end = self.polychrome_sprites_start + 1;
                self.polychrome_sprites_iter.next();
                while self
                    .polychrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.polychrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    sprites: &self.polychrome_sprites[sprites_start..sprites_end],
                })
            }
            PrimitiveKind::Surface => {
                let surfaces_start = self.surfaces_start;
                let mut surfaces_end = surfaces_start + 1;
                self.surfaces_iter.next();
                while self
                    .surfaces_iter
                    .next_if(|surface| (surface.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    surfaces_end += 1;
                }
                self.surfaces_start = surfaces_end;
                Some(PrimitiveBatch::Surfaces(
                    &self.surfaces[surfaces_start..surfaces_end],
                ))
            }
            PrimitiveKind::Backdrop => {
                // One draw order and blur radius per batch: its backdrops
                // are disjoint (or one would come after the other), so the
                // renderer blurs them all from the same frame, in one chain
                // of passes sized for that radius.
                let first = self.backdrops_iter.peek().unwrap();
                let (order, blur_radius) = (first.order, first.blur_radius);
                let backdrops_start = self.backdrops_start;
                let mut backdrops_end = backdrops_start + 1;
                self.backdrops_iter.next();
                while self
                    .backdrops_iter
                    .next_if(|backdrop| {
                        (backdrop.order, batch_kind) < max_order_and_kind
                            && backdrop.order == order
                            && backdrop.blur_radius == blur_radius
                    })
                    .is_some()
                {
                    backdrops_end += 1;
                }
                self.backdrops_start = backdrops_end;
                Some(PrimitiveBatch::Backdrops(
                    &self.backdrops[backdrops_start..backdrops_end],
                ))
            }
        }
    }
}

/// A run of a scene's primitives of one kind, drawn together.
#[derive(Debug)]
pub enum PrimitiveBatch<'a> {
    /// Box shadows.
    Shadows(&'a [Shadow]),
    /// Rectangles: backgrounds and borders.
    Quads(&'a [Quad]),
    /// Vector paths, rasterized with antialiasing.
    Paths(&'a [Path<ScaledPixels>]),
    /// Underlines and strikethroughs, straight or wavy.
    Underlines(&'a [Underline]),
    /// Glyphs and icons, tinted, from one atlas texture.
    MonochromeSprites {
        /// The atlas texture they're all in.
        texture_id: AtlasTextureId,
        /// The sprites.
        sprites: &'a [MonochromeSprite],
    },
    /// Pictures and emoji, from one atlas texture.
    PolychromeSprites {
        /// The atlas texture they're all in.
        texture_id: AtlasTextureId,
        /// The sprites.
        sprites: &'a [PolychromeSprite],
    },
    /// Other processes' GPU frames.
    Surfaces(&'a [PaintSurface]),
    /// Backdrop blurs sharing one blur radius. A renderer draws them over
    /// everything painted before them: the batch iterator never lets a
    /// later primitive come before a backdrop batch.
    Backdrops(&'a [Backdrop]),
}

/// A rectangle with rounded corners, a background and a border. Like
/// every primitive, laid out as the shaders' struct of the same name, in
/// device pixels, clipped to its content mask.
#[derive(Default, Debug, Clone)]
#[repr(C)]
pub struct Quad {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// Solid or dashed.
    pub border_style: BorderStyle,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Its fill: a colour, a gradient or a pattern.
    pub background: Background,
    /// The border's colour.
    pub border_color: Hsla,
    /// The corners' radii.
    pub corner_radii: Corners<ScaledPixels>,
    /// The border's width on each side.
    pub border_widths: Edges<ScaledPixels>,
}

impl From<Quad> for Primitive {
    fn from(quad: Quad) -> Self {
        Primitive::Quad(quad)
    }
}

/// An underline or strikethrough.
#[derive(Debug, Clone)]
#[repr(C)]
pub struct Underline {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// Aligns what follows to 8 bytes, as the shaders expect.
    pub pad: u32,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Its colour.
    pub color: Hsla,
    /// How thick its line is.
    pub thickness: ScaledPixels,
    /// 1 for a wavy line, 0 for a straight one.
    pub wavy: u32,
}

impl From<Underline> for Primitive {
    fn from(underline: Underline) -> Self {
        Primitive::Underline(underline)
    }
}

/// A box shadow.
#[derive(Debug, Clone)]
#[repr(C)]
pub struct Shadow {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// How far it's blurred: CSS's blur radius, twice the Gaussian's
    /// standard deviation.
    pub blur_radius: ScaledPixels,
    /// The shadow's own rectangle, before blurring.
    pub bounds: Bounds<ScaledPixels>,
    /// The corners' radii.
    pub corner_radii: Corners<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Its colour.
    pub color: Hsla,
    /// The casting element's border box, rounded by `corner_radii`. As in
    /// CSS, a box shadow is drawn only outside it, so a translucent element
    /// (or one blurring its backdrop) doesn't show its own shadow through.
    pub element_bounds: Bounds<ScaledPixels>,
}

impl From<Shadow> for Primitive {
    fn from(shadow: Shadow) -> Self {
        Primitive::Shadow(shadow)
    }
}

/// The style of a border.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(C)]
pub enum BorderStyle {
    /// A solid border.
    #[default]
    Solid = 0,
    /// A dashed border.
    Dashed = 1,
}

/// A data type representing a 2 dimensional transformation that can be applied to an element.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TransformationMatrix {
    /// 2x2 matrix containing rotation and scale,
    /// stored row-major
    pub rotation_scale: [[f32; 2]; 2],
    /// translation vector
    pub translation: [f32; 2],
}

impl Eq for TransformationMatrix {}

impl TransformationMatrix {
    /// The unit matrix, has no effect.
    pub fn unit() -> Self {
        Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [0.0, 0.0],
        }
    }

    /// Move the origin by a given point
    pub fn translate(self, point: Point<ScaledPixels>) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [point.x.0, point.y.0],
        })
    }

    /// Clockwise rotation in radians around the origin
    pub fn rotate(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [
                [angle.0.cos(), -angle.0.sin()],
                [angle.0.sin(), angle.0.cos()],
            ],
            translation: [0.0, 0.0],
        })
    }

    /// Scale around the origin
    pub fn scale(self, size: Size<f32>) -> Self {
        self.compose(Self {
            rotation_scale: [[size.width, 0.0], [0.0, size.height]],
            translation: [0.0, 0.0],
        })
    }

    /// The same turn and scale for what's drawn at `p * factor + offset`
    /// rather than at `p`, so it turns about its own centre there too.
    pub(crate) fn carried(self, factor: f32, offset: Point<ScaledPixels>) -> Self {
        let [[a, b], [c, d]] = self.rotation_scale;
        let (x, y) = (offset.x.0, offset.y.0);
        Self {
            translation: [
                self.translation[0] * factor + x - (a * x + b * y),
                self.translation[1] * factor + y - (c * x + d * y),
            ],
            ..self
        }
    }

    /// Perform matrix multiplication with another transformation
    /// to produce a new transformation that is the result of
    /// applying both transformations: first, `other`, then `self`.
    #[inline]
    pub fn compose(self, other: TransformationMatrix) -> TransformationMatrix {
        if other == Self::unit() {
            return self;
        }
        // Perform matrix multiplication
        TransformationMatrix {
            rotation_scale: [
                [
                    self.rotation_scale[0][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][0],
                    self.rotation_scale[0][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][1],
                ],
                [
                    self.rotation_scale[1][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][0],
                    self.rotation_scale[1][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][1],
                ],
            ],
            translation: [
                self.translation[0]
                    + self.rotation_scale[0][0] * other.translation[0]
                    + self.rotation_scale[0][1] * other.translation[1],
                self.translation[1]
                    + self.rotation_scale[1][0] * other.translation[0]
                    + self.rotation_scale[1][1] * other.translation[1],
            ],
        }
    }

    /// Apply transformation to a point, mainly useful for debugging
    pub fn apply(&self, point: Point<Pixels>) -> Point<Pixels> {
        let input = [point.x.0, point.y.0];
        let mut output = self.translation;
        for (i, output_cell) in output.iter_mut().enumerate() {
            for (k, input_cell) in input.iter().enumerate() {
                *output_cell += self.rotation_scale[i][k] * *input_cell;
            }
        }
        Point::new(output[0].into(), output[1].into())
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self::unit()
    }
}

/// A glyph or icon: an alpha mask from the atlas, tinted.
#[derive(Clone, Debug)]
#[repr(C)]
pub struct MonochromeSprite {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// Aligns what follows to 8 bytes, as the shaders expect.
    pub pad: u32,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Its tint.
    pub color: Hsla,
    /// Where its mask is in the atlas.
    pub tile: AtlasTile,
    /// A rotation and scale about its bounds' origin.
    pub transformation: TransformationMatrix,
}

impl From<MonochromeSprite> for Primitive {
    fn from(sprite: MonochromeSprite) -> Self {
        Primitive::MonochromeSprite(sprite)
    }
}

/// A picture or emoji from the atlas.
#[derive(Clone, Debug)]
#[repr(C)]
pub struct PolychromeSprite {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// For an HDR picture's frame (linear light, 16-bit float), its peak
    /// over reference white; 0 for an 8-bit sRGB one. An HDR picture drawn
    /// from its 8-bit, tone-mapped frame (in a window drawn in SDR) has its
    /// peak negated: drawn as 8-bit, it still tells the platform an HDR
    /// picture is showing ([`Scene::shows_hdr_pictures`]). Also aligns to
    /// 8 bytes.
    pub hdr_peak: f32,
    /// Whether it's drawn in grey.
    pub grayscale: bool,
    /// Its opacity, 0 to 1.
    pub opacity: f32,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The corners' radii.
    pub corner_radii: Corners<ScaledPixels>,
    /// Where it is in the atlas.
    pub tile: AtlasTile,
    /// Radians clockwise it's turned by. `bounds` is then the box round it.
    pub angle: f32,
    /// Aligns to 8 bytes.
    pub pad: u32,
}

impl From<PolychromeSprite> for Primitive {
    fn from(sprite: PolychromeSprite) -> Self {
        Primitive::PolychromeSprite(sprite)
    }
}

/// A texture source drawn outside the host image atlas.
#[derive(Clone, Debug)]
pub enum SurfaceSource {
    /// A premultiplied BGRA dma-buf plane from an external producer.
    DmaBuf(DmaBufFrame),
    /// A decoder's frame, brightness and colour apart.
    Video(VideoFrame),
    /// A leased Vulkan RGBA texture in straight alpha.
    Shared(crate::SharedImage),
    /// A CPU-composed straight-alpha RGBA buffer on this renderer's device.
    Mapped(crate::MappedFrame),
}

impl SurfaceSource {
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::DmaBuf(frame) => (frame.width, frame.height),
            Self::Video(frame) => frame.upright(),
            Self::Shared(frame) => (frame.descriptor().width, frame.descriptor().height),
            Self::Mapped(frame) => frame.dimensions(),
        }
    }
}

/// A GPU image drawn with the surface pipeline.
#[derive(Clone, Debug)]
pub struct PaintSurface {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Image to sample.
    pub source: SurfaceSource,
    /// Image corner radii after applying the window scale.
    pub corner_radii: crate::Corners<ScaledPixels>,
    /// Accumulated opacity of this image and its ancestors.
    pub opacity: f32,
    /// Whether the image is drawn in grayscale.
    pub grayscale: bool,
    /// Whether a dma-buf's fourth byte means nothing, and it covers what's
    /// behind it ([`crate::Window::paint_opaque_dma_buf`]).
    pub opaque: bool,
    /// For direct presentation only. Upgrading this before attaching the
    /// buffer prevents reuse until the compositor releases it. A retained
    /// scene alone must never hold up the producer.
    pub presentation: Option<std::sync::Weak<dyn Send + Sync>>,
}

/// A frame another process drew on the GPU and shared as a dma-buf
/// (Chromium off screen, a video decoder): one BGRA plane laid out by a
/// DRM format modifier. The renderer imports each buffer once, by `key`,
/// and draws it as a texture, so a producer cycling through a few buffers
/// costs no copies at all ([`crate::Window::paint_dma_buf`]).
#[derive(Clone, Debug)]
pub struct DmaBufFrame {
    /// The buffer; the renderer imports a duplicate of it.
    pub fd: std::sync::Arc<std::os::fd::OwnedFd>,
    /// Stays the same for the same buffer, and differs between buffers
    /// alive at once (its inode, say): an import is kept by it.
    pub key: u64,
    /// Its size in pixels.
    pub width: u32,
    /// Its size in pixels.
    pub height: u32,
    /// Bytes a row.
    pub stride: u32,
    /// Where the plane starts.
    pub offset: u32,
    /// Its DRM format modifier.
    pub modifier: u64,
}

/// A frame a video decoder left in memory of its own, shared as a dma-buf:
/// brightness, then colour at half the size, as decoders give them (NV12, or
/// P010 with ten bits). The GPU turns it into colours as it's drawn, so a
/// frame is never copied ([`crate::Window::paint_video`]).
#[derive(Clone, Debug)]
pub struct VideoFrame {
    /// The buffer. It's let go of once nothing else holds this `Arc`, so a
    /// producer keeps its own while the buffer may be used again.
    pub fd: std::sync::Arc<std::os::fd::OwnedFd>,
    /// As [`DmaBufFrame::key`].
    pub key: u64,
    /// The picture's size in pixels, before it's turned.
    pub width: u32,
    /// The picture's size in pixels, before it's turned.
    pub height: u32,
    /// Where the brightness and the colour planes start, and their bytes a row.
    pub planes: [(u32, u32); 2],
    /// Ten bits in the top of sixteen (P010), rather than eight (NV12).
    pub deep: bool,
    /// Its DRM format modifier: 0 for plain rows.
    pub modifier: u64,
    /// How its colours are written.
    pub colour: VideoColour,
    /// Quarter turns clockwise to draw it by.
    pub turn: u8,
    /// Radians clockwise to turn it by after that, as when a quarter turn
    /// is shown as it happens.
    pub angle: f32,
}

/// The box round `bounds` turned about their middle by `angle`, in radians.
pub(crate) fn box_round(bounds: Bounds<ScaledPixels>, angle: f32) -> Bounds<ScaledPixels> {
    if angle == 0. {
        return bounds;
    }
    let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
    let Size { width, height } = bounds.size;
    let round = crate::size(width * cos + height * sin, width * sin + height * cos);
    Bounds::centered_at(bounds.center(), round)
}

impl VideoFrame {
    /// Its size once turned.
    pub fn upright(&self) -> (u32, u32) {
        match self.turn % 2 {
            0 => (self.width, self.height),
            _ => (self.height, self.width),
        }
    }
}

/// How a video's colours are written: the numbers of ITU-T H.273, which video
/// files use. 2 is unsaid, and guessed as players do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoColour {
    /// Which red, green and blue: 1 BT.709, 9 BT.2020, 12 Display P3.
    pub primaries: u8,
    /// Its curve: 16 is PQ and 18 HLG, the two of HDR.
    pub transfer: u8,
    /// How brightness and colour come from red, green and blue.
    pub matrix: u8,
    /// Whether every code is used, or black starts at 16 of 255.
    pub full: bool,
    /// The brightest it gets, in cd/m², for an HDR video that says.
    pub peak: Option<f32>,
}

impl VideoColour {
    /// Whether it goes brighter than ordinary white.
    pub fn is_hdr(&self) -> bool {
        matches!(self.transfer, 16 | 18)
    }

    /// The brightest it gets, as a multiple of white (203 cd/m²).
    pub fn hdr_peak(&self) -> Option<f32> {
        // Films are mostly finished for 1000 cd/m², and HLG always is.
        let said = self.peak.filter(|peak| self.transfer == 16 && *peak >= 203.);
        self.is_hdr().then(|| said.unwrap_or(1000.) / 203.)
    }

    /// What turns samples into red, green and blue: the brightness's offset
    /// and scale, the colours' scale and centre; then how much of Cr goes to
    /// red, of Cb and Cr is taken from green, and of Cb goes to blue.
    /// `height` is the picture's, to guess by: large ones are BT.709.
    pub fn conversion(&self, deep: bool, height: u32) -> [[f32; 4]; 2] {
        // The shares of red and of blue in brightness.
        let (red, blue) = match self.matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            5 | 6 => (0.299, 0.114),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ if self.is_hdr() => (0.2627, 0.0593),
            _ if height >= 720 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        let green = 1. - red - blue;
        let (to_red, to_blue) = (2. * (1. - red), 2. * (1. - blue));
        // A sample reads as its code over `top`.
        let (unit, codes, top) = match deep {
            true => (4., 1023., 65535. / 64.),
            false => (1., 255., 255.),
        };
        let (offset, bright, colour) = match self.full {
            true => (0., top / codes, top / codes),
            false => (
                16. * unit / top,
                top / (219. * unit),
                top / (224. * unit),
            ),
        };
        [
            [offset, bright, colour, 128. * unit / top],
            [
                to_red,
                to_blue * blue / green,
                to_red * red / green,
                to_blue,
            ],
        ]
    }
}

impl From<PaintSurface> for Primitive {
    fn from(surface: PaintSurface) -> Self {
        Primitive::Surface(surface)
    }
}

/// A blurred copy of what was painted beneath `bounds` (CSS
/// `backdrop-filter: blur()`), masked by its rounded corners and content mask.
///
/// The blur is a Gaussian whose standard deviation is `blur_radius`, the
/// same as CSS `blur(<radius>)`. Painted before an element's background, so
/// a translucent background tints the frosted glass.
#[derive(Clone, Debug)]
pub struct Backdrop {
    /// Its place in drawing order.
    pub order: DrawOrder,
    /// The blur's standard deviation.
    pub blur_radius: ScaledPixels,
    /// Where it is.
    pub bounds: Bounds<ScaledPixels>,
    /// What it's clipped to.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The corners' radii.
    pub corner_radii: Corners<ScaledPixels>,
    /// The element's opacity: the blurred copy fades into the unblurred
    /// backdrop as it falls.
    pub opacity: f32,
    /// How much the blurred copy varies from pixel to pixel, in 8-bit levels,
    /// so its soft gradients don't show their steps ([`Backdrop::dither_under`]).
    pub dither: f32,
    /// Amount of colour retained by the blur, from grey (0) to unchanged (1).
    pub saturation: f32,
}

impl Backdrop {
    /// The noise that comes to one 8-bit level once a tint `alpha` opaque is
    /// painted over it. The tint shrinks the noise as it does the blur, and
    /// rounds to 8 bits again: a single level beneath it left most of each
    /// step with none, and the steps showed as bands.
    pub fn dither_under(alpha: f32) -> f32 {
        (1. - alpha.clamp(0., 1.)).recip().min(8.)
    }
}

impl From<Backdrop> for Primitive {
    fn from(backdrop: Backdrop) -> Self {
        Primitive::Backdrop(backdrop)
    }
}

/// A path's identity within a frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathId(pub(crate) usize);

/// A line made up of a series of vertices and control points.
#[derive(Clone, Debug)]
pub struct Path<P: Clone + Debug + Default + PartialEq> {
    pub(crate) id: PathId,
    pub(crate) order: DrawOrder,
    pub(crate) bounds: Bounds<P>,
    pub(crate) content_mask: ContentMask<P>,
    pub(crate) vertices: Vec<PathVertex<P>>,
    pub(crate) color: Background,
    /// The colours of one that has several ([`Path::fill`]), each with where
    /// its vertices end.
    pub(crate) fills: Vec<(usize, Background)>,
    start: Point<P>,
    current: Point<P>,
    contour_count: usize,
}

impl Path<Pixels> {
    /// Create a new path with the given starting point.
    pub fn new(start: Point<Pixels>) -> Self {
        Self {
            id: PathId(0),
            order: DrawOrder::default(),
            vertices: Vec::new(),
            start,
            current: start,
            bounds: Bounds {
                origin: start,
                size: Default::default(),
            },
            content_mask: Default::default(),
            color: Default::default(),
            contour_count: 0,
            fills: Vec::new(),
        }
    }

    /// Adds the shape with these four corners, in order round it.
    pub fn push_quad(&mut self, corners: [Point<Pixels>; 4]) {
        let (mut least, mut most) = (self.bounds.origin, self.bounds.bottom_right());
        for corner in &corners {
            least = least.min(corner);
            most = most.max(corner);
        }
        self.bounds = Bounds::from_corners(least, most);
        let [a, b, c, d] = corners;
        // All of it is inside (`PathVertex::st_position`).
        let inside = point(0., 1.);
        let vertices = [a, b, c, a, c, d].map(|xy_position| PathVertex {
            xy_position,
            st_position: inside,
        });
        self.vertices.extend(vertices);
    }

    /// What's been added since the last fill is this colour, over what came
    /// before: a picture made of many shapes, drawn as one
    /// ([`crate::Shapes::paint_filled_path`]).
    pub fn fill(&mut self, color: impl Into<Background>) {
        self.fills.push((self.vertices.len(), color.into()));
    }

    /// Scale this path by the given factor.
    pub fn scale(&self, factor: f32) -> Path<ScaledPixels> {
        Path {
            id: self.id,
            order: self.order,
            bounds: self.bounds.scale(factor),
            content_mask: self.content_mask.scale(factor),
            vertices: self
                .vertices
                .iter()
                .map(|vertex| vertex.scale(factor))
                .collect(),
            start: self.start.map(|start| start.scale(factor)),
            current: self.current.scale(factor),
            contour_count: self.contour_count,
            color: self.color,
            fills: self.fills.clone(),
        }
    }

    /// Move the start, current point to the given point.
    pub fn move_to(&mut self, to: Point<Pixels>) {
        self.contour_count += 1;
        self.start = to;
        self.current = to;
    }

    /// Draw a straight line from the current point to the given point.
    pub fn line_to(&mut self, to: Point<Pixels>) {
        self.contour_count += 1;
        if self.contour_count > 1 {
            self.push_triangle(
                (self.start, self.current, to),
                (point(0., 1.), point(0., 1.), point(0., 1.)),
            );
        }
        self.current = to;
    }

    /// Push a triangle to the Path.
    pub fn push_triangle(
        &mut self,
        xy: (Point<Pixels>, Point<Pixels>, Point<Pixels>),
        st: (Point<f32>, Point<f32>, Point<f32>),
    ) {
        self.bounds = self
            .bounds
            .union(&Bounds {
                origin: xy.0,
                size: Default::default(),
            })
            .union(&Bounds {
                origin: xy.1,
                size: Default::default(),
            })
            .union(&Bounds {
                origin: xy.2,
                size: Default::default(),
            });

        self.vertices.push(PathVertex {
            xy_position: xy.0,
            st_position: st.0,
        });
        self.vertices.push(PathVertex {
            xy_position: xy.1,
            st_position: st.1,
        });
        self.vertices.push(PathVertex {
            xy_position: xy.2,
            st_position: st.2,
        });
    }
}

impl<T> Path<T>
where
    T: Clone + Debug + Default + PartialEq + PartialOrd + Add<T, Output = T> + Sub<Output = T>,
{
    /// The part of its bounds its content mask leaves.
    pub fn clipped_bounds(&self) -> Bounds<T> {
        self.bounds.intersect(&self.content_mask.bounds)
    }
}

impl<P: Clone + Debug + Default + PartialEq> Path<P> {
    /// Its place in drawing order.
    pub fn order(&self) -> DrawOrder {
        self.order
    }

    /// The rectangle around it, which a gradient fill spans.
    pub fn bounds(&self) -> &Bounds<P> {
        &self.bounds
    }

    /// What it's clipped to.
    pub fn content_mask(&self) -> &ContentMask<P> {
        &self.content_mask
    }

    /// Its triangles' vertices, three to a triangle.
    pub fn vertices(&self) -> &[PathVertex<P>] {
        &self.vertices
    }

    /// Its fills, each with the vertices it's of.
    pub fn fills(&self) -> impl Iterator<Item = (Range<usize>, &Background)> {
        let whole = self.fills.is_empty().then_some((0..self.vertices.len(), &self.color));
        let mut from = 0;
        let each = self.fills.iter().map(move |(to, color)| {
            let range = from..*to;
            from = *to;
            (range, color)
        });
        whole.into_iter().chain(each)
    }

    pub(crate) fn fade(&mut self, opacity: f32) {
        self.color = self.color.opacity(opacity);
        for (_, color) in &mut self.fills {
            *color = color.opacity(opacity);
        }
    }
}

impl From<Path<ScaledPixels>> for Primitive {
    fn from(path: Path<ScaledPixels>) -> Self {
        Primitive::Path(path)
    }
}

/// A vertex of a path's triangles.
#[derive(Clone, Debug)]
#[repr(C)]
pub struct PathVertex<P: Clone + Debug + Default + PartialEq> {
    /// Where it is.
    pub xy_position: Point<P>,
    /// Its position for the curve test (Loop and Blinn): a point on a
    /// quadratic curve's triangle is inside when `s² - t < 0`.
    pub st_position: Point<f32>,
}

impl PathVertex<Pixels> {
    pub(crate) fn scale(&self, factor: f32) -> PathVertex<ScaledPixels> {
        PathVertex {
            xy_position: self.xy_position.scale(factor),
            st_position: self.st_position,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AtlasTextureKind, TileId, size};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(w), ScaledPixels(h)),
        }
    }

    fn mask() -> ContentMask<ScaledPixels> {
        ContentMask {
            bounds: rect(0., 0., 1000., 1000.),
            ..Default::default()
        }
    }

    fn quad(bounds: Bounds<ScaledPixels>) -> Quad {
        Quad {
            bounds,
            content_mask: mask(),
            ..Default::default()
        }
    }

    fn backdrop(bounds: Bounds<ScaledPixels>, blur_radius: f32) -> Backdrop {
        Backdrop {
            order: 0,
            blur_radius: ScaledPixels(blur_radius),
            bounds,
            content_mask: mask(),
            corner_radii: Corners::default(),
            opacity: 1.,
            saturation: 1.,
            dither: 1.,
        }
    }

    /// An icon that turns about its centre does so wherever it's moved to,
    /// at any size.
    #[test]
    fn a_turned_icon_keeps_its_centre_as_its_carried() {
        let at = |x: f32, y: f32| point(ScaledPixels(x), ScaledPixels(y));
        let centre = at(40., 60.);
        let turned = TransformationMatrix::unit()
            .translate(centre)
            .rotate(radians(1.2))
            .translate(at(-40., -60.));
        let put = |matrix: TransformationMatrix, p: Point<ScaledPixels>| {
            let [[a, b], [c, d]] = matrix.rotation_scale;
            let [x, y] = matrix.translation;
            (a * p.x.0 + b * p.y.0 + x, c * p.x.0 + d * p.y.0 + y)
        };
        for (factor, offset) in [(1., at(100., -30.)), (1.5, at(-20., 10.))] {
            let there = turned.carried(factor, offset);
            for from in [centre, at(50., 60.), at(33., 71.)] {
                let (x, y) = put(turned, from);
                let wanted = (x * factor + offset.x.0, y * factor + offset.y.0);
                let moved = at(from.x.0 * factor + offset.x.0, from.y.0 * factor + offset.y.0);
                let got = put(there, moved);
                assert!((got.0 - wanted.0).abs() < 0.001 && (got.1 - wanted.1).abs() < 0.001);
            }
        }
    }

    #[test]
    fn a_layers_sprites_are_drawn_once_for_each_texture() {
        let sprite = |x: f32, index: u32, tile: u32| PolychromeSprite {
            bounds: rect(x, 0., 10., 10.),
            content_mask: mask(),
            tile: AtlasTile {
                texture_id: AtlasTextureId {
                    index,
                    kind: AtlasTextureKind::Polychrome,
                },
                tile_id: TileId(tile),
                padding: 0,
                bounds: Bounds::default(),
            },
            order: 0,
            hdr_peak: 0.,
            grayscale: false,
            corner_radii: Corners::default(),
            opacity: 1.,
            angle: 0.,
            pad: 0,
        };
        let mut scene = Scene::default();
        for at in 0..6 {
            scene.insert_primitive(sprite(at as f32 * 20., at % 2, at));
        }
        scene.finish();
        let drawn = scene.batches().map(|batch| match batch {
            PrimitiveBatch::PolychromeSprites { sprites, .. } => {
                sprites.iter().map(|sprite| sprite.tile.tile_id.0).collect::<Vec<_>>()
            }
            _ => panic!("only sprites were put in"),
        });
        assert_eq!(drawn.collect::<Vec<_>>(), [[0, 2, 4], [1, 3, 5]]);
    }

    #[test]
    fn a_path_of_several_colours_says_which_is_whose() {
        let corner = |x: f32, y: f32| point(Pixels(x), Pixels(y));
        let square = |x: f32| [corner(x, 2.), corner(x + 5., 2.), corner(x + 5., 7.), corner(x, 7.)];
        let mut path = Path::new(corner(1., 2.));
        path.push_quad(square(1.));
        assert_eq!(path.fills().count(), 1);
        path.push_quad(square(3.));
        path.fill(crate::rgb(0xff0000));
        path.push_quad(square(9.));
        path.fill(crate::rgb(0x00ff00));
        let path = path.scale(2.);
        let fills: Vec<_> = path.fills().map(|(range, _)| range).collect();
        assert_eq!(fills, [0..12, 12..18]);
        assert_eq!(*path.bounds(), rect(2., 4., 26., 10.));
    }

    #[test]
    fn a_tint_leaves_one_level_of_noise() {
        assert_eq!(Backdrop::dither_under(0.), 1.);
        for alpha in [0.5, 0.58, 0.78] {
            let left = Backdrop::dither_under(alpha) * (1. - alpha);
            assert!((left - 1.).abs() < 0.001, "{left} at {alpha}");
        }
        // Nothing shows through a solid one.
        assert!(Backdrop::dither_under(1.).is_finite());
    }

    fn kinds(scene: &Scene) -> Vec<(&'static str, usize)> {
        scene
            .batches()
            .map(|batch| match batch {
                PrimitiveBatch::Quads(quads) => ("quads", quads.len()),
                PrimitiveBatch::Backdrops(backdrops) => ("backdrops", backdrops.len()),
                other => panic!("unexpected batch {other:?}"),
            })
            .collect()
    }

    #[test]
    fn backdrops_blur_only_what_was_painted_before_them() {
        let mut scene = Scene::default();
        // Art, two pills over it (backdrop then tint each), and a quad over
        // the first pill.
        scene.insert_primitive(quad(rect(0., 0., 400., 300.)));
        scene.insert_primitive(backdrop(rect(10., 10., 100., 30.), 8.));
        scene.insert_primitive(quad(rect(10., 10., 100., 30.)));
        scene.insert_primitive(backdrop(rect(200., 10., 100., 30.), 8.));
        scene.insert_primitive(quad(rect(200., 10., 100., 30.)));
        scene.insert_primitive(quad(rect(20., 15., 10., 10.)));
        scene.finish();

        // Both pills overlap only the art, so they share an order and one
        // batch, after the art and before both tints.
        assert_eq!(
            kinds(&scene),
            vec![("quads", 1), ("backdrops", 2), ("quads", 3)]
        );
    }

    #[test]
    fn backdrop_batches_split_by_blur_radius() {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(rect(0., 0., 400., 300.)));
        scene.insert_primitive(backdrop(rect(10., 10., 100., 30.), 8.));
        scene.insert_primitive(backdrop(rect(200., 10., 100., 30.), 8.));
        scene.insert_primitive(backdrop(rect(10., 100., 100., 30.), 20.));
        scene.finish();

        let batches: Vec<_> = scene
            .batches()
            .filter_map(|batch| match batch {
                PrimitiveBatch::Backdrops(backdrops) => Some(
                    backdrops
                        .iter()
                        .map(|b| b.blur_radius.0)
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .collect();
        assert_eq!(batches, vec![vec![8., 8.], vec![20.]]);
    }

    #[test]
    fn overlapping_clear_backdrops_stay_apart() {
        // Two untinted panes, one over the other: nothing between them, but
        // the second must blur the first.
        let mut scene = Scene::default();
        scene.insert_primitive(quad(rect(0., 0., 400., 300.)));
        scene.insert_primitive(backdrop(rect(10., 10., 200., 100.), 8.));
        scene.insert_primitive(backdrop(rect(50., 50., 50., 20.), 8.));
        scene.finish();

        assert_eq!(
            kinds(&scene),
            vec![("quads", 1), ("backdrops", 1), ("backdrops", 1)]
        );
    }

    #[test]
    fn backdrop_over_a_backdrop_blurs_it() {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(rect(0., 0., 400., 300.)));
        scene.insert_primitive(backdrop(rect(10., 10., 200., 100.), 8.));
        scene.insert_primitive(quad(rect(10., 10., 200., 100.)));
        scene.insert_primitive(backdrop(rect(50., 50., 50., 20.), 8.));
        scene.finish();

        assert_eq!(
            kinds(&scene),
            vec![
                ("quads", 1),
                ("backdrops", 1),
                ("quads", 1),
                ("backdrops", 1)
            ]
        );
    }

    /// Sorting into drawing order moves each item once, and says where.
    #[test]
    fn sorting_tracks_where_each_item_went() {
        let mut items = vec![(3, 'a'), (1, 'b'), (2, 'c'), (1, 'd'), (0, 'e')];
        let new_of_old = sort_tracking(&mut items, |item| item.0).unwrap();
        assert_eq!(items, [(0, 'e'), (1, 'b'), (1, 'd'), (2, 'c'), (3, 'a')]);
        assert_eq!(new_of_old, [4, 1, 3, 2, 0]);
        assert_eq!(sort_tracking(&mut items, |item| item.0), None);
    }

    /// A scene replayed from the last frame's, after that one was sorted
    /// into drawing order, paints the same primitives, each kept once.
    #[test]
    fn a_replayed_scene_paints_the_same_primitives() {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(rect(0., 0., 100., 100.)));
        scene.insert_primitive(quad(rect(50., 50., 100., 100.)));
        scene.insert_primitive(quad(rect(500., 500., 10., 10.)));
        scene.insert_primitive(backdrop(rect(0., 0., 20., 20.), 4.));
        scene.finish();
        let orders: Vec<_> = scene.quads.iter().map(|quad| quad.order).collect();
        assert!(orders.is_sorted(), "{orders:?}");

        let mut replayed = Scene::default();
        replayed.replay(0..scene.len(), &scene);
        replayed.finish();
        let bounds = |scene: &Scene| -> Vec<_> {
            scene
                .quads
                .iter()
                .map(|quad| (quad.order, quad.bounds))
                .collect()
        };
        assert_eq!(bounds(&replayed), bounds(&scene));
        assert_eq!(replayed.backdrops.len(), 1);
        assert_eq!(replayed.len(), scene.len());
        // Each operation names the quad it painted, wherever sorting put it.
        let named: Vec<_> = scene
            .paint_operations
            .iter()
            .filter_map(|operation| match operation {
                PaintOperation::Primitive(PrimitiveKind::Quad, index) => {
                    Some(scene.quads[*index as usize].bounds)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            named,
            [
                rect(0., 0., 100., 100.),
                rect(50., 50., 100., 100.),
                rect(500., 500., 10., 10.)
            ]
        );
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<ScaledPixels> {
        point(ScaledPixels(x), ScaledPixels(y))
    }

    #[test]
    fn a_zoom_scales_about_its_centre_and_composes() {
        let half = Zoom::about(at(100., 100.), 0.5);
        // The centre stays; a point 100 to its right comes halfway in.
        assert_eq!(half.point(at(100., 100.)), at(100., 100.));
        assert_eq!(half.point(at(200., 100.)), at(150., 100.));
        assert_eq!(half.length(ScaledPixels(10.)), ScaledPixels(5.));
        // Inside another zoom: this one first, then that.
        let double = Zoom::about(at(0., 0.), 2.);
        let both = half.then(double);
        assert_eq!(
            both.point(at(200., 100.)),
            double.point(half.point(at(200., 100.)))
        );
        assert_eq!(both.factor, 1.);
    }
}
