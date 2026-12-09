//! A folder that opens while a drag rests on it, as Files' do (GTK's
//! spring-loaded locations): its fill rises from the foot as the drag
//! waits, then blinks twice before the folder opens with the drag going
//! on. The app times it (how long the drag has rested); this draws it.

use crate::style::Style;
use skaera::prelude::*;
use skaera::{Div, Hsla, div, px, relative};

/// The fill the countdown rises in, and the brighter one it blinks to:
/// the selection's grey, `lit` brightened (darkened, on the light
/// palette) a fifth of the way to the text colour.
pub fn spring_colour(lit: bool, style: &Style) -> Hsla {
    if lit {
        style.selected.blend(style.text.opacity(0.2))
    } else {
        style.selected
    }
}

/// The countdown on whatever the drag rests on (a place in a sidebar, a
/// folder's tile, a header button), `progress` of the way up (0 to 1), or
/// whole and `lit` while it blinks; rounded as what it fills is
/// (`radius`). Placed as a child of that relative element, under its
/// content. It speaks for nothing: the drop target does.
///
/// The rounded shape is drawn whole and cut off above the fill's level: a
/// shape only as tall as the fill, rounded to its own height, stood its
/// corners out past the curve of what it filled.
pub fn spring_fill(progress: f32, lit: bool, radius: f32, style: &Style) -> Div {
    let fill = if lit { 1. } else { progress.clamp(0., 1.) };
    let shape = div()
        .debug_selector(|| "drop-countdown-shape".into())
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(relative(1. / fill.max(0.001)))
        .rounded(px(radius))
        .bg(spring_colour(lit, style));
    div()
        .debug_selector(|| "drop-countdown".into())
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(relative(fill))
        .overflow_hidden()
        .when(fill > 0., |el| el.child(shape))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countdown_rises_in_the_selection_grey_and_blinks_brighter() {
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
            assert_eq!(spring_colour(false, &style), style.selected);
            let blink = skaera::Rgba::from(spring_colour(true, &style));
            let rest = skaera::Rgba::from(style.selected);
            // Neutral whatever the accent, and nearer the text colour.
            assert!((blink.r - blink.g).abs() < 1e-3 && (blink.g - blink.b).abs() < 1e-3);
            let text = skaera::Rgba::from(style.text);
            assert!((blink.r - text.r).abs() < (rest.r - text.r).abs());
        }
    }
}
