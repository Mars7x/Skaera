//! What a frame painted in one place, for the next to paint again
//! (`crate::element::shown`).

use super::moving::{Moving, Picture};
use crate::render::scene::Scene;
use crate::{
    Bounds, ContentMask, Loose, Pixels, Point, ScaledPixels, SharedString, Size, Stays, Window,
};
use std::cmp::Reverse;
use std::mem;
use std::ops::Range;
use std::rc::Rc;

/// Where something is in a frame: its paint operations in the scene, and what
/// moves by itself in it.
pub(crate) struct Place {
    scene: Range<usize>,
    moving: Range<usize>,
}

/// Something noted, and where it is in its frame.
pub(crate) struct Noted {
    name: SharedString,
    bounds: Bounds<Pixels>,
    paint_bounds: Bounds<Pixels>,
    place: Place,
}

/// Something noted, taken from its frame.
#[derive(Clone)]
pub(crate) struct Shown {
    picture: Picture,
    bounds: Bounds<Pixels>,
    scale: f32,
}

impl Shown {
    /// Whether it's as large as `size`.
    pub fn fills(&self, size: Size<Pixels>) -> bool {
        self.bounds.size == size
    }

    /// Whether it was painted as sharp as `window` is.
    pub fn is_as_sharp_as(&self, window: &Window) -> bool {
        self.scale == window.scale_factor
    }
}

/// Where a frame's things have got to once those moving in it were painted
/// again: for each, where its operations ended and end, and how many of them
/// are still moving by then.
#[derive(Default)]
pub(super) struct Moved(Vec<(usize, usize, usize)>);

impl Moved {
    pub fn push(&mut self, ended: usize, ends: usize, still: usize) {
        self.0.push((ended, ends, still));
    }

    /// An operation and a moving thing's place, moved.
    fn at(&self, operation: usize, thing: usize) -> (usize, usize) {
        match thing.checked_sub(1).and_then(|before| self.0.get(before)) {
            Some((ended, ends, still)) => (ends + operation - ended, *still),
            None => (operation, 0),
        }
    }
}

impl Noted {
    pub(super) fn moved(&mut self, moved: &Moved) {
        self.place.moved(moved);
    }
}

impl Place {
    pub(super) fn moved(&mut self, moved: &Moved) {
        let start = moved.at(self.scene.start, self.moving.start);
        let end = moved.at(self.scene.end, self.moving.end);
        (self.scene, self.moving) = (start.0..end.0, start.1..end.1);
    }
}

impl Window {
    /// Paints `f`, noted as what's shown under `name`.
    pub(crate) fn note_shown(
        &mut self,
        name: SharedString,
        bounds: Bounds<Pixels>,
        f: impl FnOnce(&mut Window),
    ) {
        if let Some(place) = self.painted_in_place(f) {
            self.next_frame.shown.push(Noted {
                name,
                bounds,
                paint_bounds: self.page_paint_bounds(bounds),
                place,
            });
        }
    }

    /// Paints `f`, noted as what stays with the window as its pages change.
    pub(crate) fn note_staying(&mut self, f: impl FnOnce(&mut Window)) {
        if let Some(place) = self.painted_in_place(f) {
            self.next_frame.staying.push(place);
        }
    }

    /// Paints `f`, noted as what can be away from its page.
    pub(crate) fn note_loose(&mut self, which: &Loose, f: impl FnOnce(&mut Window)) {
        if let Some(place) = self.painted_there(f) {
            self.next_frame.loose.push((which.clone(), place));
        }
    }

    /// Paints `f`: where that is in the frame, if it's there as it is.
    fn painted_in_place(&mut self, f: impl FnOnce(&mut Window)) -> Option<Place> {
        // Changed as it's painted, it isn't.
        let plain = self.element_zoom.is_none() && self.element_opacity() == 1.;
        self.painted_there(f).filter(|_| plain)
    }

    /// Paints `f`: where that is in the frame, changed or not, unless it's in
    /// a picture.
    fn painted_there(&mut self, f: impl FnOnce(&mut Window)) -> Option<Place> {
        let plain = self.pictures_open == 0 && self.sliding.is_none();
        let start = (self.next_frame.scene.len(), self.next_frame.moving.len());
        f(self);
        let frame = &self.next_frame;
        plain.then(|| Place {
            scene: start.0..frame.scene.len(),
            moving: start.1..frame.moving.len(),
        })
    }

    /// Where what stays with the window is drawn, in what's being laid out.
    pub(crate) fn stays(&self) -> Stays {
        match self.stays {
            // Nothing more can be put off.
            Stays::Over if self.laying_deferred => Stays::InPlace,
            stays => stays,
        }
    }

    /// Lays out what `f` does, what stays with the window drawn as `stays`
    /// says, unless what it's in says already.
    pub(crate) fn with_stays(&mut self, stays: Stays, f: impl FnOnce(&mut Window)) {
        let round = self.stays;
        if round == Stays::InPlace {
            self.stays = stays;
        }
        f(self);
        self.stays = round;
    }

