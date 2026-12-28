//! A window on a screen whose edges it keeps clear of: a phone's camera, home
//! bar and keyboard. The window is laid out in what's left, as if that were all
//! there is, and as it's drawn the backgrounds at its edges go on to the
//! screen's.

use super::scene::{Scene, Shift};
use crate::{Bounds, ContentMask, ScaledPixels, Size, point};

/// How far from the window's edge still counts as at it.
const AT_EDGE: f32 = 1.;

/// Where a window is on its screen.
struct Place {
    window: Bounds<ScaledPixels>,
    screen: Size<ScaledPixels>,
}

impl Place {
    /// `bounds`, moved to where the window is, with the edges `at` finds at the
    /// window's taken to the screen's.
    fn spread(&self, bounds: Bounds<ScaledPixels>, all: bool) -> Bounds<ScaledPixels> {
        let size = self.window.size;
        let at = |edge: f32, of: f32| all || (edge - of).abs() < AT_EDGE;
        let (left, top) = (bounds.left().0, bounds.top().0);
        let (right, bottom) = (bounds.right().0, bounds.bottom().0);
        let by = self.window.origin;
        let from = point(
            if at(left, 0.) { 0. } else { left + by.x.0 },
            if at(top, 0.) { 0. } else { top + by.y.0 },
        );
        let to = point(
            if at(right, size.width.0) { self.screen.width.0 } else { right + by.x.0 },
            if at(bottom, size.height.0) { self.screen.height.0 } else { bottom + by.y.0 },
        );
        Bounds::from_corners(from.map(ScaledPixels), to.map(ScaledPixels))
    }

    /// Whether it covers the whole window, as what dims it does.
    fn covered_by(&self, bounds: &Bounds<ScaledPixels>) -> bool {
        bounds.left().0 < AT_EDGE
            && bounds.top().0 < AT_EDGE
            && bounds.right().0 > self.window.size.width.0 - AT_EDGE
            && bounds.bottom().0 > self.window.size.height.0 - AT_EDGE
    }

    fn mask(&self, mask: &mut ContentMask<ScaledPixels>) {
        mask.bounds = self.spread(mask.bounds, self.covered_by(&mask.bounds));
        mask.corner_bounds = self.spread(mask.corner_bounds, self.covered_by(&mask.corner_bounds));
    }
}

impl Scene {
    /// What's drawn on a screen of `screen` for a window at `window` on it.
    /// Fills and blurs that reach the window's edge reach the screen's; words
    /// and pictures only move.
    pub fn spread(&self, window: Bounds<ScaledPixels>, screen: Size<ScaledPixels>) -> Scene {
        let place = Place { window, screen };
        let by = window.origin;
        let mut scene = Scene::default();
        macro_rules! reach {
            ($($list:ident),*) => {$(
                scene.$list = self.$list.clone();
                for it in &mut scene.$list {
                    it.bounds = place.spread(it.bounds, place.covered_by(&it.bounds));
                    place.mask(&mut it.content_mask);
                }
            )*};
        }
        macro_rules! shift {
            ($($list:ident),*) => {$(
                scene.$list = self.$list.clone();
                for it in &mut scene.$list {
                    it.shift(by);
                    it.content_mask.shift(by);
                }
            )*};
        }
        reach!(quads, backdrops);
        shift!(shadows, paths, underlines, monochrome_sprites, polychrome_sprites, surfaces);
        scene
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::{Quad, Scene};
    use crate::{Bounds, ContentMask, ScaledPixels, point, size};

    fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds::new(
            point(ScaledPixels(x), ScaledPixels(y)),
            size(ScaledPixels(width), ScaledPixels(height)),
        )
    }

    #[test]
    fn what_is_at_the_windows_edge_reaches_the_screens() {
        // 100 by 200, below a camera 20 high and above a keyboard 80 high.
        let window = at(0., 20., 100., 200.);
        let all = at(0., 0., 100., 200.);
        let spread = |bounds| {
            let quad = Quad {
                bounds,
                content_mask: ContentMask {
                    bounds: all,
                    corner_bounds: all,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = size(ScaledPixels(100.), ScaledPixels(300.));
            Scene::of_quads([quad]).spread(window, screen).quads[0].clone()
        };
        let background = spread(all);
        assert_eq!(background.bounds, at(0., 0., 100., 300.));
        assert_eq!(background.content_mask.bounds, at(0., 0., 100., 300.));
        // A header goes up under the camera, a sidebar both ways.
        assert_eq!(spread(at(0., 0., 100., 40.)).bounds, at(0., 0., 100., 60.));
        assert_eq!(spread(at(0., 0., 30., 200.)).bounds, at(0., 0., 30., 300.));
        // What dims the window and reaches past it covers the screen.
        assert_eq!(spread(at(-5., -5., 110., 210.)).bounds, at(0., 0., 100., 300.));
        // A button only moves, and so does a row half scrolled away.
        assert_eq!(spread(at(10., 50., 30., 20.)).bounds, at(10., 70., 30., 20.));
        assert_eq!(spread(at(0., -10., 100., 40.)).bounds, at(0., 10., 100., 40.));
    }
}
