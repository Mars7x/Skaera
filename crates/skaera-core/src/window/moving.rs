//! What moves by itself, without the window being drawn again.
//!
//! Making a frame is mostly making its elements, laying them out and painting
//! them. That takes longer than a refresh of the display on a processor that
//! has slowed down to rest, as it has when someone right-clicks after
//! reading: the menu hitched. Most frames only take a motion a step further,
//! so what's in motion is kept as it was painted, and each frame puts it over
//! the last one's:
//!
//! - What floats over the window as it opens and closes (a menu, a dialog, a
//!   toast) is a picture, moved, scaled and faded
//!   ([`Window::paint_floating`]).
//! - Shapes that change where they are (a highlight fading, the focus ring, a
//!   caret, a bar filling) are painted afresh ([`Window::paint_moving`]).
//! - A video's frame is painted when there's another ([`Window::paint_live`]).
//! - A page that's scrolled is what was recorded of it, further on
//!   (`super::slide`).
//! - What [`crate::kept`] recorded of a page that slides goes on with either
//!   that's in it.
//!
//! Anything else that changes draws the window as ever, which paints what
//! moves again where it is by then.

use crate::{platform::SurfaceSource, render::scene::box_round};
use crate::render::scene::{PaintOperation, PolychromeSprite, Primitive, Scene, Zoom};
use crate::{
    App, Background, Bounds, BoxShadow, ContentMask, Corners, EntityId, PaintQuad, PaintSurface,
    Hsla, Path, Pixels, PlatformAtlas, Point, RenderImage, ScaledPixels, Window,
};
use std::cell::{Cell, RefCell};
use std::borrow::Cow;
use std::mem;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// How something floating is drawn now ([`Window::paint_floating`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Float {
    /// Its size, of its own.
    pub scale: f32,
    /// How opaque it is, 0 to 1.
    pub opacity: f32,
    /// How far from its place, which stays where it takes the pointer.
    pub offset: Point<Pixels>,
    /// Seen only inside this, which its offset and scale leave be: words in a
    /// box that changes its size.
    pub clip: Option<Bounds<Pixels>>,
    /// How round the corners of `clip` are.
    pub clip_corners: Pixels,
    /// And only inside this, which cuts straight: a page's edge.
    pub within: Option<Bounds<Pixels>>,
    /// Whether it's still on its way.
    pub moving: bool,
}

impl Float {
    /// In its place, whole, and staying there.
    pub const REST: Float = Float {
        scale: 1.,
        opacity: 1.,
        offset: Point {
            x: Pixels::ZERO,
            y: Pixels::ZERO,
        },
        clip: None,
        clip_corners: Pixels::ZERO,
        within: None,
        moving: false,
    };

    /// What `clip` and `within` let through.
    fn mask(&self) -> Option<ContentMask<Pixels>> {
        let corners = Corners::all(self.clip_corners);
        let clip = self.clip.map(|clip| ContentMask::rounded(clip, corners));
        let within = self.within.map(ContentMask::new);
        match (clip, within) {
            (Some(clip), Some(within)) => Some(clip.intersect(&within)),
            (clip, within) => clip.or(within),
        }
    }

    fn zoom(&self, centre: Point<ScaledPixels>, scale_factor: f32) -> Zoom {
        let mut zoom = Zoom::about(centre, self.scale);
        zoom.offset = zoom.offset + self.offset.scale(scale_factor);
        zoom
    }
}

/// How words and icons are painted now ([`Window::paint_inked`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Inked {
    /// The colour they're in.
    pub colour: Hsla,
    /// The colour they're in inside this instead, where it has an edge
    /// across them: something sliding over them.
    pub lit: Option<(ContentMask<Pixels>, Hsla)>,
    /// How far they're turned about their centre, in radians clockwise.
    pub turn: f32,
    /// Their size, of their own.
    pub scale: f32,
    /// How far from their place, which stays where it is.
    pub offset: Point<Pixels>,
    /// Whether any of it is still changing.
    pub moving: bool,
}

impl Inked {
    /// All in `colour`, in their place.
    pub fn new(colour: Hsla, moving: bool) -> Inked {
        Inked {
            colour,
            lit: None,
            turn: 0.,
            scale: 1.,
            offset: Point::default(),
            moving,
        }
    }

    /// Whether only their colour isn't as they were painted.
    fn in_place(&self) -> bool {
        *self == Inked::new(self.colour, self.moving)
    }
}

/// Something that moves by itself, as it was painted.
pub(crate) struct Moving {
    /// Its paint operations in the scene it's in, if they're there: one in
    /// something that floats is left out of that one's.
    pub(super) range: Range<usize>,
    pub(super) what: What,
    /// The scroll area it slides with, if that may.
    pub(super) slide: Option<usize>,
    /// How what it's in is drawn.
    zoom: Option<Zoom>,
    opacity: f32,
    /// What it's in clips it to this, wherever it is by then: a sheet on its
    /// way up isn't seen below the window's foot.
    pub(super) mask: ContentMask<ScaledPixels>,
    scale_factor: f32,
    atlas: Arc<dyn PlatformAtlas>,
}

pub(super) enum What {
    /// A picture of what floats, put where `now` says.
    Floats {
        picture: Picture,
        /// What it's scaled about.
        centre: Point<ScaledPixels>,
        now: Rc<dyn Fn() -> Float>,
        view: EntityId,
        retained: bool,
    },
    /// Shapes painted afresh.
    Shapes(Rc<dyn Fn(&mut Shapes) -> bool>),
    /// Shapes painted afresh when the app says ([`Window::live_on`]).
    Live(Live),
    /// Shapes painted afresh as the area with this offset is scrolled too.
    Follows(Rc<RefCell<Point<Pixels>>>, Rc<dyn Fn(&mut Shapes) -> bool>),
    /// What was painted aside, this much further on: what [`crate::kept`]
    /// recorded, or what a scroll area slides.
    Kept(Picture, Point<ScaledPixels>),
    /// Words and icons, painted in `base`, that are as `now` says.
    Inked {
        picture: Picture,
        base: Hsla,
        /// What they're turned and scaled about.
        centre: Point<ScaledPixels>,
        now: Rc<dyn Fn() -> Inked>,
    },
}

