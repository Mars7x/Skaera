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
//! - What [`crate::kept`] recorded of a page that slides goes on with either
//!   that's in it.
//!
//! Anything else that changes draws the window as ever, which paints what
//! moves again where it is by then.

use crate::{platform::SurfaceSource, render::scene::box_round};
use crate::render::scene::{PaintOperation, Primitive, Scene, Zoom};
use crate::{
    App, Bounds, BoxShadow, ContentMask, Corners, EntityId, PaintQuad, PaintSurface, Pixels, Point,
    ScaledPixels, Window,
};
use std::mem;
use std::ops::Range;
use std::rc::Rc;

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
        moving: false,
    };

    fn zoom(&self, centre: Point<ScaledPixels>, scale_factor: f32) -> Zoom {
        let mut zoom = Zoom::about(centre, self.scale);
        zoom.offset = zoom.offset + self.offset.scale(scale_factor);
        zoom
    }
}

/// Something that moves by itself, as it was painted.
pub(crate) struct Moving {
    /// Its paint operations in the scene it's in, if they're there: one in
    /// something that floats is left out of that one's.
    range: Range<usize>,
    what: What,
    /// How what it's in is drawn.
    zoom: Option<Zoom>,
    opacity: f32,
    /// What it's in clips it to this, wherever it is by then: a sheet on its
    /// way up isn't seen below the window's foot.
    mask: ContentMask<ScaledPixels>,
    scale_factor: f32,
}

enum What {
    /// A picture of what floats, put where `now` says.
    Floats {
        picture: Picture,
        /// What it's scaled about.
        centre: Point<ScaledPixels>,
        now: Rc<dyn Fn() -> Float>,
        view: EntityId,
    },
    /// Shapes painted afresh.
    Shapes(Rc<dyn Fn(&mut Shapes) -> bool>),
    /// Shapes painted afresh when the app says ([`Window::live_on`]).
    Live(Rc<dyn Fn(&mut Shapes)>),
    /// What [`crate::kept`] recorded, this much further on.
    Kept(Picture, Point<ScaledPixels>),
}

/// What was painted, and what in it moves by itself.
#[derive(Clone, Default)]
pub(crate) struct Picture {
    pub(crate) scene: Rc<Scene>,
    pub(crate) moving: Rc<Vec<Moving>>,
}

