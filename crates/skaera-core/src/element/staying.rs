//! What stays with the window while its pages change.
//!
//! A page may draw something that's the window's, as its header draws the
//! button that closes it. As one page fades into another, both have theirs in
//! the same place, and it would go and come back. So what's in [`staying`] is
//! left out of the page that goes, and drawn over the one that comes, at rest,
//! where [`with_staying`] says they're on the move.

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window,
};

/// Where what's [`staying`] is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stays {
    /// In its place in its page.
    #[default]
    InPlace,
    /// In its place, but over the window: its page is coming in.
    Over,
    /// Nowhere: its page is on its way out.
    Out,
}

/// `child`, which is the window's rather than the page's it's in.
pub fn staying(child: impl IntoElement) -> Staying {
    Staying {
        child: Some(child.into_any_element()),
        in_place: false,
    }
}

/// `child`, what's [`staying`] in it drawn as `stays` says.
pub fn with_staying(stays: Stays, child: impl IntoElement) -> WithStaying {
    WithStaying {
        stays,
        child: child.into_any_element(),
    }
}

/// See [`staying`].
pub struct Staying {
    child: Option<AnyElement>,
    in_place: bool,
}

/// See [`with_staying`].
pub struct WithStaying {
    stays: Stays,
    child: AnyElement,
}

impl IntoElement for Staying {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Staying {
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
        let child = self.child.as_mut().expect("laid out once, before it's drawn");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match window.stays() {
            Stays::InPlace => {
                if let Some(child) = &mut self.child {
                    child.prepaint(window, cx);
                    self.in_place = true;
                }
            }
            Stays::Over => {
                if let Some(child) = self.child.take() {
                    window.defer_draw(child, window.element_offset(), 0);
                }
            }
            Stays::Out => {}
        }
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
        if let Some(child) = self.child.as_mut().filter(|_| self.in_place) {
            window.note_staying(|window| child.paint(window, cx));
        }
    }
}

impl IntoElement for WithStaying {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for WithStaying {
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
        let child = &mut self.child;
        window.with_stays(self.stays, |window| {
            child.prepaint(window, cx);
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
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, Context, Hsla, IntoElement, ParentElement as _, Render, Stays, Styled as _,
        TestAppContext, VisualTestContext, Window, div, last_shown, px, rgb, shown, staying,
        with_staying,
    };
    use std::time::Instant;

    const WINDOWS: u32 = 0xff0000;
    const PAGES: u32 = 0x00ff00;
    const OVER: u32 = 0x0000ff;

    /// A page with something of the window's between two of its own, under a
    /// cover; and once it's leaving, another like it coming over it.
    struct Pages {
        leaving: Option<Instant>,
    }

    impl Render for Pages {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let square = |colour: u32| div().size(px(10.)).bg(rgb(colour));
            let page = || {
                div()
                    .size(px(100.))
                    .child(square(PAGES))
                    .child(staying(square(WINDOWS)))
                    .child(square(PAGES))
            };
            let layer = || div().absolute().top_0().left_0();
            let pages = match self.leaving {
                None => div().child(shown("page", page())),
                Some(since) => div()
                    .child(layer().child(with_staying(
                        Stays::Out,
                        last_shown("page", since, page()),
                    )))
                    .child(layer().child(with_staying(Stays::Over, page()))),
            };
            div().child(pages).child(layer().child(square(OVER).size(px(100.))))
        }
    }

    /// The colours drawn, from the back, each with how far down it is.
    fn drawn(cx: &mut VisualTestContext) -> Vec<(u32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let mut quads: Vec<_> = window.rendered_frame.scene.quads.iter().collect();
            quads.sort_by_key(|quad| quad.order);
            let colour = |of: Hsla| {
                let mut all = [WINDOWS, PAGES, OVER].into_iter();
                all.find(|colour| Hsla::from(rgb(*colour)) == of)
            };
            quads
                .iter()
                .filter_map(|quad| {
                    let top = quad.bounds.origin.y.0 / scale;
                    Some((colour(quad.background.solid)?, top))
                })
                .collect()
        })
    }

    fn check(cx: &mut VisualTestContext, pages: &skaera::Entity<Pages>) {
        let count = |cx: &mut VisualTestContext, colour| {
            drawn(cx).iter().filter(|one| one.0 == colour).count()
        };
        assert_eq!((count(cx, WINDOWS), count(cx, PAGES)), (1, 2));
        assert_eq!(drawn(cx).last(), Some(&(OVER, 0.)));
        pages.update(cx, |pages, cx| {
            pages.leaving = Some(Instant::now());
            cx.notify();
        });
        cx.run_until_parked();
        // Once, where it was, and over everything; the pages both whole.
        assert_eq!((count(cx, WINDOWS), count(cx, PAGES)), (1, 4));
        assert_eq!(drawn(cx).last(), Some(&(WINDOWS, 10.)));
        // As it is once it's over.
        pages.update(cx, |pages, cx| {
            pages.leaving = None;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!((count(cx, WINDOWS), count(cx, PAGES)), (1, 2));
        assert_eq!(drawn(cx).last(), Some(&(OVER, 0.)));
    }

    #[skaera::test]
    fn its_drawn_once_as_one_page_goes_and_another_comes(cx: &mut TestAppContext) {
        cx.disable_accessibility();
        let (pages, cx) = cx.add_window_view(|_, _| Pages { leaving: None });
        check(cx, &pages);
    }

    #[skaera::test]
    fn a_page_made_again_to_leave_is_without_it_too(cx: &mut TestAppContext) {
        let (pages, cx) = cx.add_window_view(|_, _| Pages { leaving: None });
        check(cx, &pages);
    }
}
