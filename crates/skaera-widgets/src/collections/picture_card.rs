//! A picture on a card, with a name and a line under it: a game, a world, an
//! album. The card lights under the pointer, where it stays still. Pressing it
//! opens what it's of, and it sinks in under the press ([`press_in()`]). It can
//! hold one button of its own, for the thing most often done without opening
//! it (Play).
//!
//! From Cubby's library and Frogspawn's first page.

use super::press_in;
use crate::focus::Ring;
use crate::navigation::PictureSpot;
use crate::press::whole_light;
use crate::style::{Style, on_accent, radius, space, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, Hsla, Rgba, SharedString,
    Stateful, Window, black, canvas, div, fill, linear_color_stop, linear_gradient, px, relative,
    white,
};
use std::rc::Rc;

/// The shade over a picture with these corners, for white words on it to be
/// read: from nothing, `from` of the way down it, to `most` black at its foot.
///
/// It reaches a pixel past the picture. Rounded just as that is, both would be
/// half there along the corners, where the picture would shine out as a bright
/// line. So don't clip it to those corners either: round the picture itself.
pub fn picture_shade(corners: f32, from: f32, most: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let past = px(1. / window.scale_factor());
            let radius = if corners > 0. { px(corners) + past } else { px(0.) };
            let shade = linear_gradient(
                180.,
                linear_color_stop(black().opacity(0.), from),
                linear_color_stop(black().opacity(most), 1.),
            );
            window.paint_quad(fill(bounds.dilate(past), shade).corner_radii(radius));
        },
    )
    .absolute()
    .inset_0()
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Where the picture is.
enum Place {
    /// Across the card, this tall, over the words.
    Above(f32),
    /// Before the words, this wide and tall: for a narrow window, or a small
    /// picture.
    Beside(f32, f32),
    /// Over the whole card, which is this tall, behind the words. They keep
    /// off this share of its end.
    Behind(f32, f32),
}

/// A picture on a card that opens something.
pub struct PictureCard {
    id: SharedString,
    name: SharedString,
    description: Option<SharedString>,
    background: Option<AnyElement>,
    picture: Option<(AnyElement, Place)>,
    line: Option<AnyElement>,
    end: Option<AnyElement>,
    fill: Option<Hsla>,
    large: bool,
    heading: Option<usize>,
    ring: Option<Ring>,
    focus: Option<FocusHandle>,
    spot: Option<PictureSpot>,
    on_click: Option<ClickHandler>,
}

