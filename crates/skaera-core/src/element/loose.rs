//! What can be away from its page.
//!
//! As a page grows out of a picture on another, the picture goes from one to
//! the other over both. In neither is it in its place meanwhile. What can go
//! is [`loose`], and [`without`] draws a page without it: what's behind it
//! shows, whatever that is.

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window,
};
use std::fmt;
use std::rc::Rc;

/// Which of a page's [`loose`] things one is. Clones are the same one.
#[derive(Clone, Default)]
pub struct Loose(Rc<()>);

impl PartialEq for Loose {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Loose {}

impl fmt::Debug for Loose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Loose({:p})", self.0)
    }
}

/// `child`, known as `which`: drawn, unless what it's in is drawn [`without`]
/// that. It keeps its place, and answers the pointer there.
pub fn loose(which: &Loose, child: impl IntoElement) -> LooseChild {
    LooseChild {
        which: which.clone(),
        child: child.into_any_element(),
    }
}

/// `child` drawn without what's [`loose`] in it as one of `away`. What's
/// [`last_shown`] is without it too.
///
/// [`last_shown`]: crate::last_shown
pub fn without(
    away: impl IntoIterator<Item = Loose>,
    child: impl IntoElement,
) -> Without {
    Without {
        without: away.into_iter().collect(),
        child: child.into_any_element(),
    }
}

/// See [`loose`].
pub struct LooseChild {
    which: Loose,
    child: AnyElement,
}

/// See [`without`].
pub struct Without {
    without: Rc<[Loose]>,
    child: AnyElement,
}

impl IntoElement for LooseChild {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for LooseChild {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if window.without.contains(&self.which) {
            return;
        }
        let child = &mut self.child;
        window.note_loose(&self.which, |window| child.paint(window, cx));
    }
}

impl Without {
    fn within<R>(&mut self, window: &mut Window, f: impl FnOnce(&mut Self, &mut Window) -> R) -> R {
        let round = window.without.clone();
        window.without = round.iter().chain(self.without.iter()).cloned().collect();
        let result = f(self, window);
        window.without = round;
        result
    }
}

