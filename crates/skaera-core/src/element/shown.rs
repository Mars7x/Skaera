//! A page that goes away as it was last shown.
//!
//! When one page takes another's place, the one that goes only has to look as
//! it did: making it again would double what the first frame has to do. So
//! [`shown`] notes where in a frame its child was painted, and in the frames
//! after, [`last_shown`] paints that again in place of making it.

use crate::window::shown::Shown as Painted;
use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    SharedString, Style, Window, relative,
};
use std::time::Instant;

/// `child`, noted under `name` for [`last_shown`]. One of a name in a window.
pub fn shown(name: impl Into<SharedString>, child: impl IntoElement) -> Shown {
    Shown {
        name: name.into(),
        child: child.into_any_element(),
    }
}

/// What [`shown`] noted under `name` in the last frame before `since`, filling
/// the element, as it was: a picture, with nothing to press. It goes on being
/// that as long as it's drawn with the same `since`. If there was nothing, or
/// it was another size ([`LastShown::at_any_size`]), or a screen reader listens,
/// it's `child`.
pub fn last_shown(
    name: impl Into<SharedString>,
    since: Instant,
    child: impl IntoElement,
) -> LastShown {
    LastShown {
        name: name.into(),
        since,
        any_size: false,
        child: child.into_any_element(),
    }
}

/// See [`shown`].
pub struct Shown {
    name: SharedString,
    child: AnyElement,
}

/// See [`last_shown`].
pub struct LastShown {
    name: SharedString,
    since: Instant,
    any_size: bool,
    child: AnyElement,
}

type Kept = (Instant, Option<Painted>);

impl LastShown {
    /// It stays the picture as what it fills changes size, as large as it was
    /// and from the same corner: for one that's going, in a window being
    /// resized.
    pub fn at_any_size(mut self) -> Self {
        self.any_size = true;
        self
    }

    /// Its state, the same wherever it's drawn: there's one of a name in a
    /// window.
    fn with_kept<R>(
        &self,
        window: &mut Window,
        f: impl FnOnce(Option<Kept>, &mut Window) -> (R, Kept),
    ) -> R {
        let id = ElementId::Name(self.name.clone());
        window.out_of_place(|window| {
            window.with_global_id(id, |id, window| window.with_element_state(id, f))
        })
    }
}

impl IntoElement for Shown {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Shown {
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
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.note_shown(self.name.clone(), bounds, |window| child.paint(window, cx));
    }
}

impl IntoElement for LastShown {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// What a [`LastShown`] is painted as.
pub struct AsShown(Option<Painted>);

impl Element for LastShown {
    /// Whether it's the picture.
    type RequestLayoutState = bool;
    /// The picture, if it's that still.
    type PrepaintState = AsShown;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name(self.name.clone()))
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, bool) {
        let picture = self.with_kept(window, |state, window| {
            let state = state
                .filter(|(since, _)| *since == self.since)
                .unwrap_or_else(|| (self.since, window.take_shown(&self.name)));
            (state.1.is_some(), state)
        });
        if !picture {
            return (self.child.request_layout(window, cx), false);
        }
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), true)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        picture: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AsShown {
        if !*picture {
            self.child.prepaint(window, cx);
            return AsShown(None);
        }
        let found = self.with_kept(window, |state, window| {
            let (since, picture) = state.unwrap_or((self.since, None));
            let picture = picture.filter(|picture| {
                picture.is_as_sharp_as(window) && (self.any_size || picture.fills(bounds.size))
            });
            (picture.clone(), (since, picture))
        });
        if found.is_none() {
            self.child
                .prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        }
        AsShown(found)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut bool,
        AsShown(picture): &mut AsShown,
        window: &mut Window,
        cx: &mut App,
    ) {
        match picture.take() {
            Some(picture) => window.paint_shown(&picture, bounds.origin),
            None => self.child.paint(window, cx),
        }
    }
}