impl PictureCard {
    /// The room round the picture. The picture's corners are the card's less
    /// this, so that the two curves run side by side.
    pub const PADDING: f32 = 8.;
    /// Between the picture and the words.
    const GAP: f32 = 10.;
    /// A little more room under the words than round the picture.
    const FOOT: f32 = 4.;
    /// How much of white or black lights one with a colour of its own.
    const LIT: f32 = 0.12;

    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        PictureCard {
            id: id.into(),
            name: name.into(),
            description: None,
            background: None,
            picture: None,
            line: None,
            end: None,
            fill: None,
            large: false,
            heading: None,
            ring: None,
            focus: None,
            spot: None,
            on_click: None,
        }
    }

    /// Decorative artwork beneath the press feedback, clipped to the card.
    pub fn background(mut self, artwork: impl IntoElement) -> Self {
        self.background = Some(artwork.into_any_element());
        self
    }

    /// Its picture, across the card and `height` tall. It's held to the
    /// card's inner corners.
    pub fn picture(mut self, picture: impl IntoElement, height: f32) -> Self {
        self.picture = Some((picture.into_any_element(), Place::Above(height)));
        self
    }

    /// Its picture before the words rather than over them.
    pub fn picture_beside(
        mut self,
        picture: impl IntoElement,
        (width, height): (f32, f32),
    ) -> Self {
        let place = Place::Beside(width, height);
        self.picture = Some((picture.into_any_element(), place));
        self
    }

    /// Its picture over the whole card, `height` tall, and cut by its corners:
    /// something large that runs out of it at its end. The words are before
    /// it, with the button under them, and keep off the last `clear` of its
    /// width, a share of it. What there is of the picture under them should
    /// be nearly nothing.
    pub fn picture_behind(
        mut self,
        picture: impl IntoElement,
        height: f32,
        clear: f32,
    ) -> Self {
        self.picture = Some((picture.into_any_element(), Place::Behind(height, clear)));
        self
    }

    /// `style` for the button on it ([`PictureCard::end`]): its fill is seen
    /// through, as light as ever at rest, so that it goes lighter with the
    /// card under the pointer, and lighter still under it itself.
    pub fn inside(style: &Style) -> Style {
        let (card, fill) = (Rgba::from(style.inset), Rgba::from(style.fill));
        if style.high_contrast || card.a < 1. || fill.a < 1. {
            return style.clone();
        }
        // White or black over the card that comes out as the fill.
        let over = if style.light { 0. } else { 1. };
        let share = (fill.g - card.g) / (over - card.g);
        let mut inside = style.clone();
        let laid = |share: f32| skaera::hsla(0., 0., over, share.clamp(0., 1.));
        inside.fill = laid(share);
        // As far from its rest as any button's, on a card that's lit already.
        let lit = Rgba::from(style.on(style.inset).hover).g;
        let step = |to: Hsla| laid(share + (Rgba::from(to).g - fill.g) / (over - lit));
        inside.window_button_hover = step(style.window_button_hover);
        inside.window_button_pressed = step(style.window_button_pressed);
        inside
    }

    /// What's under the name, small and muted.
    pub fn line(mut self, line: impl IntoElement) -> Self {
        self.line = Some(line.into_any_element());
        self
    }

    /// A button at the end of the words. Under the pointer it lights, and
    /// the card stays lit.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    /// The one on the page that matters most, such as what was played last: a
    /// larger name, and more room round the words.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Its name is a heading of this level, for a screen reader.
    pub fn heading(mut self, level: usize) -> Self {
        self.heading = Some(level);
        self
    }

    /// `style` for the button on a card with a colour of its own
    /// ([`PictureCard::fill`]), with the card's words. It's darker than that
    /// under white ones and lighter under black, so they're read better, and
    /// not worse, as it lights.
    pub fn inside_of(fill: impl Into<Hsla>, style: &Style) -> Style {
        let mut inside = style.clone();
        inside.text = Self::ink(fill.into());
        let steps = match inside.text == white() {
            true => [0.24, 0.34, 0.42],
            false => [0.28, 0.42, 0.54],
        };
        let [rest, hover, pressed] = steps.map(|step| Self::under(inside.text).opacity(step));
        inside.fill = rest;
        inside.window_button_hover = hover;
        inside.window_button_pressed = pressed;
        inside
    }

    /// What makes words in `ink` read better, laid under them.
    fn under(ink: Hsla) -> Hsla {
        if ink == white() { black() } else { white() }
    }

    /// Words on that colour: white or black, whichever is read best.
    fn ink(fill: Hsla) -> Hsla {
        let parts = Rgba::from(fill);
        let whole = |part: f32| (part * 255.).round() as u32;
        on_accent(whole(parts.r) << 16 | whole(parts.g) << 8 | whole(parts.b))
    }

    /// The card's own colour, such as one from its picture. Its words are
    /// white or black, whichever is read best on that.
    pub fn fill(mut self, fill: impl Into<Hsla>) -> Self {
        self.fill = Some(fill.into());
        self
    }

    /// What a screen reader says after the name.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The window's focus ring, round the card while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The app's own handle for its focus.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Where a page grows out of the whole card
    /// ([`PictureCard::picture_behind`]), its light goes with it.
    pub fn grows_from(mut self, spot: &PictureSpot) -> Self {
        self.spot = Some(spot.clone());
        self
    }

    /// Opens what it's of. Without this, it's only looked at.
    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }

    /// As wide as what it's in.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<skaera::Div> {
        let part = |part: &str| ElementId::Name(format!("{}-{part}", self.id).into());
        let id = ElementId::Name(self.id.clone());
        let selector = self.id.clone();
        let ink = self.fill.map(Self::ink);
        let fill = self.fill.unwrap_or(style.inset);
        let opens = self.on_click.is_some();
        // As light a step as on grey would leave little of a bright colour.
        let hover = match ink {
            Some(ink) => Self::under(ink).opacity(Self::LIT),
            None => style.on(fill).hover,
        };
        let light = format!("{}-lit", self.id);
        let (lit, over) = whole_light(light, hover, radius::SURFACE, self.spot);
        let over = opens.then_some(over);
        // What's pressed lies under the rest, not round it: a button within a
        // button is one that a screen reader can't reach.
        let press = div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .absolute()
            .inset_0()
            .rounded(px(radius::SURFACE))
            .when(opens, |press| {
                press.role(skaera::Role::Button).aria_label(self.name.clone())
            })
            .when_some(self.description, |press, said| press.aria_description(said))
            .when_some(self.on_click, |press, click| {
                press
                    .child(lit)
                    .tab_index(0)
                    .on_click(move |event, window, cx| click(event, window, cx))
            });
        // The keyboard passes one that opens nothing by.
        let (ring, focus) = match opens {
            true => (self.ring, self.focus),
            false => (None, None),
        };
        let press = match (ring, focus) {
            (Some(ring), Some(focus)) => {
                let marker = ring.marker(id, radius::SURFACE, Some(focus.clone()));
                press.track_focus(&focus).child(marker)
            }
            // `control` makes what it's given `relative`, so it has a place
            // of its own to fill.
            (Some(ring), None) => {
                let press = press.relative().size_full();
                let press = ring.control(press, id, radius::SURFACE, cx);
                div().id(part("press")).absolute().inset_0().child(press)
            }
            (None, Some(focus)) => press.track_focus(&focus),
            (None, None) => press,
        };
        let beside = matches!(self.picture, Some((_, Place::Beside(..))));
        let behind = match self.picture {
            Some((_, Place::Behind(height, clear))) => Some((height, clear)),
            _ => None,
        };
        let picture = self.picture.map(|(picture, place)| {
            let shown = div().overflow_hidden().child(picture);
            let held = |shown: skaera::Div| {
                shown.relative().flex_none().rounded(px(radius::SURFACE - Self::PADDING))
            };
            match place {
                Place::Above(height) => held(shown).w_full().h(px(height)),
                Place::Beside(width, height) => held(shown).w(px(width)).h(px(height)),
                Place::Behind(..) => shown.absolute().inset_0().rounded(px(radius::SURFACE)),
            }
        });
        let (named, lined, weight) = match (self.large, behind) {
            (true, Some(_)) => (text::TITLE_1, text::BODY, FontWeight::SEMIBOLD),
            (true, None) => (text::TITLE_3, text::BODY, FontWeight::SEMIBOLD),
            (_, Some(_)) => (text::TITLE_4, text::SECONDARY, FontWeight::SEMIBOLD),
            _ => (text::BODY, text::SECONDARY, FontWeight::MEDIUM),
        };
        let name = div()
            .id(part("name"))
            .when_some(self.heading, |name, level| {
                let name = name.role(skaera::Role::Heading).aria_level(level);
                name.aria_label(self.name.clone())
            })
            .truncate()
            .text_size(named.px())
            .line_height(named.line_px())
            .font_weight(weight)
            .child(self.name.clone());
        let words = div()
            .when(behind.is_none(), |words| words.flex_1())
            .min_w_0()
            .when_some(ink, |words, ink| words.text_color(ink))
            .child(name)
            .children(self.line.map(|line| {
                div()
                    .text_size(lined.px())
                    .line_height(lined.line_px())
                    .font_weight(FontWeight::NORMAL)
                    .text_color(ink.map_or(style.muted, |ink| ink.opacity(0.86)))
                    .child(line)
            }));
        let end = self.end.map(|end| div().flex_none().block_mouse_except_scroll().child(end));
        let (under, within) = match behind {
            Some(_) => (picture, None),
            None => (None, picture),
        };
        let edge = if self.large { space::XL } else { space::L };
        let inside = match behind {
            // As tall as the card, or taller where the words are large.
            Some((height, clear)) => div()
                .relative()
                .flex()
                .flex_col()
                .items_start()
                .justify_between()
                .gap(px(space::S))
                .min_h(px(height))
                .p(px(edge))
                .child(words.w_full().pr(relative(clear)))
                .children(end),
            None => {
                let foot = div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .min_w_0()
                    .px(px(if self.large { 8. } else { 2. }))
                    .when(beside, |foot| foot.flex_1())
                    .child(words)
                    .children(end);
                div()
                    .flex()
                    .gap(px(Self::GAP))
                    .p(px(Self::PADDING))
                    .map(|inside| match beside {
                        true => inside.items_center(),
                        false => inside.flex_col().pb(px(Self::PADDING + Self::FOOT)),
                    })
                    .children(within)
                    .child(foot)
            }
        };
        let card = div()
            .relative()
            .w_full()
            .rounded(px(radius::SURFACE))
            .bg(fill)
            .children(self.background.map(|art| div().absolute().inset_0().rounded(px(radius::SURFACE)).overflow_hidden().child(art)))
            .child(press)
            .children(under)
            .child(inside)
            .children(over);
        div()
            .id(part("card"))
            .w_full()
            .child(press_in(part("press-in"), card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Button, init};
    use skaera::{Context, Modifiers, Render, Role, TestAppContext};
    use std::cell::Cell;

    /// The button on a card looks as it does anywhere, till the card lights.
    #[test]
    fn the_button_on_it_is_as_light_as_any_at_rest() {
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
            let (card, over) = (Rgba::from(style.inset), PictureCard::inside(&style).fill);
            let on = |card: Rgba| Rgba::from(over).g * over.a + card.g * (1. - over.a);
            assert!((on(card) - Rgba::from(style.fill).g).abs() < 0.003);
            let lit = Rgba::from(style.on(style.inset).hover);
            assert_eq!(on(lit) > lit.g, !light, "it still stands out");
            // And lights itself, on a card that's lit already.
            let inside = PictureCard::inside(&style);
            let laid = |over: Hsla| Rgba::from(over).g * over.a + lit.g * (1. - over.a);
            let steps = [inside.fill, inside.window_button_hover, inside.window_button_pressed];
            let [rest, hover, pressed] = steps.map(laid);
            assert!((hover - rest).abs() > 0.04 && (pressed - hover).abs() > 0.02);
            assert_eq!(hover > rest, !light);
        }
    }

    #[test]
    fn words_on_its_own_colour_are_read() {
        let ink = |fill: u32| PictureCard::ink(skaera::rgb(fill).into());
        assert_eq!(ink(0x1c71d8), skaera::white());
        assert!(ink(0xf0c020).l < 0.2);
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        let inside = PictureCard::inside_of(skaera::rgb(0xf0c020), &style);
        assert_eq!(inside.text, ink(0xf0c020));
    }

    #[test]
    fn words_on_its_button_are_read_better_as_it_lights() {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        let whole = |colour: Rgba| {
            let part = |part: f32| (part * 255.).round() as u32;
            part(colour.r) << 16 | part(colour.g) << 8 | part(colour.b)
        };
        for hue in (0..360).step_by(5) {
            for lightness in [0.35, 0.5, 0.65] {
                let fill = skaera::hsla(hue as f32 / 360., 0.9, lightness, 1.);
                let inside = PictureCard::inside_of(fill, &style);
                let words = whole(inside.text.into());
                let lit = PictureCard::under(inside.text).opacity(PictureCard::LIT);
                let card = Rgba::from(fill).blend(lit.into());
                let read = |on: Rgba| crate::style::apca(words, whole(on)).abs();
                assert!(read(fill.into()) < read(card), "{hue} {lightness}");
                let rest = read(Rgba::from(fill).blend(inside.fill.into()));
                let hover = read(card.blend(inside.window_button_hover.into()));
                let pressed = read(card.blend(inside.window_button_pressed.into()));
                assert!(read(card) < rest, "{hue} {lightness}");
                assert!(rest < hover && hover < pressed, "{hue} {lightness}");
            }
        }
    }

    #[derive(Default)]
    struct Shelf {
        ring: Ring,
        opened: Rc<Cell<usize>>,
        played: Rc<Cell<usize>>,
        beside: bool,
        behind: bool,
    }

    impl Render for Shelf {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.ring.begin();
            let style = cx.global::<Style>().clone();
            let (opened, played) = (self.opened.clone(), self.played.clone());
            let play = Button::new("play")
                .label("Play")
                .on_click(move |_, _, _| played.set(played.get() + 1))
                .build(&style);
            let picture = || div().debug_selector(|| "picture".into()).size_full();
            let card = PictureCard::new("pond", "Pond");
            let card = match self.beside {
                _ if self.behind => card.picture_behind(picture(), 124., 0.4),
                true => card.picture_beside(picture(), (64., 48.)),
                false => card.picture(picture(), 100.),
            };
            let card = card
                .line("Played today")
                .description("A world")
                .end(div().debug_selector(|| "end".into()).child(play))
                .focus_ring(&self.ring)
                .on_click(move |_, _, _| opened.set(opened.get() + 1));
            div()
                .size_full()
                .child(div().w(px(216.)).child(card.build(&style, cx)))
        }
    }

    fn shelf(
        beside: bool,
        cx: &mut TestAppContext,
    ) -> (skaera::Entity<Shelf>, &mut skaera::VisualTestContext) {
        cx.update(|cx| {
            init(cx, crate::Desktop::default());
            cx.set_animations_enabled(false);
        });
        cx.add_window_view(move |_, _| Shelf {
            beside,
            ..Shelf::default()
        })
    }

    #[skaera::test]
    fn the_card_opens_and_its_button_does_not(cx: &mut TestAppContext) {
        let (shelf, window) = shelf(false, cx);
        let counts = |window: &mut skaera::VisualTestContext| {
            window.update(|_, cx| {
                let shelf = shelf.read(cx);
                (shelf.opened.get(), shelf.played.get())
            })
        };
        let picture = window.debug_bounds("picture").unwrap();
        window.simulate_click(picture.center(), Modifiers::default());
        assert_eq!(counts(window), (1, 0));
        let end = window.debug_bounds("end").unwrap();
        window.simulate_click(end.center(), Modifiers::default());
        assert_eq!(counts(window), (1, 1));
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
        let node = window.a11y_focused().unwrap();
        assert_eq!((node.role(), node.label()), (Role::Button, Some("Pond")));
        window.simulate_keystrokes("enter");
        assert_eq!(counts(window), (2, 1));
    }

    #[skaera::test]
    fn the_card_stays_lit_with_the_pointer_on_its_button(cx: &mut TestAppContext) {
        let (_, window) = shelf(false, cx);
        let lit = |window: &mut skaera::VisualTestContext| {
            window.run_until_parked();
            window.update(|window, cx| {
                let style = cx.global::<Style>();
                let hover = style.on(style.inset).hover;
                let mut fills = window.rendered_scene().fills();
                fills.any(|(_, colour)| colour == hover)
            })
        };
        let lit_at = |at, window: &mut skaera::VisualTestContext| {
            window.simulate_mouse_move(at, None, Modifiers::default());
            lit(window)
        };
        let away = skaera::point(px(210.), px(400.));
        assert!(!lit_at(away, window));
        for part in ["picture", "end"] {
            let at = window.debug_bounds(part).unwrap().center();
            assert!(lit_at(at, window), "over the {part}");
        }
        assert!(!lit_at(away, window));
    }

    #[skaera::test]
    fn the_picture_fills_the_card_or_is_beside_the_words(cx: &mut TestAppContext) {
        let (_, window) = shelf(false, cx);
        let card = window.debug_bounds("pond").unwrap();
        let picture = window.debug_bounds("picture").unwrap();
        assert_eq!(card.size.width, px(216.));
        assert_eq!(picture.size, skaera::size(px(200.), px(100.)));
        let (_, window) = self::shelf(true, window);
        let picture = window.debug_bounds("picture").unwrap();
        assert_eq!(picture.size, skaera::size(px(64.), px(48.)));
        let end = window.debug_bounds("end").unwrap();
        assert!(end.right() <= px(216. - PictureCard::PADDING));
        assert!(end.left() > picture.right());
    }

    #[skaera::test]
    fn a_picture_behind_the_words_fills_the_card(cx: &mut TestAppContext) {
        cx.update(|cx| init(cx, crate::Desktop::default()));
        let (shelf, window) = cx.add_window_view(|_, _| Shelf {
            behind: true,
            ..Shelf::default()
        });
        window.run_until_parked();
        let card = window.debug_bounds("pond").unwrap();
        assert_eq!(card.size, skaera::size(px(216.), px(124.)));
        assert_eq!(window.debug_bounds("picture"), Some(card));
        // The button is under the words, as far from the one edge as the other.
        let end = window.debug_bounds("end").unwrap();
        assert_eq!(end.left() - card.left(), px(space::L));
        assert_eq!(card.bottom() - end.bottom(), px(space::L));
        // A press on the picture opens the card, and one on the button doesn't.
        let at = card.top_right() + skaera::point(px(-30.), px(30.));
        window.simulate_click(at, Modifiers::default());
        window.simulate_click(end.center(), Modifiers::default());
        shelf.read_with(window, |shelf, _| {
            assert_eq!((shelf.opened.get(), shelf.played.get()), (1, 1));
        });
    }

    /// A large one that opens nothing.
    #[derive(Default)]
    struct Top(Ring);

    impl Render for Top {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let end = div().debug_selector(|| "end".into()).size(px(40.));
            self.0.begin();
            let card = PictureCard::new("top", "Pond").large().heading(1).focus_ring(&self.0);
            let card = card.picture(div(), 100.).line("Played today").end(end);
            div().w(px(300.)).child(card.build(&style, cx))
        }
    }

    #[skaera::test]
    fn a_large_one_that_opens_nothing_is_no_button(cx: &mut TestAppContext) {
        cx.update(|cx| init(cx, crate::Desktop::default()));
        let (_, window) = cx.add_window_view(|_, _| Top::default());
        window.run_until_parked();
        let card = window.debug_bounds("top").unwrap();
        let end = window.debug_bounds("end").unwrap();
        // The words are taller than what's beside them.
        assert!(card.size.height > px(100. + 40. + PictureCard::PADDING * 2.));
        assert_eq!(card.right() - end.right(), px(PictureCard::PADDING + 8.));
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
        assert!(window.a11y_focused().is_none_or(|node| node.role() != Role::Button));
        assert!(window.update(|window, cx| window.focused(cx).is_none()), "Tab passes it by");
    }

    /// Cards down a page that scrolls.
    struct Page(skaera::Entity<Shelf>, skaera::ScrollHandle);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.1)
                .child(div().h(px(300.)).flex_none().child(self.0.clone()))
                .child(div().h(px(3000.)).flex_none())
        }
    }

    #[skaera::test]
    fn a_page_scrolls_with_the_pointer_on_its_button(cx: &mut TestAppContext) {
        cx.update(|cx| init(cx, crate::Desktop::default()));
        let scroll = skaera::ScrollHandle::new();
        let handle = scroll.clone();
        let (_, window) = cx.add_window_view(|_, cx| Page(cx.new(|_| Shelf::default()), handle));
        window.run_until_parked();
        let at = window.debug_bounds("end").unwrap().center();
        window.simulate_mouse_move(at, None, Modifiers::default());
        window.simulate_event(skaera::ScrollWheelEvent {
            position: at,
            delta: skaera::ScrollDelta::Pixels(skaera::point(px(0.), px(-40.))),
            ..Default::default()
        });
        window.run_until_parked();
        assert!(scroll.offset().y < px(0.), "{:?}", scroll.offset());
    }
}