impl Picture {
    /// Paints it, drawn by `zoom`, `opacity` and clipped to `mask`. Whether
    /// anything in it is still moving.
    fn paint(
        &self,
        scene: &mut Scene,
        zoom: Zoom,
        mask: &ContentMask<ScaledPixels>,
        opacity: f32,
    ) -> bool {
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
            What::Shapes(_) => false,
            What::Floats { picture, .. } | What::Kept(picture, _) => {
                picture.moving.iter().any(Moving::is_live)
            }
        }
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
                let zoom = within(now.zoom(*centre, self.scale_factor));
                let mask = match now.clip {
                    Some(clip) => {
                        let clip = ContentMask::new(clip).scale(self.scale_factor);
                        let clip = outer.map_or(clip.clone(), |(outer, _)| outer.mask(&clip));
                        clip.intersect(&mask)
                    }
                    None => mask,
                };
                picture.paint(scene, zoom, &mask, opacity * now.opacity) | now.moving
            }
            What::Kept(picture, by) => {
                let zoom = Zoom {
                    factor: 1.,
                    offset: *by,
                };
                picture.paint(scene, within(zoom), &mask, opacity)
            }
            What::Shapes(_) | What::Live(_) => {
                let zoom = match self.zoom {
                    Some(zoom) => Some(within(zoom)),
                    None => outer.map(|(outer, _)| outer),
                };
                let mut shapes = Shapes {
                    scene,
                    // Zoomed as it's painted, it's mid-animation; one that's
                    // in a picture was painted at rest, as that was.
                    snaps: self.zoom.is_none(),
                    zoom,
                    mask,
                    opacity,
                    scale_factor: self.scale_factor,
                };
                match &self.what {
                    What::Shapes(paint) => paint(&mut shapes),
                    What::Live(paint) => {
                        paint(&mut shapes);
                        false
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
}

impl Shapes<'_> {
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
        let float = now();
        // One in something scaled, or recorded, is a part of that.
        if !float.moving || self.element_zoom.is_some() || self.scenes_aside > 0 {
            if float.moving {
                self.request_animation_frame();
            }
            let scale_factor = self.scale_factor();
            let zoom = float.zoom(centre.scale(scale_factor), scale_factor);
            return self.with_content_mask(float.clip.map(ContentMask::new), |window| {
                window.with_element_opacity(Some(float.opacity), |window| {
                    match (float.scale, float.offset) == (1., Point::default()) {
                        true => f(window, cx),
                        false => window.zoomed(zoom, |window| f(window, cx)),
                    }
                })
            });
        }
        let opacity = mem::replace(&mut self.element_opacity, 1.);
        let picture = self.painted_aside(|window| f(window, cx));
        self.element_opacity = opacity;
        let what = What::Floats {
            picture,
            centre: centre.scale(self.scale_factor()),
            now,
            view: self.current_view(),
        };
        self.paint_moving_thing(what);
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
    /// [`Window::live_on`], and nothing else is drawn again. As with
    /// [`Self::paint_moving`], it follows only what it shares with the app.
    pub fn paint_live(&mut self, paint: impl Fn(&mut Shapes) + 'static) {
        self.invalidator.debug_assert_paint();
        self.paint_moving_thing(What::Live(Rc::new(paint)));
    }

    /// There's something new for what [`Self::paint_live`] painted: it's
    /// painted again for the display's next frame.
    pub fn live_on(&mut self) {
        if self.rendered_frame.moving.iter().any(Moving::is_live) {
            self.ask_to_move();
        }
    }

    /// Paints `picture`, `by` further on, and goes on with what moves in it.
    pub(crate) fn paint_kept(&mut self, picture: &Picture, by: Point<ScaledPixels>) {
        self.paint_moving_thing(What::Kept(picture.clone(), by));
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

    fn paint_moving_thing(&mut self, what: What) -> bool {
        let shapes = matches!(what, What::Shapes(_) | What::Live(_));
        let start = self.next_frame.scene.len();
        let mut thing = Moving {
            range: start..start,
            zoom: self.element_zoom,
            // A recording was painted as faded as it is.
            opacity: match what {
                What::Kept(..) => 1.,
                _ => self.element_opacity(),
            },
            what,
            mask: self.content_mask().scale(self.scale_factor()),
            scale_factor: self.scale_factor(),
        };
        // Inside another it's painted with that one, once that's painted.
        let inside = self.pictures_open > 0;
        let moving = if inside && !shapes {
            true
        } else {
            thing.paint(&mut self.next_frame.scene, None, 1.)
        };
        thing.range.end = self.next_frame.scene.len();
        if moving || thing.is_live() {
            self.next_frame.moving.push(thing);
        }
        if moving && !inside {
            self.ask_to_move();
        }
        moving
    }

    fn ask_to_move(&mut self) {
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
            return;
        }
        let all = mem::take(&mut self.rendered_frame.moving);
        let last = mem::take(&mut self.rendered_frame.scene);
        let mut scene = Scene::default();
        let mut done = 0;
        let mut still_moving = false;
        for mut thing in all {
            scene.replay(done..thing.range.start, &last);
            done = thing.range.end;
            let start = scene.len();
            let moving = thing.paint(&mut scene, None, 1.);
            thing.range = start..scene.len();
            still_moving |= moving;
            if let What::Floats { view, .. } = thing.what
                && !moving
            {
                cx.notify(view);
            } else if moving || thing.is_live() {
                self.rendered_frame.moving.push(thing);
            }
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