    /// What was shown under `name` in the last frame, if anything was, without
    /// what it's to be drawn without. That has to be known to be in it.
    pub(crate) fn take_shown(&mut self, name: &SharedString) -> Option<Shown> {
        if self.a11y.is_active() {
            return None;
        }
        let scale = self.scale_factor;
        let frame = &mut self.rendered_frame;
        let at = frame.shown.iter().position(|noted| noted.name == *name)?;
        let noted = frame.shown.swap_remove(at);
        let mask = ContentMask::new(noted.paint_bounds).scale(scale);
        let mut scene = Scene::default();
        let mut moving = Vec::new();
        let Place {
            scene: all,
            moving: things,
        } = noted.place;
        let inside = |place: &Place| all.start <= place.scene.start && place.scene.end <= all.end;
        // What moves in it is taken along. What's elsewhere in the frame may be taken too, as
        // when several rows go at once, but nothing it's in or that's in it.
        let taken = things.len();
        let stays = |place: &mut Place| {
            let after = place.scene.start >= all.end && place.moving.start >= things.end;
            if after {
                place.moving.start -= taken;
                place.moving.end -= taken;
            }
            after || place.scene.end <= all.start && place.moving.end <= things.start
        };
        let mut without = Vec::new();
        for (which, mut place) in mem::take(&mut frame.loose) {
            if self.without.contains(&which) && inside(&place) {
                without.push((which, place));
            } else if stays(&mut place) {
                frame.loose.push((which, place));
            }
        }
        let found = |which: &Loose| without.iter().any(|(one, _)| one == which);
        if !self.without.iter().all(found) {
            return None;
        }
        // Nor does what stays with the window go with it.
        let mut staying = Vec::new();
        for mut place in mem::take(&mut frame.staying) {
            if inside(&place) {
                staying.push(place);
            } else if stays(&mut place) {
                frame.staying.push(place);
            }
        }
        frame.shown.retain_mut(|noted| stays(&mut noted.place));
        let away = without.into_iter().map(|(_, place)| place);
        let mut without: Vec<_> = staying.into_iter().chain(away).collect();
        without.sort_by_key(|place| (place.scene.start, Reverse(place.scene.end)));
        // One in another goes with that.
        let mut end = 0;
        without.retain(|place| {
            let apart = place.scene.start >= end;
            end = end.max(place.scene.end);
            apart
        });
        let mut without = without.into_iter().peekable();
        let mut from = all.start;
        let none = Point::<ScaledPixels>::default();
        let depth = frame.scene.depth();
        for (at, mut thing) in (things.start..).zip(frame.moving.drain(things)) {
            while let Some(place) = without.next_if(|place| place.moving.end <= at) {
                scene.paint_moved(&frame.scene, from..place.scene.start, none, &mask, depth);
                from = place.scene.end;
            }
            if without.peek().is_some_and(|place| place.moving.contains(&at)) {
                continue;
            }
            scene.paint_moved(&frame.scene, from..thing.range.start, none, &mask, depth);
            from = thing.range.end;
            let start = scene.len();
            scene.paint_moved(&frame.scene, thing.range.clone(), none, &mask, depth);
            thing.range = start..scene.len();
            thing.slide = None;
            moving.push(thing);
        }
        for place in without {
            scene.paint_moved(&frame.scene, from..place.scene.start, none, &mask, depth);
            from = place.scene.end;
        }
        scene.paint_moved(&frame.scene, from..all.end, none, &mask, depth);
        Some(Shown {
            picture: Picture {
                scene: Rc::new(scene),
                moving: Rc::<Vec<Moving>>::new(moving),
            },
            bounds: noted.bounds,
            scale,
        })
    }

