//! Parts of a window laid out by themselves.
//!
//! A flexible box asks what it holds for its size in several ways before it
//! settles, and so does each one inside it, so a page deep in them is
//! measured many times over: most of what a frame costs. Where the room is
//! already known and what's inside can't change it, there's nothing to ask.

use skaera::{AnyElement, App, Canvas, IntoElement, Pixels, Size, Window, canvas};

/// Lays out `child` for the room it's given, once that's known: how many
/// events fit a day hangs on how tall the day is.
pub(crate) fn measured(
    child: impl FnOnce(Size<Pixels>, &mut Window, &mut App) -> AnyElement + 'static,
) -> Canvas<AnyElement> {
    canvas(
        move |bounds, window, cx| {
            let mut child = child(bounds.size, window, cx);
            child.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            child
        },
        |_, mut child, window, cx| child.paint(window, cx),
    )
}

/// `child` laid out by itself, in the room the island is given: size that,
/// as what's inside has no say in it.
pub(crate) fn island(child: impl IntoElement) -> Canvas<AnyElement> {
    let child = child.into_any_element();
    measured(move |_, _, _| child)
}
