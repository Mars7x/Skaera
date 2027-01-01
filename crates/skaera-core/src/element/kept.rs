//! Parts of a window that only move while something else does the changing:
//! a page being swiped, a list being scrolled, the sidebar beside them.
//!
//! Making a frame is mostly making its elements, laying them out and
//! painting them, and while a page slides all of that comes out the same as
//! last time, somewhere else. [`kept`] records what its child painted and,
//! while the window moves, paints that again where it is now.
//!
//! What's painted from a recording is a picture. It has nothing to press or
//! focus, so it's only for frames in motion
//! ([`Window::set_moving`]): once that stops, or a button or key is pressed,
//! or the pointer moves, the child is drawn itself again, before the press
//! is handed on. Nor is it used while a screen reader listens, which needs
//! every element told where it is.
//!
//! What lights under the pointer still does as it goes by: a recording is
//! made again when the pointer comes to be over something else in it, and
//! while anything in it asks for another frame. A highlight fading doesn't:
//! it goes on by itself in the recording ([`Window::paint_moving`]).

use crate::text::LineLayoutIndex;
use crate::util::refineable::Refineable as _;
use crate::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, IntoElement,
    LayoutId, Loose, ParentElement as _, Picture, Pixels, Point, Size, Style, StyleRefinement,
    Styled, TextStyle, Window, div,
};
use std::any::TypeId;
use std::ops::Range;
use std::rc::Rc;

/// `child`, painted from a recording while the window moves and `key` stays
/// the same. Everything the child shows has to be in `key`: what it's made
/// from, and the colours it's drawn in.
///
/// `child` fills the element, which is sized by its own style: what's inside
/// has no say in it, unless it [`Kept::fits`]. It's called only when it's
/// needed.
pub fn kept<K: PartialEq + 'static>(
    id: impl Into<ElementId>,
    key: K,
    child: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static,
) -> Kept<K> {
    Kept {
        id: id.into(),
        key: Some(key),
        child: Some(Box::new(child)),
        live: false,
        live_under_pointer: false,
        fits: false,
        style: StyleRefinement::default(),
    }
}

impl<K> Kept<K> {
    /// Whether it's always drawn itself: while something in it follows more
    /// than its key, as a focus ring drawn over the window does.
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }

    /// Draws it itself while the pointer is over it, unless it's what's
    /// moving: for something that scrolls inside, which has to hear the
    /// wheel.
    pub fn live_under_pointer(mut self) -> Self {
        self.live_under_pointer = true;
        self
    }

    /// Makes it as tall as its child, whose own size counts then as any
    /// child's does.
    pub fn fits(mut self) -> Self {
        self.fits = true;
        self
    }
}

type Child = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// An element painted from a recording while the window moves: see [`kept`].
pub struct Kept<K> {
    id: ElementId,
    key: Option<K>,
    child: Option<Child>,
    live: bool,
    live_under_pointer: bool,
    fits: bool,
    style: StyleRefinement,
}

/// What a child painted, and what has to be the same for it to be so again.
struct Recording<K> {
    key: K,
    size: Size<Pixels>,
    text_style: TextStyle,
    /// What it was drawn without.
    without: Rc<[Loose]>,
    opacity: f32,
    scale: f32,
    origin: Point<Pixels>,
    /// What moves by itself in it goes on doing so.
    picture: Picture,
    /// How deep its scene is (`Scene::depth`).
    depth: u32,
    /// The states its elements keep between frames, and the lines of text
    /// they shaped, held on to for when they're drawn themselves again.
    states: Vec<(GlobalElementId, TypeId)>,
    lines: [Range<LineLayoutIndex>; 2],
    /// The frame `lines` are in.
    frame: u64,
    /// What answers the pointer, from the recording's corner, and which of
    /// it the pointer was over.
    spots: Vec<Bounds<Pixels>>,
    under: Vec<usize>,
    /// Whether nothing in it was still changing.
    settled: bool,
}

/// The lines a phase of drawing shaped, and the states it used.
type Drawn = (Range<LineLayoutIndex>, Vec<(GlobalElementId, TypeId)>);

struct KeptState<K> {
    recording: Option<Recording<K>>,
    /// As last drawn: one that's changing size isn't worth recording.
    bounds: Bounds<Pixels>,
}

impl<K> Default for KeptState<K> {
    fn default() -> Self {
        KeptState {
            recording: None,
            bounds: Bounds::default(),
        }
    }
}

