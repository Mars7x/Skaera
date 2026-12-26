//! Where in an atlas's texture each tile goes: side by side on shelves, a tile
//! on a shelf near its height, as letters of a size are all about as high.

use skaera_core::{DevicePixels, Point, Size};

/// A shelf's height is a multiple of this, so that near heights share one.
const STEP: i32 = 8;

/// The room in a texture.
pub(crate) struct Shelves {
    width: i32,
    /// From the top down, one under the other, over the whole height.
    shelves: Vec<Shelf>,
}

struct Shelf {
    top: i32,
    height: i32,
    /// What's free on it, from the left, no two of them touching.
    gaps: Vec<Gap>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Gap {
    left: i32,
    width: i32,
}

impl Shelves {
    pub fn new(size: Size<DevicePixels>) -> Self {
        let width = size.width.0;
        let whole = Shelf::empty(0, size.height.0, width);
        Self {
            width,
            shelves: vec![whole],
        }
    }

    /// Takes room for a tile, if there is any.
    pub fn take(&mut self, size: Size<DevicePixels>) -> Option<Point<DevicePixels>> {
        // A tile of nothing has a place too, which it takes from no other.
        let (width, height) = (size.width.0.max(1), size.height.0.max(1));
        // The lowest shelf it fits on. An empty one can be any height: it's as
        // good as one of the tile's own, and better than one half as high again.
        let own = height.saturating_add(STEP - 1) / STEP * STEP;
        let (at, gap) = self
            .shelves
            .iter()
            .enumerate()
            .filter(|(_, shelf)| shelf.height >= height)
            .filter_map(|(at, shelf)| Some((at, shelf.gap_for(width)?)))
            .min_by_key(|(at, _)| {
                let shelf = &self.shelves[*at];
                match shelf.is_empty(self.width) {
                    true => (own + own / 2, shelf.height),
                    false => (shelf.height, 0),
                }
            })?;

        if self.shelves[at].is_empty(self.width) && self.shelves[at].height > own {
            let shelf = &mut self.shelves[at];
            let below = Shelf::empty(shelf.top + own, shelf.height - own, self.width);
            shelf.height = own;
            self.shelves.insert(at + 1, below);
        }
        let shelf = &mut self.shelves[at];
        let place = Point {
            x: DevicePixels(shelf.gaps[gap].left),
            y: DevicePixels(shelf.top),
        };
        shelf.gaps[gap].left += width;
        shelf.gaps[gap].width -= width;
        if shelf.gaps[gap].width == 0 {
            shelf.gaps.remove(gap);
        }
        Some(place)
    }

    /// Gives back the room [`take`](Self::take) gave a tile of `size` at
    /// `place`.
    pub fn give_back(&mut self, place: Point<DevicePixels>, size: Size<DevicePixels>) {
        let found = self
            .shelves
            .binary_search_by_key(&place.y.0, |shelf| shelf.top);
        let Ok(at) = found else {
            debug_assert!(false, "no shelf at {place:?}");
            return;
        };
        self.shelves[at].give_back(Gap {
            left: place.x.0,
            width: size.width.0.max(1),
        });
        if !self.shelves[at].is_empty(self.width) {
            return;
        }
        // One with the empty ones by it, for tiles of any height.
        for next in [at + 1, at] {
            let empty = |at: usize| {
                let shelf = self.shelves.get(at);
                shelf.is_some_and(|shelf| shelf.is_empty(self.width))
            };
            if next > 0 && empty(next) && empty(next - 1) {
                self.shelves[next - 1].height += self.shelves[next].height;
                self.shelves.remove(next);
            }
        }
    }
}

impl Shelf {
    fn empty(top: i32, height: i32, width: i32) -> Self {
        let whole = Gap { left: 0, width };
        Self {
            top,
            height,
            gaps: vec![whole],
        }
    }

    fn is_empty(&self, width: i32) -> bool {
        self.gaps.first().is_some_and(|gap| gap.width == width)
    }