    /// Paints it with its corner at `origin`.
    pub(crate) fn paint_shown(&mut self, shown: &Shown, origin: Point<Pixels>) {
        let scale = self.scale_factor;
        let by = (origin - shown.bounds.origin).map(|by| ScaledPixels((by.0 * scale).round()));
        self.paint_whole(&shown.picture, by);
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, Bounds, Context, Hsla, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, VisualTestContext, Window, canvas, div, fill, last_shown,
        point, px, rgb, shown, size,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Instant;

    /// A page of a red square and one that grows by itself, over a square
    /// that goes as it's painted again; or that page leaving.
    struct Pages {
        leaving: Option<Instant>,
        made: Rc<Cell<usize>>,
        grown: Rc<Cell<f32>>,
        width: f32,
    }

    impl Render for Pages {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (made, grown) = (self.made.clone(), self.grown.clone());
            let square = |by: f32| Bounds::new(point(px(0.), px(0.)), size(px(by), px(by)));
            let moves = move |colour: u32, goes: bool| {
                let grown = grown.clone();
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        window.paint_moving(move |shapes| {
                            let by = grown.get();
                            if !(goes && by > 20.) {
                                shapes.paint_quad(fill(square(by), rgb(colour)));
                            }
                            true
                        });
                    },
                )
            };
            let page = div()
                .size_full()
                .child(div().size(px(20.)).bg(rgb(0xff0000)))
                .child(canvas(
                    |_, _, _| {},
                    move |_, _, _, _| made.set(made.get() + 1),
                ))
                .child(moves(0x00ff00, false));
            let page = match self.leaving {
                None => shown("page", page).into_any_element(),
                Some(since) => last_shown("page", since, page).into_any_element(),
            };
            let over = div().absolute().child(moves(0x0000ff, true));
            div()
                .w(px(self.width))
                .h(px(100.))
                .children(self.leaving.is_none().then_some(over))
                .child(page)
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.run_next_frame(cx));
        cx.run_until_parked();
    }

    /// How wide the one square of a colour is, if there's one.
    fn wide(colour: u32, cx: &mut VisualTestContext) -> Option<f32> {
        cx.update(|window, _| {
            let quads = window.rendered_frame.scene.quads.iter();
            let mut all = quads.filter(|quad| quad.background.solid == Hsla::from(rgb(colour)));
            let one = all
                .next()
                .map(|quad| quad.bounds.size.width.0 / window.scale_factor());
            assert!(all.next().is_none());
            one
        })
    }

    #[skaera::test]
    fn a_page_leaves_as_it_was_shown(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (made, grown) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(10.)));
        let page = Pages {
            leaving: None,
            made: made.clone(),
            grown: grown.clone(),
            width: 100.,
        };
        let (pages, cx) = cx.add_window_view(|_, _| page);
        frame(cx);
        // What's before it in the frame goes as it moves on.
        grown.set(30.);
        frame(cx);
        assert_eq!(
            (wide(0xff0000, cx), wide(0x00ff00, cx)),
            (Some(20.), Some(30.))
        );
        assert_eq!(wide(0x0000ff, cx), None);
        let before = made.get();
        pages.update(cx, |pages, cx| {
            pages.leaving = Some(Instant::now());
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(made.get(), before, "it isn't made again");
        assert_eq!(
            (wide(0xff0000, cx), wide(0x00ff00, cx)),
            (Some(20.), Some(30.))
        );
        // What moves in it goes on, and drawing the window again keeps it.
        grown.set(40.);
        frame(cx);
        assert_eq!(wide(0x00ff00, cx), Some(40.));
        pages.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!((made.get(), wide(0xff0000, cx)), (before, Some(20.)));
        // Another size, and it has to be.
        pages.update(cx, |pages, cx| {
            pages.width = 80.;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(made.get(), before + 1);
        assert_eq!(wide(0xff0000, cx), Some(20.));
    }

    /// Three squares, each noted, and one that moves in each: or two of them leaving, the
    /// last half faded.
    struct Rows(Option<Instant>);

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = |name: &'static str, colour: u32| {
                let moves = canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        window.paint_moving(move |shapes| {
                            shapes.paint_quad(fill(bounds, rgb(colour)));
                            true
                        });
                    },
                );
                let row = div().size(px(20.)).child(moves.size(px(10.)));
                match self.0.filter(|_| name != "middle") {
                    None => shown(name, row).into_any_element(),
                    Some(since) => div()
                        .size(px(20.))
                        .opacity(if name == "last" { 0.5 } else { 1. })
                        .child(last_shown(name, since, div()))
                        .into_any_element(),
                }
            };
            div()
                .child(row("first", 0xff0000))
                .child(row("middle", 0x00ff00))
                .child(row("last", 0x0000ff))
        }
    }

    /// Only the first was, and the others were gone at once.
    #[skaera::test]
    fn several_leave_together_as_they_were_shown(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (rows, cx) = cx.add_window_view(|_, _| Rows(None));
        frame(cx);
        rows.update(cx, |rows, cx| {
            rows.0 = Some(Instant::now());
            cx.notify();
        });
        cx.run_until_parked();
        for _ in 0..3 {
            let faded = |colour: u32, cx: &mut VisualTestContext| {
                cx.update(|window, _| {
                    let quads = window.rendered_frame.scene.quads.iter();
                    let colour = Hsla::from(rgb(colour));
                    let hue = |quad: &&crate::Quad| {
                        let solid = quad.background.solid;
                        (solid.h, solid.s, solid.l) == (colour.h, colour.s, colour.l)
                    };
                    quads.filter(hue).map(|quad| quad.background.solid.a).collect::<Vec<_>>()
                })
            };
            assert_eq!(faded(0xff0000, cx), [1.]);
            assert_eq!(faded(0x00ff00, cx), [1.]);
            assert_eq!(faded(0x0000ff, cx), [0.5]);
            frame(cx);
        }
    }
}