/// Which of `spots`, from `origin`, the pointer is over.
fn under(spots: &[Bounds<Pixels>], origin: Point<Pixels>, window: &Window) -> Vec<usize> {
    let Some(pointer) = window.pointer_in_sight() else {
        return Vec::new();
    };
    let at = pointer - origin;
    let over = |(ix, spot): (usize, &Bounds<Pixels>)| spot.is_under(&at).then_some(ix);
    spots.iter().enumerate().filter_map(over).collect()
}

impl<K> Recording<K> {
    /// Whether it's of `key`, drawn as it would be now.
    fn is_of(&self, key: Option<&K>, window: &Window) -> bool
    where
        K: PartialEq,
    {
        Some(&self.key) == key
            && self.scale == window.scale_factor()
            && self.text_style == window.text_style()
            && self.without == window.without
    }
}

/// What in a recording answers the pointer, and whether laying it out left
/// nothing changing.
struct Pointed {
    spots: Vec<Bounds<Pixels>>,
    under: Vec<usize>,
    settled: bool,
}

/// How this frame draws a [`Kept`] child.
pub struct Drawing(Phase);

enum Phase {
    Itself(AnyElement),
    /// Painting it fills in the recording, unless something in it can't be
    /// told by a picture.
    Recording(AnyElement, Option<Drawn>, Pointed),
    Recorded,
}

