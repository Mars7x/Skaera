//! Controls in a row that drops the least important as it runs out of room,
//! and has them back as it's given more: a header's buttons as its window
//! narrows. One that goes shrinks as the room it had closes, and grows
//! again as it comes back, so nothing beside it jumps.

use crate::motion::{self, Glide};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, LayoutId,
    Pixels, SharedString, Style as Layout, Window, point, px, size,
};

/// Whether each of `widths` is there, `gap` apart in `room`, the most
/// important kept longest. Of two as important, the first.
fn fits(widths: &[(f32, u8)], gap: f32, room: f32) -> Vec<bool> {
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(widths[index].1));
    let mut there = vec![false; widths.len()];
    let mut used = -gap;
    for index in order {
        used += gap + widths[index].0;
        // The rest are less important: none takes the place of this one.
        if used > room + 0.5 {
            break;
        }
        there[index] = true;
    }
    there
}

struct Entry {
    id: SharedString,
    importance: u8,
    child: AnyElement,
}

/// `Fitting::new("tools", 8.).item("search", 2, search).item("sort", 1, sort)`:
/// they take the room the row they're in has to spare, and stand at its start.
pub struct Fitting {
    id: ElementId,
    gap: f32,
    at_end: bool,
    entries: Vec<Entry>,
}

impl Fitting {
    /// A row called `id`, its controls `gap` apart.
    pub fn new(id: impl Into<ElementId>, gap: f32) -> Fitting {
        Fitting {
            id: id.into(),
            gap,
            at_end: false,
            entries: Vec::new(),
        }
    }

    /// They stand at the end of its room.
    pub fn at_end(mut self) -> Fitting {
        self.at_end = true;
        self
    }

    /// The control called `id`. Those with the least `importance` go first.
    pub fn item(
        mut self,
        id: impl Into<SharedString>,
        importance: u8,
        child: impl IntoElement,
    ) -> Fitting {
        self.entries.push(Entry {
            id: id.into(),
            importance,
            child: child.into_any_element(),
        });
        self
    }
}

impl IntoElement for Fitting {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// How much of each is there, by its name.
type Shares = Vec<(SharedString, Glide)>;

impl Element for Fitting {
    /// How large each is.
    type RequestLayoutState = Vec<skaera::Size<Pixels>>;
    /// Where each is seen, and how much of it is.
    type PrepaintState = Vec<(Bounds<Pixels>, f32)>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let sizes: Vec<_> = self
            .entries
            .iter_mut()
            .map(|entry| entry.child.layout_as_root(free, window, cx))
            .collect();
        let tallest = sizes.iter().map(|size| size.height).fold(px(0.), Pixels::max);
        let mut layout = Layout::default();
        layout.flex_grow = 1.;
        layout.flex_shrink = 1.;
        layout.flex_basis = px(0.).into();
        layout.min_size.width = px(0.).into();
        layout.size.height = tallest.into();
        (window.request_layout(layout, [], cx), sizes)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        sizes: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let widths: Vec<(f32, u8)> = self
            .entries
            .iter()
            .zip(sizes.iter())
            .map(|(entry, size)| (size.width.into(), entry.importance))
            .collect();
        let there = fits(&widths, self.gap, bounds.size.width.into());
        let (animate, now) = (motion::animate(cx), motion::now());
        let entries = &self.entries;
        let (shares, moving) =
            window.with_element_state(id.expect("it has an id"), |kept: Option<Shares>, _| {
                let (mut kept, mut moving) = (kept.unwrap_or_default(), false);
                let glides: Shares = entries
                    .iter()
                    .zip(&there)
                    .map(|(entry, there)| {
                        let to = if *there { 1. } else { 0. };
                        let at = kept.iter().position(|(name, _)| *name == entry.id);
                        let mut glide = at.map_or(Glide::new(to), |at| kept.swap_remove(at).1);
                        glide.head_for(to, animate);
                        (entry.id.clone(), glide)
                    })
                    .collect();
                let mut glides = glides;
                let shares: Vec<f32> = glides
                    .iter_mut()
                    .map(|(_, glide)| {
                        let (share, still) = glide.sample(now);
                        moving |= still;
                        share.clamp(0., 1.)
                    })
                    .collect();
                ((shares, moving), glides)
            });
        if moving {
            motion::next_frame(window);
        }
        // Each takes its share of its width and of the gap beside it.
        let takes = |index: usize| (widths[index].0 + self.gap) * shares[index];
        let whole = ((0..shares.len()).map(takes).sum::<f32>() - self.gap).max(0.);
        let mut left = match self.at_end {
            true => bounds.right() - px(whole),
            false => bounds.left(),
        };
        let mut seen = Vec::new();
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let (share, wide) = (shares[index], sizes[index]);
            let top = bounds.top() + (bounds.size.height - wide.height) / 2.;
            let place = Bounds::new(point(left, top), size(wide.width * share, wide.height));
            if share > 0. {
                let leaving = !there[index];
                window.with_inert(leaving, |window| {
                    entry.child.prepaint_at(place.origin, window, cx)
                });
            }
            left += px((widths[index].0 + self.gap) * share);
            seen.push((place, share));
        }
        seen
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        seen: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (entry, (place, share)) in self.entries.iter_mut().zip(seen) {
            if *share <= 0. {
                continue;
            }
            // Drawn as large as its share, about the middle of its start.
            let about = point(place.left(), place.center().y);
            window.with_element_zoom(about, *share, |window| entry.child.paint(window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_important_go_first() {
        let widths = [(40., 1), (40., 3), (40., 2)];
        assert_eq!(fits(&widths, 8., 136.), [true, true, true]);
        assert_eq!(fits(&widths, 8., 130.), [false, true, true]);
        assert_eq!(fits(&widths, 8., 80.), [false, true, false]);
        assert_eq!(fits(&widths, 8., 20.), [false, false, false]);
        // A narrow one doesn't slip in where a more important didn't fit.
        assert_eq!(fits(&[(100., 2), (10., 1)], 8., 50.), [false, false]);
    }
}