    /// The narrowest gap a tile fits in.
    fn gap_for(&self, width: i32) -> Option<usize> {
        let gaps = self.gaps.iter().enumerate();
        gaps.filter(|(_, gap)| gap.width >= width)
            .min_by_key(|(_, gap)| gap.width)
            .map(|(at, _)| at)
    }

    /// Makes `gap` free, one with those it touches.
    fn give_back(&mut self, gap: Gap) {
        let at = self.gaps.partition_point(|other| other.left < gap.left);
        self.gaps.insert(at, gap);
        for next in [at + 1, at] {
            if next == 0 || next >= self.gaps.len() {
                continue;
            }
            let (before, after) = (self.gaps[next - 1], self.gaps[next]);
            if before.left + before.width == after.left {
                self.gaps[next - 1].width += after.width;
                self.gaps.remove(next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: i32, height: i32) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(width),
            height: DevicePixels(height),
        }
    }

    /// Letters, icons and pictures come and go: none lies on another or out
    /// of the texture, and with all gone it's whole again.
    #[test]
    fn tiles_never_meet_and_all_their_room_comes_back() {
        const SIDE: i32 = 256;
        let mut shelves = Shelves::new(size(SIDE, SIDE));
        let mut taken: Vec<(Point<DevicePixels>, Size<DevicePixels>)> = Vec::new();
        // The same tiles each run.
        let mut state = 1u32;
        let mut any = |below: i32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as i32 % below
        };
        let mut refused = 0;
        for _ in 0..20_000 {
            if any(5) < 2 && !taken.is_empty() {
                let (place, size) = taken.swap_remove(any(taken.len() as i32) as usize);
                shelves.give_back(place, size);
                continue;
            }
            let tile = match any(20) {
                0 => size(any(120), any(120)),
                _ => size(any(24), 10 + any(16)),
            };
            let Some(place) = shelves.take(tile) else {
                refused += 1;
                let (place, size) = taken.swap_remove(any(taken.len() as i32) as usize);
                shelves.give_back(place, size);
                continue;
            };
            let end = |at: Point<DevicePixels>, tile: Size<DevicePixels>| {
                (at.x.0 + tile.width.0, at.y.0 + tile.height.0)
            };
            let (right, bottom) = end(place, tile);
            assert!(place.x.0 >= 0 && place.y.0 >= 0 && right <= SIDE && bottom <= SIDE);
            for &(other, its) in &taken {
                let (its_right, its_bottom) = end(other, its);
                assert!(
                    right <= other.x.0
                        || its_right <= place.x.0
                        || bottom <= other.y.0
                        || its_bottom <= place.y.0,
                    "{tile:?} at {place:?} lies on {its:?} at {other:?}"
                );
            }
            taken.push((place, tile));
        }
        assert!(refused > 100, "it was never full");
        for (place, size) in taken {
            shelves.give_back(place, size);
        }
        assert_eq!(shelves.shelves.len(), 1);
        assert_eq!(shelves.take(size(SIDE, SIDE)), Some(Point::default()));
        assert_eq!(shelves.take(size(1, 1)), None);
    }

    #[test]
    fn a_gap_between_tiles_is_used_again() {
        let mut shelves = Shelves::new(size(30, 16));
        let places = [0, 10, 20].map(|_| shelves.take(size(10, 16)).unwrap());
        assert_eq!(places.map(|place| place.x.0), [0, 10, 20]);
        assert_eq!(shelves.take(size(1, 1)), None);
        shelves.give_back(places[1], size(10, 16));
        assert_eq!(shelves.take(size(11, 16)), None);
        assert_eq!(shelves.take(size(10, 12)), Some(places[1]));
    }

    #[test]
    fn a_tile_larger_than_the_texture_has_no_room() {
        let mut shelves = Shelves::new(size(64, 64));
        assert_eq!(shelves.take(size(65, 1)), None);
        assert_eq!(shelves.take(size(1, 65)), None);
        assert_eq!(shelves.take(size(1, i32::MAX)), None);
        assert_eq!(shelves.take(size(64, 64)), Some(Point::default()));
    }
}