impl IntoElement for Without {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Without {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = self.within(window, |this, window| this.child.request_layout(window, cx));
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(window, |this, window| {
            this.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(window, |this, window| this.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, Context, Hsla, InteractiveElement as _, IntoElement, Loose,
        ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window,
        canvas, div, fill, kept, last_shown, loose, px, rgb, shown, without,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Instant;

    const PICTURE: u32 = 0xff0000;
    const LIGHT: u32 = 0x00ff00;
    const CARD: u32 = 0x0000ff;

    /// How the picture is drawn on its card.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Drawn {
        Plainly,
        /// Its card is sunk, as under a press.
        Sunk,
        /// In a recording.
        Kept,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Now {
        There,
        /// Its page is leaving, as it was shown.
        Leaving(Instant),
        /// Its page is coming.
        Coming,
    }

    struct Page {
        which: Loose,
        drawn: Drawn,
        now: Now,
        made: Rc<Cell<usize>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let square = |colour: u32| div().size(px(10.)).bg(rgb(colour));
            // A light that moves by itself lies on the picture, and goes with it.
            let light = canvas(
                |_, _, _| {},
                |bounds, _, window, _| {
                    window.paint_moving(move |shapes| {
                        shapes.paint_quad(fill(bounds, rgb(LIGHT)));
                        true
                    });
                },
            );
            let picture = square(PICTURE).child(light.size(px(5.)));
            let picture = loose(&self.which, picture);
            let made = self.made.clone();
            let card = div()
                .child(canvas(
                    |_, _, _| {},
                    move |_, _, _, _| made.set(made.get() + 1),
                ))
                .child(square(CARD))
                .child(picture)
                .child(square(CARD));
            let card = match self.drawn {
                Drawn::Plainly => card.into_any_element(),
                Drawn::Sunk => Sinks(card.into_any_element()).into_any_element(),
                Drawn::Kept => kept("card", (), move |_, _| card.into_any_element())
                    .size(px(50.))
                    .into_any_element(),
            };
            let page = div().id("page").size_full().child(card);
            let which = [self.which.clone()];
            let page = match self.now {
                Now::There => shown("page", page).into_any_element(),
                Now::Leaving(since) => {
                    without(which, last_shown("page", since, page)).into_any_element()
                }
                Now::Coming => without(which, page).into_any_element(),
            };
            div().size(px(100.)).child(page)
        }
    }

    /// Its child painted a little smaller.
    struct Sinks(crate::AnyElement);

    impl IntoElement for Sinks {
        type Element = Self;

        fn into_element(self) -> Self {
            self
        }
    }

    impl crate::Element for Sinks {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<crate::ElementId> {
            None
        }

        fn request_layout(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            window: &mut Window,
            cx: &mut crate::App,
        ) -> (crate::LayoutId, ()) {
            (self.0.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            _: crate::Bounds<crate::Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut crate::App,
        ) {
            self.0.prepaint(window, cx);
        }

        fn paint(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            bounds: crate::Bounds<crate::Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut crate::App,
        ) {
            let child = &mut self.0;
            window.with_element_zoom(bounds.center(), 0.9, |window| child.paint(window, cx));
        }
    }

    /// How many of the picture, of the light on it and of the card's own parts
    /// are drawn.
    fn count(cx: &mut VisualTestContext) -> [usize; 3] {
        cx.update(|window, _| {
            let quads = &window.rendered_frame.scene.quads;
            [PICTURE, LIGHT, CARD].map(|colour| {
                let colour = Hsla::from(rgb(colour));
                quads.iter().filter(|quad| quad.background.solid == colour).count()
            })
        })
    }

    fn page(
        drawn: Drawn,
        cx: &mut TestAppContext,
    ) -> (skaera::Entity<Page>, Rc<Cell<usize>>, &mut VisualTestContext) {
        cx.disable_accessibility();
        let made = Rc::new(Cell::new(0));
        let page = Page {
            which: Loose::default(),
            drawn,
            now: Now::There,
            made: made.clone(),
        };
        let (page, cx) = cx.add_window_view(|_, _| page);
        (page, made, cx)
    }

    fn turn(page: &skaera::Entity<Page>, now: Now, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            // As in a window whose recordings are used.
            window.set_moving();
            page.update(cx, |page, cx| {
                page.now = now;
                cx.notify();
            });
        });
        cx.run_until_parked();
    }

    fn goes_and_comes_back(drawn: Drawn, cx: &mut TestAppContext) {
        let (page, made, cx) = page(drawn, cx);
        assert_eq!(count(cx), [1, 1, 2], "{drawn:?}");
        turn(&page, Now::There, cx);
        assert_eq!(count(cx), [1, 1, 2], "{drawn:?}, drawn again");
        let before = made.get();
        turn(&page, Now::Leaving(Instant::now()), cx);
        assert_eq!(count(cx), [0, 0, 2], "{drawn:?}, leaving");
        if drawn != Drawn::Kept {
            assert_eq!(made.get(), before, "{drawn:?}: it isn't made again");
        }
        // What moves by itself goes on without bringing it back.
        cx.update(|window, cx| window.run_next_frame(cx));
        cx.run_until_parked();
        assert_eq!(count(cx), [0, 0, 2], "{drawn:?}, a frame on");
        turn(&page, Now::Coming, cx);
        assert_eq!(count(cx), [0, 0, 2], "{drawn:?}, coming");
        turn(&page, Now::There, cx);
        assert_eq!(count(cx), [1, 1, 2], "{drawn:?}, back");
    }

    #[skaera::test]
    fn its_page_goes_and_comes_without_it(cx: &mut TestAppContext) {
        goes_and_comes_back(Drawn::Plainly, cx);
    }

    #[skaera::test]
    fn one_on_a_sunken_card_goes_too(cx: &mut TestAppContext) {
        goes_and_comes_back(Drawn::Sunk, cx);
    }

    #[skaera::test]
    fn a_recording_without_it_is_not_of_it(cx: &mut TestAppContext) {
        goes_and_comes_back(Drawn::Kept, cx);
    }
}