pub(super) struct Live {
    paint: Rc<dyn Fn(&mut Shapes)>,
    /// Whether the app has said since it was last painted.
    changed: Cell<bool>,
    /// What it painted, for when it's only moved: a page scrolled.
    kept: RefCell<Option<Scene>>,
}

/// What was painted, and what in it moves by itself.
#[derive(Clone, Default)]
pub(crate) struct Picture {
    pub(crate) scene: Rc<Scene>,
    pub(crate) moving: Rc<Vec<Moving>>,
}

impl Picture {
    /// Paints it `by` further on, clipped to `mask`: what's still in it as it
    /// lies there, without finding out again what's over what. Whether
    /// anything in it is still moving.
    fn paint_moved(
        &self,
        scene: &mut Scene,
        by: Point<ScaledPixels>,
        mask: &ContentMask<ScaledPixels>,
    ) -> bool {
        let zoom = Zoom {
            factor: 1.,
            offset: by,
        };
        let (mut still_moving, mut at) = (false, 0);
        for inner in self.moving.iter() {
            let start = inner.range.start.max(at);
            scene.paint_moved(&self.scene, at..start, by, mask, self.scene.depth());
            still_moving |= inner.paint(scene, Some((zoom, mask)), 1.);
            at = inner.range.end.max(at);
        }
        scene.paint_moved(&self.scene, at..self.scene.len(), by, mask, self.scene.depth());
        still_moving
    }

    /// Paints it, drawn by `zoom`, `opacity` and clipped to `mask`. Whether
    /// anything in it is still moving.
    fn paint(
        &self,
        scene: &mut Scene,
        zoom: Zoom,
        mask: &ContentMask<ScaledPixels>,
        opacity: f32,
    ) -> bool {
        if zoom.factor == 1. && opacity == 1. {
            return self.paint_moved(scene, zoom.offset, mask);
        }
        let mut still_moving = false;
        let mut inner = self.moving.iter().peekable();
        let mut at = 0;
        loop {
            while let Some(inner) = inner.next_if(|inner| inner.range.start <= at) {
                still_moving |= inner.paint(scene, Some((zoom, mask)), opacity);
                at = at.max(inner.range.end);
            }
            match self.scene.paint_operations.get(at) {
                Some(PaintOperation::Primitive(kind, index)) => {
                    let mut primitive = self.scene.primitive(*kind, *index);
                    primitive.zoom(zoom);
                    primitive.clip(mask);
                    primitive.fade(opacity);
                    scene.insert_primitive(primitive);
                }
                Some(PaintOperation::StartLayer(bounds)) => scene.push_layer(zoom.bounds(*bounds)),
                Some(PaintOperation::EndLayer) => scene.pop_layer(),
                None => return still_moving,
            }
            at += 1;
        }
    }
}

impl Moving {
    /// Whether it, or something in it, is painted when the app says.
    fn is_live(&self) -> bool {
        match &self.what {
            What::Live(_) => true,
            What::Shapes(_) | What::Follows(..) => false,
            What::Floats { picture, .. }
            | What::Kept(picture, _)
            | What::Inked { picture, .. } => {
                picture.moving.iter().any(Moving::is_live)
            }
        }
    }

    /// Has it, or what's in it, painted again when the app says.
    fn live_changed(&self) {
        match &self.what {
            What::Live(live) => live.changed.set(true),
            What::Shapes(_) | What::Follows(..) => {}
            What::Floats { picture, .. }
            | What::Kept(picture, _)
            | What::Inked { picture, .. } => {
                picture.moving.iter().for_each(Moving::live_changed)
            }
        }
    }

    /// Paints what's live from what it painted last, if it's the same but for
    /// where it is.
    fn paint_unchanged(
        &self,
        live: &Live,
        scene: &mut Scene,
        zoom: Option<Zoom>,
        mask: &ContentMask<ScaledPixels>,
        opacity: f32,
    ) -> bool {
        let by = zoom.map_or(Point::default(), |zoom| zoom.offset);
        let moved = zoom.is_none_or(|zoom| zoom.factor == 1.) && self.zoom.is_none();
        if live.changed.get() || !moved || opacity != 1. {
            live.kept.take();
            return false;
        }
        let mut kept = live.kept.borrow_mut();
        let kept = kept.get_or_insert_with(|| {
            let mut own = Scene::default();
            let mut shapes = Shapes {
                scene: &mut own,
                snaps: true,
                zoom: None,
                mask: self.mask.clone(),
                opacity: 1.,
                scale_factor: self.scale_factor,
                atlas: &*self.atlas,
                goes_on: false,
            };
            (live.paint)(&mut shapes);
            live.changed.set(shapes.goes_on);
            own
        });
        scene.paint_moved(kept, 0..kept.len(), by, mask, kept.depth());
        true
    }