impl<K: PartialEq + 'static> IntoElement for Kept<K> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<K> Styled for Kept<K> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl<K: PartialEq + 'static> Element for Kept<K> {
    /// Its child, where that's laid out with what's round it.
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = Drawing;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Option<AnyElement>) {
        let mut style = Style::default();
        style.refine(&self.style);
        if !self.fits {
            return (window.request_layout(style, [], cx), None);
        }
        let mut height = None;
        if !self.live && window.draws_recordings(cx) {
            window.with_element_state(id.unwrap(), |state: Option<KeptState<K>>, window| {
                let state = state.unwrap_or_default();
                let recording = state.recording.as_ref();
                height = recording
                    .filter(|recording| recording.is_of(self.key.as_ref(), window))
                    .map(|recording| recording.size.height);
                ((), state)
            });
        }
        if let Some(height) = height {
            style.size.height = height.into();
            return (window.request_layout(style, [], cx), None);
        }
        let mut child = (self.child.take().unwrap())(window, cx);
        let inside = child.request_layout(window, cx);
        (window.request_layout(style, [inside], cx), Some(child))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        laid_out: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> Drawing {
        let pointed = self.live_under_pointer && !window.pointer_is_finger() && bounds.contains(&window.mouse_position());
        let (build, laid_out) = (self.child.take(), laid_out.take());
        let fits = self.fits;
        let draw = |window: &mut Window, cx: &mut App| {
            if let Some(mut child) = laid_out {
                child.prepaint(window, cx);
                return child;
            }
            let mut child = (build.unwrap())(window, cx);
            if fits {
                // Laid out in a box as it would have been in this one: by
                // itself, it'd be as wide as what's in it.
                let (width, height) = (bounds.size.width, bounds.size.height);
                child = div().w(width).h(height).child(child).into_any_element();
            }
            child.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            child
        };
        Drawing(window.with_element_state(id.unwrap(), |state: Option<KeptState<K>>, window| {
            let KeptState {
                recording,
                bounds: last,
            } = state.unwrap_or_default();
            let without = |recording| KeptState { recording, bounds };
            let pointed = pointed && last.origin == bounds.origin;
            if self.live || pointed || !window.draws_recordings(cx) {
                return (Phase::Itself(draw(window, cx)), without(None));
            }
            if let Some(mut recording) = recording
                && recording.is_of(self.key.as_ref(), window)
                && recording.size == bounds.size
                && recording.opacity == window.element_opacity
                && recording.settled
                && recording.under == under(&recording.spots, bounds.origin, window)
            {
                window.keep_states(&recording.states);
                if recording.frame + 1 == window.frame_generation {
                    recording.lines = recording.lines.map(|lines| window.keep_lines(lines));
                    recording.frame = window.frame_generation;
                }
                window.painted_recording();
                return (Phase::Recorded, without(Some(recording)));
            }
            if last.size != bounds.size && last.size != Size::default() {
                return (Phase::Itself(draw(window, cx)), without(None));
            }
            // All of it, not only what's in sight: the rest may be next.
            let start = window.prepaint_index();
            let clip = window.content_mask();
            let asked = window.frames_asked();
            window.content_mask_stack.push(ContentMask::new(bounds));
            let child = draw(window, cx);
            window.content_mask_stack.pop();
            let spots = window.hitboxes_since(&start, bounds.origin);
            let pointed = Pointed {
                under: under(&spots, bounds.origin, window),
                spots,
                settled: window.frames_asked() == asked,
            };
            let drawn = window.end_recorded_prepaint(start, &clip);
            (Phase::Recording(child, drawn, pointed), without(None))
        }))
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Option<AnyElement>,
        drawing: &mut Drawing,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (child, laid_out) = match &mut drawing.0 {
            Phase::Itself(child) => return child.paint(window, cx),
            Phase::Recording(child, drawn, pointed) => (Some((child, pointed)), drawn.take()),
            Phase::Recorded => (None, None),
        };
        window.with_element_state(id.unwrap(), |state: Option<KeptState<K>>, window| {
            let mut state = state.unwrap_or_default();
            if let Some((child, pointed)) = child {
                let start = window.paint_index();
                let asked = window.frames_asked();
                window.content_mask_stack.push(ContentMask::new(bounds));
                window.scenes_aside += 1;
                let picture = window.painted_aside(|window| child.paint(window, cx));
                window.scenes_aside -= 1;
                let settled = pointed.settled && window.frames_asked() == asked;
                window.content_mask_stack.pop();
                let painted = window.end_recorded_paint(start);
                let depth = picture.scene.depth();
                window.paint_recording(&picture, depth, Point::default());
                if let (Some((shaped, mut states)), Some((drawn, more))) = (laid_out, painted) {
                    states.extend(more);
                    state.recording = Some(Recording {
                        key: self.key.take().unwrap(),
                        size: bounds.size,
                        text_style: window.text_style(),
                        without: window.without.clone(),
                        opacity: window.element_opacity,
                        scale: window.scale_factor(),
                        origin: bounds.origin,
                        picture,
                        depth,
                        states,
                        lines: [shaped, drawn],
                        frame: window.frame_generation,
                        spots: std::mem::take(&mut pointed.spots),
                        under: std::mem::take(&mut pointed.under),
                        settled,
                    });
                    window.painted_recording();
                }
            } else if let Some(recording) = &state.recording {
                let by = bounds.origin - recording.origin;
                window.paint_recording(&recording.picture, recording.depth, by);
            }
            ((), state)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        self as skaera, Context, InteractiveElement as _, IntoElement, Modifiers, MouseButton,
        Render, StatefulInteractiveElement as _, TestAppContext, VisualTestContext, div, point, px, rgb,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    /// A square that's kept, in a window 100 wide that clips it.
    #[derive(Default)]
    struct Sliding {
        x: f32,
        key: u32,
        built: Rc<Cell<usize>>,
        pressed: Rc<Cell<usize>>,
    }

    impl Render for Sliding {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (built, pressed) = (self.built.clone(), self.pressed.clone());
            div().relative().size(px(100.)).overflow_hidden().child(
                kept("square", self.key, move |_, _| {
                    built.set(built.get() + 1);
                    let press = move |_: &_, _: &mut Window, _: &mut App| {
                        pressed.set(pressed.get() + 1)
                    };
                    div()
                        .id("inside")
                        .size_full()
                        .bg(rgb(0xff0000))
                        .on_mouse_down(MouseButton::Left, press)
                        .on_click(|_, _, _| {})
                        .into_any_element()
                })
                .absolute()
                .top_0()
                .left(px(self.x))
                .size(px(50.)),
            )
        }
    }

    fn slide(cx: &mut VisualTestContext, view: &crate::Entity<Sliding>, x: f32) {
        cx.update(|window, cx| {
            window.set_moving();
            view.update(cx, |view, cx| {
                view.x = x;
                cx.notify();
            });
        });
    }

    /// Where the square is drawn, and how much of it shows, in points.
    fn drawn(cx: &mut VisualTestContext) -> (f32, f32) {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let quads = &window.rendered_frame.scene.quads;
            assert_eq!(quads.len(), 1);
            let shown = quads[0].bounds.intersect(&quads[0].content_mask.bounds);
            (
                quads[0].bounds.origin.x.0 / scale,
                shown.size.width.0 / scale,
            )
        })
    }

    #[skaera::test]
    fn whats_kept_moves_without_being_made_again(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Sliding::default());
        let built = cx.update(|_, cx| view.read(cx).built.clone());
        // The pointer is clear of its way.
        cx.simulate_mouse_move(point(px(90.), px(90.)), None, Modifiers::default());
        let start = built.get();
        // Recorded partly out of sight, it's whole when it comes in.
        slide(cx, &view, 80.);
        assert_eq!((built.get(), drawn(cx)), (start + 1, (80., 20.)));
        for (x, shown) in [(60., 40.), (30., 50.), (-10., 40.)] {
            slide(cx, &view, x);
            assert_eq!((built.get(), drawn(cx)), (start + 1, (x, shown)));
        }
        // Something else to show is made.
        cx.update(|window, cx| {
            window.set_moving();
            view.update(cx, |view, cx| {
                view.key = 1;
                cx.notify();
            })
        });
        assert_eq!(built.get(), start + 2);
    }

    #[skaera::test]
    fn whats_kept_is_drawn_itself_once_it_stops(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Sliding::default());
        let built = cx.update(|_, cx| view.read(cx).built.clone());
        slide(cx, &view, 10.);
        slide(cx, &view, 20.);
        let moving = built.get();
        cx.executor().advance_clock(RECORDED_FOR);
        cx.run_until_parked();
        assert_eq!(built.get(), moving + 1);
        assert_eq!(drawn(cx), (20., 50.));
        // And no more after that.
        cx.executor().advance_clock(RECORDED_FOR);
        cx.run_until_parked();
        assert_eq!(built.get(), moving + 1);
    }

    /// Long enough to have stopped.
    const RECORDED_FOR: std::time::Duration = std::time::Duration::from_millis(200);

    #[skaera::test]
    fn a_press_on_a_recording_reaches_whats_there(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Sliding::default());
        let pressed = cx.update(|_, cx| view.read(cx).pressed.clone());
        slide(cx, &view, 10.);
        slide(cx, &view, 40.);
        // Where it is now, and wasn't when it was recorded.
        cx.simulate_click(point(px(80.), px(20.)), Modifiers::default());
        assert_eq!(pressed.get(), 1);
        cx.simulate_click(point(px(20.), px(20.)), Modifiers::default());
        assert_eq!(pressed.get(), 1);
    }

    #[skaera::test]
    fn finger_drag_keeps_recorded_content(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Sliding::default());
        let built = cx.update(|_, cx| view.read(cx).built.clone());
        let position = point(px(80.), px(20.));
        cx.simulate_event(crate::TouchHoldEvent { position, phase: crate::TouchHold::Pulled });
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        slide(cx, &view, 10.);
        slide(cx, &view, 20.);
        let count = built.get();
        for x in 21..=44 {
            cx.simulate_mouse_move(point(px(x as f32), px(20.)), MouseButton::Left, Modifiers::default());
            slide(cx, &view, x as f32);
        }
        assert_eq!(built.get(), count, "drag input should not rebuild the page for hover");
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        assert!(built.get() > count, "release restores live input");
    }

    /// Two boxes, one over the other, the lower lit under the pointer.
    struct Lit {
        y: f32,
        built: Rc<Cell<usize>>,
        /// Asks for another frame each time it's drawn.
        fading: Rc<Cell<bool>>,
    }

    impl Render for Lit {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (built, fading) = (self.built.clone(), self.fading.clone());
            div().relative().size(px(100.)).overflow_hidden().child(
                kept("boxes", (), move |window, _| {
                    built.set(built.get() + 1);
                    if fading.get() {
                        window.request_animation_frame();
                    }
                    let lit = div().id("lit").h(px(50.)).bg(rgb(0xff0000));
                    div()
                        .child(div().h(px(50.)).bg(rgb(0x111111)))
                        .child(lit.hover(|style| style.bg(rgb(0x00ff00))))
                        .into_any_element()
                })
                .absolute()
                .left_0()
                .top(px(self.y))
                .size(px(100.)),
            )
        }
    }

    #[skaera::test]
    fn whats_kept_lights_under_the_pointer_as_it_goes_by(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (built, fading) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        let lit = Lit {
            y: 0.,
            built: built.clone(),
            fading: fading.clone(),
        };
        let (view, cx) = cx.add_window_view(|_, _| lit);
        cx.simulate_mouse_move(point(px(20.), px(30.)), None, Modifiers::default());
        let slide = |cx: &mut VisualTestContext, y: f32| {
            cx.update(|window, cx| {
                window.set_moving();
                view.update(cx, |view, cx| {
                    view.y = y;
                    cx.notify();
                });
            });
            cx.update(|window, _| {
                let quads = &window.rendered_frame.scene.quads;
                quads.last().unwrap().background.solid == rgb(0x00ff00).into()
            })
        };
        // Still over the upper one: a picture will do.
        assert!(!slide(cx, -5.));
        let start = built.get();
        assert!(!slide(cx, -10.));
        assert_eq!(built.get(), start);
        // The lower one comes under the pointer, and lights at once; then
        // it's a picture again.
        assert!(slide(cx, -30.));
        assert!(slide(cx, -35.));
        assert_eq!(built.get(), start + 1);
        // And goes out as it leaves.
        assert!(!slide(cx, -10.));
        assert_eq!(built.get(), start + 2);
        // One that's changing by itself is drawn each time.
        fading.set(true);
        slide(cx, -30.);
        let start = built.get();
        slide(cx, -31.);
        slide(cx, -32.);
        assert!(built.get() >= start + 2);
    }

    #[skaera::test]
    fn a_screen_reader_gets_whats_there(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Sliding::default());
        cx.a11y_tree();
        let built = cx.update(|_, cx| view.read(cx).built.clone());
        slide(cx, &view, 10.);
        let first = built.get();
        slide(cx, &view, 20.);
        assert!(built.get() > first);
    }

    /// Boxes one over the other, kept, over a floor that isn't.
    struct Stacked(f32);

    impl Render for Stacked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let floor = || div().absolute().inset_0();
            div().relative().size(px(100.)).child(floor().bg(rgb(0x111111))).child(
                div().absolute().top(px(self.0)).left_0().w(px(50.)).child(
                    kept("stack", (), move |_, _| {
                        let over = floor().bg(rgb(0x00ff00)).child(floor().bg(rgb(0x0000ff)));
                        div().relative().h(px(30.)).bg(rgb(0xff0000)).child(over).into_any_element()
                    })
                    .fits()
                    .w_full(),
                ),
            )
        }
    }

    #[skaera::test]
    fn whats_kept_is_as_tall_as_its_child_and_keeps_its_order(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Stacked(0.));
        let drawn = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                let quads = &window.rendered_frame.scene.quads;
                assert!(quads.is_sorted_by(|a, b| a.order < b.order));
                let at = |quad: &crate::Quad| {
                    let (bounds, colour) = (quad.bounds, quad.background.solid);
                    let of = |v: crate::ScaledPixels| v.0 / scale;
                    (of(bounds.origin.y), of(bounds.size.height), colour)
                };
                quads.iter().map(at).collect::<Vec<_>>()
            })
        };
        let still = drawn(cx);
        assert_eq!((still.len(), still[1].1), (4, 30.));
        for by in [10., 25.] {
            cx.update(|window, cx| {
                window.set_moving();
                view.update(cx, |view, cx| {
                    view.0 = by;
                    cx.notify();
                })
            });
            let mut moved = still.clone();
            moved[1..].iter_mut().for_each(|quad| quad.0 += by);
            assert_eq!(drawn(cx), moved);
        }
    }

    /// Two rows, one wider than the column they're kept in, scrolled up
    /// under the pointer.
    struct Rows(f32);

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = |id: &'static str| div().id(id).h(px(20.)).on_click(|_, _, _| {});
            div().relative().size(px(100.)).child(
                div().absolute().top(px(self.0)).left_0().w(px(50.)).child(
                    kept("rows", (), move |_, _| {
                        let rows = div().flex().flex_col().bg(rgb(0xff0000));
                        let wide = row("wide").child(div().w(px(300.)).h(px(5.)));
                        rows.child(wide).child(row("other")).into_any_element()
                    })
                    .fits()
                    .w_full(),
                ),
            )
        }
    }

    /// Another row coming under the pointer has it drawn again, as wide as
    /// it was and not as wide as what's in it.
    #[skaera::test]
    fn whats_drawn_again_keeps_its_width(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (view, cx) = cx.add_window_view(|_, _| Rows(0.));
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
        for by in [0., -1., -5., -12., -15.] {
            cx.update(|window, cx| {
                window.set_moving();
                view.update(cx, |view, cx| {
                    view.0 = by;
                    cx.notify();
                })
            });
            let size = cx.update(|window, _| {
                let scale = window.scale_factor();
                let size = window.rendered_frame.scene.quads[0].bounds.size;
                (size.width.0 / scale, size.height.0 / scale)
            });
            assert_eq!(size, (50., 40.), "moved by {by}");
        }
    }
}