    /// Paints it into `scene` as it is now, inside what's drawn by `outer`
    /// (its zoom and what clips it) and `opacity`. Whether it, or anything in
    /// it, is still moving.
    fn paint(
        &self,
        scene: &mut Scene,
        outer: Option<(Zoom, &ContentMask<ScaledPixels>)>,
        opacity: f32,
    ) -> bool {
        let opacity = opacity * self.opacity;
        let mask = match outer {
            Some((outer, mask)) => outer.mask(&self.mask).intersect(mask),
            None => self.mask.clone(),
        };
        let within = |zoom: Zoom| outer.map_or(zoom, |(outer, _)| zoom.then(outer));
        match &self.what {
            What::Floats {
                picture,
                centre,
                now,
                ..
            } => {
                let now = now();
                let opacity = opacity * now.opacity;
                // Faded out whole, it would only cost the GPU its time: a page
                // that waits, unseen, under the one still fading.
                if opacity <= 0. {
                    return now.moving;
                }
                let zoom = within(now.zoom(*centre, self.scale_factor));
                let mask = match now.mask() {
                    Some(clip) => {
                        let clip = clip.scale(self.scale_factor);
                        let clip = outer.map_or(clip.clone(), |(outer, _)| outer.mask(&clip));
                        clip.intersect(&mask)
                    }
                    None => mask,
                };
                picture.paint(scene, zoom, &mask, opacity) | now.moving
            }
            What::Kept(picture, by) => {
                if outer.is_none() && opacity == 1. {
                    return picture.paint_moved(scene, *by, &mask);
                }
                let zoom = Zoom {
                    factor: 1.,
                    offset: *by,
                };
                picture.paint(scene, within(zoom), &mask, opacity)
            }
            What::Inked {
                picture,
                base,
                centre,
                now,
            } => {
                let now = now();
                let mut zoom = Zoom::about(*centre, now.scale);
                zoom.offset = zoom.offset + now.offset.scale(self.scale_factor);
                let zoom = within(zoom);
                let centre = zoom.point(*centre);
                let mut paint = |mask: &ContentMask<ScaledPixels>, colour| {
                    let from = scene.inked();
                    let moving = picture.paint(scene, zoom, mask, opacity);
                    scene.ink(from, *base, colour);
                    scene.turn(from, now.turn, centre);
                    moving
                };
                let mut still_moving = paint(&mask, now.colour);
                if let Some((lit, colour)) = &now.lit {
                    let lit = lit.scale(self.scale_factor);
                    let lit = outer.map_or(lit.clone(), |(outer, _)| outer.mask(&lit));
                    still_moving |= paint(&lit.intersect(&mask), *colour);
                }
                still_moving | now.moving
            }
            What::Shapes(_) | What::Live(_) | What::Follows(..) => {
                let zoom = match self.zoom {
                    Some(zoom) => Some(within(zoom)),
                    None => outer.map(|(outer, _)| outer),
                };
                if let What::Live(live) = &self.what
                    && self.paint_unchanged(live, scene, zoom, &mask, opacity)
                {
                    return live.changed.get();
                }
                let mut shapes = Shapes {
                    scene,
                    // Zoomed as it's painted, it's mid-animation; one that's
                    // in a picture was painted at rest, as that was.
                    snaps: self.zoom.is_none(),
                    zoom,
                    mask,
                    opacity,
                    scale_factor: self.scale_factor,
                    atlas: &*self.atlas,
                    goes_on: false,
                };
                match &self.what {
                    What::Shapes(paint) | What::Follows(_, paint) => paint(&mut shapes),
                    What::Live(live) => {
                        (live.paint)(&mut shapes);
                        live.changed.set(shapes.goes_on);
                        shapes.goes_on
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

/// Where [`Window::paint_moving`] paints its shapes.
pub struct Shapes<'a> {
    scene: &'a mut Scene,
    snaps: bool,
    zoom: Option<Zoom>,
    mask: ContentMask<ScaledPixels>,
    opacity: f32,
    scale_factor: f32,
    atlas: &'a dyn PlatformAtlas,
    /// Whether it goes on with the next frame ([`Shapes::go_on`]).
    goes_on: bool,
}

impl Shapes<'_> {
    /// Has what [`Window::paint_live`] paints painted again for the next
    /// frame too, while it moves by itself.
    pub fn go_on(&mut self) {
        self.goes_on = true;
    }

    /// As [`Window::paint_quad`].
    pub fn paint_quad(&mut self, quad: PaintQuad) {
        let mask = self.mask.clone();
        self.paint_masked(quad, mask);
    }

    /// As [`Window::paint_quad`], clipped to `mask` too.
    pub fn paint_quad_in(&mut self, mask: &ContentMask<Pixels>, quad: PaintQuad) {
        let mask = mask.scale(self.scale_factor);
        let mask = self.zoom.map_or(mask.clone(), |zoom| zoom.mask(&mask));
        self.paint_masked(quad, mask.intersect(&self.mask));
    }

    fn paint_masked(&mut self, quad: PaintQuad, mask: ContentMask<ScaledPixels>) {
        let quad = quad.scaled(self.scale_factor, self.snaps, self.opacity);
        self.insert(Primitive::Quad(quad), mask);
    }

    /// Blur behind a moving shape, following its current bounds and corners.
    /// A saturation of one preserves all the colour under the tint.
    pub fn paint_backdrop_blur(
        &mut self,
        bounds: Bounds<Pixels>,
        corners: Corners<Pixels>,
        radius: Pixels,
        tint: f32,
        saturation: f32,
    ) {
        if radius <= crate::px(0.) {
            return;
        }
        let backdrop = crate::Backdrop {
            order: 0,
            bounds: bounds.scale(self.scale_factor),
            content_mask: self.mask.clone(),
            corner_radii: corners.scale(self.scale_factor),
            blur_radius: radius.scale(self.scale_factor),
            opacity: self.opacity,
            dither: crate::Backdrop::dither_under(tint * self.opacity),
            saturation: saturation.clamp(0., 1.),
        };
        self.insert(Primitive::Backdrop(backdrop), self.mask.clone());
    }

    /// As [`Window::paint_shadows`].
    pub fn paint_shadows(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shadows: &[BoxShadow],
    ) {
        for shadow in shadows {
            let (scale, snaps, opacity) = (self.scale_factor, self.snaps, self.opacity);
            let shadow = shadow.scaled(bounds, corner_radii, scale, snaps, opacity);
            self.insert(Primitive::Shadow(shadow), self.mask.clone());
        }
    }

    /// As [`Window::paint_path`].
    pub fn paint_path(&mut self, mut path: Path<Pixels>, color: impl Into<Background>) {
        path.color = color.into().opacity(self.opacity);
        self.insert(path.scale(self.scale_factor).into(), self.mask.clone());
    }

    /// Paints a path in the colours it was given ([`Path::fill`]).
    pub fn paint_filled_path(&mut self, mut path: Path<Pixels>) {
        path.fade(self.opacity);
        self.insert(path.scale(self.scale_factor).into(), self.mask.clone());
    }

    /// As [`Window::paint_image`], for a picture of one frame that isn't HDR.
    pub fn paint_image(&mut self, bounds: Bounds<Pixels>, picture: &RenderImage) {
        let picture_bytes = || Cow::Borrowed(picture.as_bytes(0).unwrap_or_default());
        let tile = self.atlas.get_or_insert_with(&picture.key(), &mut || {
            Ok(Some((picture.size(0), picture_bytes())))
        });
        let Ok(Some(tile)) = tile else {
            return;
        };
        let sprite = PolychromeSprite {
            order: 0,
            hdr_peak: 0.,
            grayscale: false,
            bounds: bounds.scale(self.scale_factor),
            content_mask: self.mask.clone(),
            corner_radii: Corners::default(),
            tile,
            opacity: self.opacity,
            angle: 0.,
            pad: 0,
        };
        self.insert(Primitive::PolychromeSprite(sprite), self.mask.clone());
    }

    /// Lets go of a picture that won't be painted again
    /// ([`Window::drop_image`]).
    pub fn drop_image(&mut self, picture: &RenderImage) {
        self.atlas.remove(&picture.key());
    }

    /// A decoded video frame ([`crate::VideoFrame`]), stretched to fill
    /// `bounds`, without copying it. An HDR one is drawn as an HDR picture is.
    pub fn paint_video(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        frame: crate::VideoFrame,
    ) {
        let surface = PaintSurface {
            order: 0,
            bounds: box_round(bounds.scale(self.scale_factor), frame.angle),
            content_mask: self.mask.clone(),
            source: SurfaceSource::Video(frame),
            corner_radii: corner_radii.scale(self.scale_factor),
            opacity: self.opacity,
            grayscale: false,
            opaque: true,
            presentation: None,
        };
        self.insert(surface.into(), self.mask.clone());
    }

    /// Another process's GPU frame, stretched to fill `bounds`, without
    /// copying it: as [`Window::paint_dma_buf`], or for one that's `opaque`
    /// as [`Window::paint_opaque_dma_buf`].
    pub fn paint_dma_buf(
        &mut self,
        bounds: Bounds<Pixels>,
        frame: crate::DmaBufFrame,
        opaque: bool,
    ) {
        self.paint_buffer(bounds, frame, opaque, None);
    }

    /// As [Self::paint_dma_buf] for an opaque frame which can also be sent
    /// straight to the display. While a stronger reference to `lease` exists
    /// the producer must keep the buffer immutable, even after the next draw.
    pub fn paint_presentable_dma_buf(
        &mut self,
        bounds: Bounds<Pixels>,
        frame: crate::DmaBufFrame,
        lease: std::sync::Weak<dyn Send + Sync>,
    ) {
        self.paint_buffer(bounds, frame, true, Some(lease));
    }

    fn paint_buffer(
        &mut self,
        bounds: Bounds<Pixels>,
        frame: crate::DmaBufFrame,
        opaque: bool,
        presentation: Option<std::sync::Weak<dyn Send + Sync>>,
    ) {
        let surface = PaintSurface {
            order: 0,
            bounds: bounds.scale(self.scale_factor),
            content_mask: self.mask.clone(),
            source: SurfaceSource::DmaBuf(frame),
            corner_radii: Corners::default(),
            opacity: self.opacity,
            grayscale: false,
            opaque,
            presentation,
        };
        self.insert(surface.into(), self.mask.clone());
    }

    /// `primitive`, clipped by nothing until it's where it's drawn.
    fn insert(&mut self, mut primitive: Primitive, mask: ContentMask<ScaledPixels>) {
        if let Some(zoom) = self.zoom {
            primitive.zoom(zoom);
        }
        primitive.set_mask(mask);
        self.scene.insert_primitive(primitive);
    }
}

impl Window {
    /// Paints what `f` does moved, scaled about `centre` and faded as `now` says,
    /// for something floating over the window as it opens or closes. While
    /// `now` says it's moving, the frames it needs come by themselves, and
    /// draw nothing else again: it's called for each. Once it has arrived its
    /// view is drawn again, to leave it at rest.
    ///
    /// This method should only be called as part of the paint phase of
    /// element drawing.
    pub fn paint_floating(
        &mut self,
        centre: Point<Pixels>,
        now: Rc<dyn Fn() -> Float>,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App),
    ) {
        self.paint_float(centre, now, false, cx, f)
    }

    /// Keep a stationary part in a page snapshot so it can move independently
    /// when the page leaves. This does not itself schedule another frame.
    pub fn paint_on_departure(
        &mut self,
        centre: Point<Pixels>,
        now: Rc<dyn Fn() -> Float>,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App),
    ) {
        self.paint_float(centre, now, true, cx, f)
    }

    fn paint_float(
        &mut self,
        centre: Point<Pixels>,
        now: Rc<dyn Fn() -> Float>,
        retained: bool,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App),
    ) {
        let float = now();
        // One in something scaled, or recorded, is a part of that.
        if (!retained && !float.moving) || self.element_zoom.is_some() || self.scenes_aside > 0 {
            if float.moving {
                self.request_animation_frame();
            }
            let scale_factor = self.scale_factor();
            let zoom = float.zoom(centre.scale(scale_factor), scale_factor);
            let still = (float.scale, float.offset) == (1., Point::default());
            let seen = match float.mask() {
                Some(mask) => mask.intersect(&self.content_mask()),
                None => self.content_mask(),
            };
            // What clips it stays where it is as this is moved.
            let seen = match still || float.scale <= 0. {
                true => seen,
                false => zoom.undone(&seen.scale(scale_factor)).scale_back(scale_factor),
            };
            return self.masked_by(seen, |window| {
                window.with_element_opacity(Some(float.opacity), |window| {
                    match still {
                        true => f(window, cx),
                        false => window.zoomed(zoom, |window| f(window, cx)),
                    }
                })
            });
        }
        let opacity = mem::replace(&mut self.element_opacity, 1.);
        // All of it: what's out of sight in its place may be seen on its way.
        let picture = self.painted_aside(|window| {
            window.masked_by(ContentMask::everywhere(), |window| f(window, cx))
        });
        self.element_opacity = opacity;
        let what = What::Floats {
            picture,
            centre: centre.scale(self.scale_factor()),
            now,
            retained,
            view: self.current_view(),
        };
        self.paint_moving_thing(what);
    }

    /// Paints what `f` does, its words and icons that are in `base` in the
    /// colour `now` says instead. While `now` says it's still changing, the
    /// frames it needs come by themselves, and draw nothing else again.
    ///
    /// This method should only be called as part of the paint phase of
    /// element drawing.
    pub fn paint_coloured(
        &mut self,
        base: Hsla,
        now: Rc<dyn Fn() -> (Hsla, bool)>,
        f: impl FnOnce(&mut Window),
    ) {
        let now = move || {
            let (colour, moving) = now();
            Inked::new(colour, moving)
        };
        self.paint_inked(Point::default(), base, Rc::new(now), f);
    }

    /// As [`Self::paint_coloured`], for words and icons that `now` can also
    /// light in part, and turn, scale and move about `centre`.
    pub fn paint_inked(
        &mut self,
        centre: Point<Pixels>,
        base: Hsla,
        now: Rc<dyn Fn() -> Inked>,
        f: impl FnOnce(&mut Window),
    ) {
        let first = now();
        if !first.moving && first.in_place() {
            let from = self.next_frame.scene.inked();
            f(self);
            return self.next_frame.scene.ink(from, base, first.colour);
        }
        let opacity = mem::replace(&mut self.element_opacity, 1.);
        let picture = self.painted_aside(f);
        self.element_opacity = opacity;
        self.paint_moving_thing(What::Inked {
            picture,
            base,
            centre: centre.scale(self.scale_factor()),
            now,
        });
    }

    /// Paints shapes that change by themselves for a while: a highlight
    /// fading, a caret, a bar filling. `paint` says whether they still are:
    /// while so it's called again for each frame, and nothing else is drawn
    /// again. Once they're not, they stay as last painted until the window is
    /// next drawn. Whether they're moving now.
    ///
    /// `paint` can follow the clock and what it shares, but nothing that only
    /// drawing the window finds out. This method should only be called as part
    /// of the paint phase of element drawing.
    pub fn paint_moving(&mut self, paint: impl Fn(&mut Shapes) -> bool + 'static) -> bool {
        self.invalidator.debug_assert_paint();
        self.paint_moving_thing(What::Shapes(Rc::new(paint)))
    }

    /// Paints shapes that change when the app says, as a video does each time
    /// a frame of it is due: `paint` is called again after each
    /// [`Window::live_on`] and [`Shapes::go_on`], and nothing else is drawn
    /// again. As with
    /// [`Self::paint_moving`], it follows only what it shares with the app.
    pub fn paint_live(&mut self, paint: impl Fn(&mut Shapes) + 'static) {
        self.invalidator.debug_assert_paint();
        self.paint_moving_thing(What::Live(Live {
            paint: Rc::new(paint),
            changed: Cell::new(true),
            kept: RefCell::default(),
        }));
    }

    /// There's something new for what [`Self::paint_live`] painted: it's
    /// painted again for the display's next frame.
    pub fn live_on(&mut self) {
        if self.rendered_frame.moving.iter().any(Moving::is_live) {
            self.rendered_frame.moving.iter().for_each(Moving::live_changed);
            self.ask_to_move();
        }
    }

    /// Paints `picture`, `by` further on, and goes on with what moves in it.
    pub(crate) fn paint_kept(
        &mut self,
        picture: &Picture,
        by: Point<ScaledPixels>,
        slide: Option<usize>,
    ) {
        self.slides_with = slide;
        self.paint_moving_thing(What::Kept(picture.clone(), by));
        self.slides_with = None;
    }

    /// What `f` paints, in a scene of its own.
    pub(crate) fn painted_aside(&mut self, f: impl FnOnce(&mut Window)) -> Picture {
        let scene = mem::take(&mut self.next_frame.scene);
        let moving = mem::take(&mut self.next_frame.moving);
        self.pictures_open += 1;
        f(self);
        self.pictures_open -= 1;
        Picture {
            scene: Rc::new(mem::replace(&mut self.next_frame.scene, scene)),
            moving: Rc::new(mem::replace(&mut self.next_frame.moving, moving)),
        }
    }

    /// Paints `picture`, which was painted whole, `by` further on and as faded as what
    /// it's now in.
    pub(super) fn paint_whole(&mut self, picture: &Picture, by: Point<ScaledPixels>) {
        let opacity = self.element_opacity();
        self.paint_thing(What::Kept(picture.clone(), by), opacity);
    }

    pub(super) fn paint_moving_thing(&mut self, what: What) -> bool {
        let opacity = match what {
            // A recording was painted as faded as it is.
            What::Kept(..) => 1.,
            _ => self.element_opacity(),
        };
        self.paint_thing(what, opacity)
    }

    fn paint_thing(&mut self, what: What, opacity: f32) -> bool {
        let shapes = matches!(what, What::Shapes(_) | What::Live(_) | What::Follows(..));
        let start = self.next_frame.scene.len();
        let mut thing = Moving {
            range: start..start,
            slide: self.slides_with,
            zoom: self.element_zoom,
            opacity,
            what,
            mask: self.content_mask().scale(self.scale_factor()),
            scale_factor: self.scale_factor(),
            atlas: self.sprite_atlas.clone(),
        };
        // Inside another it's painted with that one, once that's painted.
        let inside = self.pictures_open > 0;
        let moving = if inside && !shapes {
            true
        } else {
            thing.paint(&mut self.next_frame.scene, None, 1.)
        };
        thing.range.end = self.next_frame.scene.len();
        let follows = match &thing.what {
            What::Follows(offset, _) => !inside && self.slides(offset),
            _ => thing.slide.is_some(),
        };
        if moving || follows || thing.is_live() || matches!(thing.what, What::Floats { retained: true, .. }) {
            self.next_frame.moving.push(thing);
        }
        if moving && !inside {
            self.ask_to_move();
        }
        moving
    }

    pub(super) fn ask_to_move(&mut self) {
        if !mem::replace(&mut self.move_asked, true) {
            self.on_next_frame(|window, cx| {
                window.move_asked = false;
                window.move_on(cx);
            });
        }
    }

    /// The last frame again, with what moves by itself where it is now.
    pub(crate) fn move_on(&mut self, cx: &mut App) {
        // The window's about to be drawn.
        if self.invalidator.is_dirty() || self.rendered_frame.moving.is_empty() {
            if self.asked_to_slide() {
                self.draw_slides(cx);
            }
            return;
        }
        let mut all = mem::take(&mut self.rendered_frame.moving);
        if self.asked_to_slide() && !self.slide_on(&mut all, cx) {
            self.rendered_frame.moving = all;
            return self.draw_slides(cx);
        }
        let last = mem::take(&mut self.rendered_frame.scene);
        let mut scene = Scene::default();
        let mut done = 0;
        let mut moved = super::shown::Moved::default();
        let mut still_moving = self.asked_to_slide();
        for mut thing in all {
            scene.replay(done..thing.range.start, &last);
            done = thing.range.end;
            let start = scene.len();
            let moving = thing.paint(&mut scene, None, 1.);
            thing.range = start..scene.len();
            still_moving |= moving;
            if let What::Floats { view, retained: false, .. } = thing.what
                && !moving
            {
                cx.notify(view);
            } else if moving
                || thing.is_live()
                || thing.slide.is_some()
                || matches!(thing.what, What::Follows(..) | What::Floats { retained: true, .. })
            {
                self.rendered_frame.moving.push(thing);
            }
            moved.push(done, scene.len(), self.rendered_frame.moving.len());
        }
        for noted in &mut self.rendered_frame.shown {
            noted.moved(&moved);
        }
        for place in &mut self.rendered_frame.staying {
            place.moved(&moved);
        }
        for (_, place) in &mut self.rendered_frame.loose {
            place.moved(&moved);
        }
        scene.replay(done..last.len(), &last);
        scene.finish();
        self.rendered_frame.scene = scene;
        self.rendered_frame.moved = true;
        self.needs_present.set(true);
        if still_moving {
            self.ask_to_move();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        self as skaera, Context, Hsla, IntoElement, ParentElement as _, Render, ScaledPixels,
        Styled as _, TestAppContext, canvas, div, fill, point, px, rgb, size,
    };
    use std::cell::Cell;

    /// A page, and over it a square that grows, with another in it that
    /// grows too.
    struct Page {
        drawn: usize,
        at: Rc<Cell<Float>>,
        within: Rc<Cell<Float>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let (at, within) = (self.at.clone(), self.within.clone());
            div().size_full().bg(rgb(0x111111)).child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| {
                        let square = |by: f32| crate::Bounds {
                            origin: point(px(0.), px(0.)),
                            size: size(px(by), px(by)),
                        };
                        let now = Rc::new(move || at.get());
                        window.paint_floating(Point::default(), now, cx, |window, cx| {
                            window.paint_quad(fill(square(100.), rgb(0xff0000)));
                            let now = Rc::new(move || within.get());
                            window.paint_floating(Point::default(), now, cx, |window, _| {
                                window.paint_quad(fill(square(50.), rgb(0x00ff00)));
                            });
                        });
                        window.paint_quad(fill(square(10.), rgb(0x0000ff)));
                    },
                )
                .size_full(),
            )
        }
    }

    const REST: Float = Float::REST;

    fn half(moving: bool) -> Float {
        Float {
            scale: 0.5,
            opacity: 0.5,
            moving,
            ..REST
        }
    }

    /// Each fill over the page: how wide it is, and how opaque.
    fn seen(window: &Window) -> Vec<(ScaledPixels, f32)> {
        let fills = window.rendered_scene().fills().skip(1);
        fills
            .map(|(bounds, colour): (_, Hsla)| (bounds.size.width / window.scale_factor(), colour.a))
            .collect()
    }

    /// A square as wide as it's told, painted when the app says.
    struct Live {
        drawn: usize,
        painted: Rc<Cell<usize>>,
        wide: Rc<Cell<f32>>,
    }

    impl Render for Live {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let (painted, wide) = (self.painted.clone(), self.wide.clone());
            div().size_full().bg(rgb(0x111111)).child(canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.paint_live(move |shapes| {
                        painted.set(painted.get() + 1);
                        let square = crate::Bounds {
                            origin: point(px(0.), px(0.)),
                            size: size(px(wide.get()), px(wide.get())),
                        };
                        shapes.paint_quad(fill(square, rgb(0xff0000)));
                    });
                },
            ))
        }
    }

    /// It's painted for each thing new, and for no other frame.
    #[skaera::test]
    fn what_is_live_is_painted_only_when_the_app_says(cx: &mut TestAppContext) {
        let (painted, wide) = (Rc::<Cell<usize>>::default(), Rc::new(Cell::new(20.)));
        let page = Live {
            drawn: 0,
            painted: painted.clone(),
            wide: wide.clone(),
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let drawn = page.update(cx, |page, _| page.drawn);
        let before = painted.get();
        cx.update(|window, cx| window.run_next_frame(cx));
        assert_eq!(painted.get(), before, "nothing's new");
        for by in 1..=3 {
            wide.set(20. + by as f32);
            // Said twice before the display's next frame, it's painted once.
            cx.update(|window, _| {
                window.live_on();
                window.live_on();
            });
            cx.update(|window, cx| window.run_next_frame(cx));
            assert_eq!(painted.get(), before + by);
            let seen = cx.update(|window, _| seen(window));
            assert_eq!(seen, [(ScaledPixels(wide.get()), 1.)]);
        }
        assert_eq!(page.update(cx, |page, _| page.drawn), drawn);
    }

    /// A line in the page's colour, and one in its own, both given another.
    struct Words {
        drawn: usize,
        now: Rc<Cell<(Hsla, bool)>>,
    }

    impl Render for Words {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let now = self.now.clone();
            div().size_full().child(canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let base = Hsla::from(rgb(0x808080));
                    window.paint_coloured(base, Rc::new(move || now.get()), |window| {
                        for colour in [base, base.opacity(0.5), rgb(0xff0000).into()] {
                            let line = crate::UnderlineStyle {
                                thickness: px(1.),
                                color: Some(colour),
                                wavy: false,
                            };
                            window.paint_underline(Point::default(), px(20.), &line);
                        }
                    });
                },
            ))
        }
    }

    /// What's in the colour it's given changes with it, as faint as it was
    /// beside it; what has its own keeps that. Nothing is drawn again.
    #[skaera::test]
    fn words_change_colour_without_the_window_being_drawn(cx: &mut TestAppContext) {
        let [white, green, red]: [Hsla; 3] = [0xffffff, 0x00ff00, 0xff0000].map(|c| rgb(c).into());
        let now = Rc::new(Cell::new((white, true)));
        let page = Words {
            drawn: 0,
            now: now.clone(),
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let drawn = page.update(cx, |page, _| page.drawn);
        let lines = |cx: &mut skaera::VisualTestContext| {
            cx.update(|window, _| {
                let lines = window.rendered_scene().underlines().iter();
                lines.map(|line| line.color).collect::<Vec<_>>()
            })
        };
        assert_eq!(lines(cx), [white, white.opacity(0.5), red]);
        // The last colour of its change stays.
        now.set((green, false));
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!(lines(cx), [green, green.opacity(0.5), red]);
        assert_eq!(page.update(cx, |page, _| page.drawn), drawn);
        // Drawn while it isn't changing, it's the same.
        page.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(lines(cx), [green, green.opacity(0.5), red]);
    }

    /// A line that something slides over is lit as far as that has got, and
    /// it's moved with nothing drawn again.
    #[skaera::test]
    fn words_are_lit_only_where_something_covers_them(cx: &mut TestAppContext) {
        struct Line(Rc<RefCell<Inked>>, Rc<Cell<usize>>);
        impl Render for Line {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.1.set(self.1.get() + 1);
                let now = self.0.clone();
                div().size_full().child(canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let base = Hsla::from(rgb(0x808080));
                        let now = Rc::new(move || now.borrow().clone());
                        window.paint_inked(Point::default(), base, now, |window| {
                            let line = crate::UnderlineStyle {
                                thickness: px(1.),
                                color: Some(base),
                                wavy: false,
                            };
                            window.paint_underline(Point::default(), px(20.), &line);
                        });
                    },
                ))
            }
        }
        let [grey, white]: [Hsla; 2] = [0x808080, 0xffffff].map(|c| rgb(c).into());
        let over = |wide: f32| {
            let bounds = Bounds::new(Point::default(), size(px(wide), px(10.)));
            Some((ContentMask::new(bounds), white))
        };
        let now = Rc::new(RefCell::new(Inked {
            lit: over(5.),
            ..Inked::new(grey, true)
        }));
        let drawn = Rc::new(Cell::new(0));
        let page = Line(now.clone(), drawn.clone());
        let (_, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let before = drawn.get();
        let lines = |cx: &mut skaera::VisualTestContext| {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                let lines = window.rendered_scene().underlines().iter();
                lines
                    .map(|line| {
                        let shown = line.bounds.intersect(&line.content_mask.bounds);
                        (line.color, shown.origin.x.0 / scale, shown.size.width.0 / scale)
                    })
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(lines(cx), [(grey, 0., 20.), (white, 0., 5.)]);
        *now.borrow_mut() = Inked {
            lit: over(12.),
            offset: point(px(3.), px(0.)),
            ..Inked::new(grey, false)
        };
        cx.update(|window, cx| window.move_on(cx));
        // What covers it stays where it is as the line moves.
        assert_eq!(lines(cx), [(grey, 3., 20.), (white, 3., 9.)]);
        assert_eq!(drawn.get(), before);
    }

    #[skaera::test]
    fn what_has_faded_out_is_not_drawn_until_it_shows_again(cx: &mut TestAppContext) {
        let gone = Float {
            opacity: 0.,
            moving: true,
            ..REST
        };
        let (at, within) = (Rc::new(Cell::new(gone)), Rc::new(Cell::new(REST)));
        let page = Page {
            drawn: 0,
            at: at.clone(),
            within,
        };
        let (_, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let widths = |cx: &mut skaera::VisualTestContext| cx.update(|window, _| seen(window));
        let whole = |wide: f32| (ScaledPixels(wide), 1.);
        assert_eq!(widths(cx), [whole(10.)]);
        // The frames go on, for it to come back in one of them.
        cx.update(|window, _| assert!(!window.rendered_frame.moving.is_empty()));
        at.set(Float {
            moving: true,
            ..REST
        });
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!(widths(cx), [whole(100.), whole(50.), whole(10.)]);
    }

    #[skaera::test]
    fn what_floats_moves_without_the_window_being_drawn(cx: &mut TestAppContext) {
        let (at, within) = (Rc::new(Cell::new(half(true))), Rc::new(Cell::new(REST)));
        let page = Page {
            drawn: 0,
            at: at.clone(),
            within: within.clone(),
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let drawn = page.update(cx, |page, _| page.drawn);
        let widths = |cx: &mut skaera::VisualTestContext| cx.update(|window, _| seen(window));
        let of = |all: &[(f32, f32)]| -> Vec<_> {
            all.iter().map(|(w, a)| (ScaledPixels(*w), *a)).collect()
        };
        assert_eq!(widths(cx), of(&[(50., 0.5), (25., 0.5), (10., 1.)]));
        // Further on, it's there without the page having been drawn...
        let further = Float {
            scale: 0.8,
            moving: true,
            ..REST
        };
        at.set(further);
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!(widths(cx), of(&[(80., 1.), (40., 1.), (10., 1.)]));
        assert_eq!(page.update(cx, |page, _| page.drawn), drawn);
        // ...and what's in it moves by itself too, once it's drawn moving.
        within.set(half(true));
        page.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(widths(cx), of(&[(80., 1.), (20., 0.5), (10., 1.)]));
        within.set(Float {
            scale: 1.,
            ..further
        });
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!(widths(cx), of(&[(80., 1.), (40., 1.), (10., 1.)]));
        // Moved down past the window's foot, it's clipped there.
        let foot = cx.update(|window, _| window.viewport_size().height);
        at.set(Float {
            offset: point(px(0.), foot - px(30.)),
            moving: true,
            ..REST
        });
        cx.update(|window, cx| {
            window.move_on(cx);
            let scale = window.scale_factor();
            let scene = window.rendered_scene();
            let square = scene.quads.iter().find(|quad| quad.bounds.size.width.0 == 100. * scale);
            let square = square.expect("it's drawn");
            assert_eq!(square.bounds.origin.y, (foot - px(30.)).scale(scale));
            assert_eq!(square.content_mask.bounds.bottom(), foot.scale(scale));
        });
        let drawn = page.update(cx, |page, _| page.drawn);
        // Arrived, the page is drawn again, and that's all.
        at.set(REST);
        within.set(REST);
        cx.update(|window, cx| window.move_on(cx));
        cx.run_until_parked();
        assert_eq!(widths(cx), of(&[(100., 1.), (50., 1.), (10., 1.)]));
        assert_eq!(page.update(cx, |page, _| page.drawn), drawn + 1);
        cx.update(|window, _| assert!(window.rendered_frame.moving.is_empty()));
    }

    /// A square laid out past the window's edge, on its way there from inside,
    /// in something scaled by this.
    struct Arriving(f32);

    impl Render for Arriving {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let factor = self.0;
            let paint = move |all: crate::Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
                let square = crate::Bounds {
                    origin: point(all.right() + px(10.), px(0.)),
                    size: size(px(60.), px(60.)),
                };
                let now = Rc::new(move || Float {
                    offset: point(px(-90.), px(0.)),
                    scale: 0.5,
                    moving: true,
                    ..REST
                });
                window.with_element_zoom(Point::default(), factor, |window| {
                    window.paint_floating(square.origin, now, cx, |window, _| {
                        window.paint_quad(fill(square, rgb(0x00ff00)));
                    });
                });
            };
            canvas(|_, _, _| {}, paint).size_full()
        }
    }

    #[skaera::test]
    fn what_is_out_of_sight_in_its_place_is_seen_on_its_way(cx: &mut TestAppContext) {
        for factor in [1., 0.5] {
            let (_, cx) = cx.add_window_view(|_, _| Arriving(factor));
            cx.run_until_parked();
            cx.update(|window, _| {
                let (scale, all) = (window.scale_factor(), window.viewport_size());
                let quads = &window.rendered_scene().quads;
                let [square] = quads.as_slice() else {
                    panic!("one square: {quads:?}");
                };
                let left = (all.width - px(80.)).scale(scale).0 * factor;
                assert_eq!(square.bounds.origin.x.0, left);
                assert_eq!(square.bounds.size.width.0, 30. * scale * factor);
                // What clips it hasn't moved with it.
                let clip = square.content_mask.bounds;
                assert!(clip.left().0 <= left, "{clip:?}");
                assert_eq!(clip.right().0, all.width.scale(scale).0 * factor);
            });
        }
    }

    /// A page with a square in it that changes colour by itself, in a
    /// recording if `kept`.
    struct Fading {
        drawn: usize,
        built: Rc<Cell<usize>>,
        x: f32,
        alpha: Rc<Cell<(f32, bool)>>,
        kept: bool,
    }

    impl Render for Fading {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let (alpha, built) = (self.alpha.clone(), self.built.clone());
            let square = move || {
                built.set(built.get() + 1);
                let paint = move |bounds: crate::Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                    let red: Hsla = rgb(0xff0000).into();
                    window.paint_moving(move |shapes| {
                        let (alpha, moving) = alpha.get();
                        shapes.paint_quad(fill(bounds, red.opacity(alpha)));
                        moving
                    });
                };
                canvas(|_, _, _| {}, paint).size_full()
            };
            let page = div().relative().size_full();
            let place = |style: crate::Div| style.absolute().top_0().left(px(self.x)).size(px(50.));
            if self.kept {
                let kept = crate::kept("square", 0, move |_, _| square().into_any_element());
                return page.child(kept.absolute().top_0().left(px(self.x)).size(px(50.)));
            }
            page.child(place(div()).child(square()))
        }
    }

    /// Where the square is and how opaque, in points.
    fn square(cx: &mut skaera::VisualTestContext) -> (f32, f32) {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let (bounds, colour) = window.rendered_scene().fills().next().expect("it's drawn");
            (bounds.left().0 / scale, colour.a)
        })
    }

    #[skaera::test]
    fn a_shape_changes_without_the_window_being_drawn(cx: &mut TestAppContext) {
        let alpha = Rc::new(Cell::new((0.25, true)));
        let page = Fading {
            drawn: 0,
            built: Rc::default(),
            x: 0.,
            alpha: alpha.clone(),
            kept: false,
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        cx.run_until_parked();
        let drawn = page.update(cx, |page, _| page.drawn);
        assert_eq!(square(cx), (0., 0.25));
        alpha.set((0.5, true));
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!(square(cx), (0., 0.5));
        // Done, it stays as it is, with nothing left to do.
        alpha.set((1., false));
        cx.update(|window, cx| window.move_on(cx));
        cx.run_until_parked();
        assert_eq!(square(cx), (0., 1.));
        cx.update(|window, _| assert!(window.rendered_frame.moving.is_empty()));
        assert_eq!(page.update(cx, |page, _| page.drawn), drawn);
    }

    #[skaera::test]
    fn a_shape_goes_on_changing_in_a_recording_that_moves(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (alpha, built) = (Rc::new(Cell::new((0.25, true))), Rc::new(Cell::new(0)));
        let page = Fading {
            drawn: 0,
            built: built.clone(),
            x: 0.,
            alpha: alpha.clone(),
            kept: true,
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        let slide = |x: f32, cx: &mut skaera::VisualTestContext| {
            cx.update(|window, cx| {
                window.set_moving();
                page.update(cx, |page, cx| {
                    page.x = x;
                    cx.notify();
                });
            });
        };
        slide(10., cx);
        let once = built.get();
        // Slid, it's the recording that's drawn, as strong as it is by now.
        alpha.set((0.5, true));
        slide(20., cx);
        assert_eq!((square(cx), built.get()), ((20., 0.5), once));
        // And between the page's own steps too.
        alpha.set((0.75, true));
        cx.update(|window, cx| window.move_on(cx));
        assert_eq!((square(cx), built.get()), ((20., 0.75), once));
        alpha.set((1., false));
        slide(30., cx);
        assert_eq!((square(cx), built.get()), ((30., 1.), once));
    }
}
