//! Someone's picture in a circle, or their initials on a colour of their
//! own, as libadwaita's `AdwAvatar`, with a dot in the corner for how they
//! are: [`Avatar`], [`Presence`].
//!
//! The picture comes through Skaera's image loader (decoded at the size
//! shown, in a sandboxed worker for a file); the initials show while it
//! loads, or if it can't. The initials' colour is one of the muted
//! accents, picked from the name, so a friend keeps one colour.
//!
//! Screen readers hear an image named by the person and how they are
//! ("juno, in game"): the status is never told by the dot's colour alone.
//! It takes no keyboard focus.

use crate::motion;
use crate::style::{ACCENTS, Style};
use skaera::prelude::*;
use skaera::{
    App, Div, FontWeight, Hsla, ImageSource, ObjectFit, SharedString, Stateful, Window, div, img,
    px, rgb,
};
use std::time::Duration;

/// How someone is, as the dot on their avatar shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Green.
    Online,
    /// Yellow.
    Away,
    /// Red: on, but not to be disturbed.
    Busy,
    /// The accent: playing a game.
    InGame,
    /// No dot, the avatar dimmed.
    Offline,
}

impl Presence {
    /// How it's said, after the name: "online", "in game".
    pub fn words(self) -> &'static str {
        match self {
            Presence::Online => "online",
            Presence::Away => "away",
            Presence::Busy => "do not disturb",
            Presence::InGame => "in game",
            Presence::Offline => "offline",
        }
    }

    /// The dot's colour, in `style`; none offline.
    pub fn colour(self, style: &Style) -> Option<Hsla> {
        match self {
            Presence::Online => Some(style.success),
            Presence::Away => Some(super::warning(style)),
            Presence::Busy => Some(style.error),
            Presence::InGame => Some(style.accent),
            Presence::Offline => None,
        }
    }
}

/// How faded an offline avatar is drawn.
const OFFLINE_OPACITY: f32 = 0.55;
/// How long a picture takes to fade in over the initials.
const LOAD: f32 = 0.2;

/// A person's avatar, `size` points across:
/// `Avatar::new("friend-juno", "juno", 36.).picture(source)
/// .presence(Presence::InGame)`.
#[derive(IntoElement)]
pub struct Avatar {
    id: SharedString,
    name: SharedString,
    size: f32,
    picture: Option<ImageSource>,
    presence: Option<Presence>,
    show_initials: bool,
    colour_key: Option<SharedString>,
    cutout: Option<Hsla>,
    decorative: bool,
}

impl Avatar {
    /// The avatar called `id` (unique in the window), of `name`, `size`
    /// points across (24 to 128 suit it).
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, size: f32) -> Self {
        Avatar {
            id: id.into(),
            name: name.into(),
            size,
            picture: None,
            presence: None,
            show_initials: true,
            colour_key: None,
            cutout: None,
            decorative: false,
        }
    }

    /// Their picture, through Skaera's image loader; the initials show
    /// until it's there.
    pub fn picture(mut self, source: impl Into<ImageSource>) -> Self {
        self.picture = Some(source.into());
        self
    }

    /// Their picture, if they have one.
    pub fn picture_opt(mut self, source: Option<impl Into<ImageSource>>) -> Self {
        self.picture = source.map(Into::into);
        self
    }

    /// How they are: a dot in the corner, or offline, dimmed.
    pub fn presence(mut self, presence: impl Into<Option<Presence>>) -> Self {
        self.presence = presence.into();
        self
    }

    /// Without a picture, initials (the default) or a person icon's
    /// colour alone.
    pub fn show_initials(mut self, show: bool) -> Self {
        self.show_initials = show;
        self
    }

    /// What picks the initials' colour, in place of the name: an account's
    /// id, so a renamed friend keeps theirs.
    pub fn colour_key(mut self, key: impl Into<SharedString>) -> Self {
        self.colour_key = Some(key.into());
        self
    }

    /// The colour behind the avatar, which the dot's ring is cut from: the
    /// page's by default.
    pub fn cutout(mut self, colour: Hsla) -> Self {
        self.cutout = Some(colour);
        self
    }

    /// Left out of what screen readers hear: the row it's in says who it
    /// is.
    pub fn decorative(mut self) -> Self {
        self.decorative = true;
        self
    }

    /// What screen readers call it: the name, and how they are.
    pub fn spoken(&self) -> SharedString {
        match self.presence {
            Some(presence) => format!("{}, {}", self.name, presence.words()).into(),
            None => self.name.clone(),
        }
    }

    pub fn build(self, style: &Style) -> Stateful<Div> {
        let spoken = self.spoken();
        let Avatar {
            id,
            name,
            size,
            picture,
            presence,
            show_initials,
            colour_key,
            cutout,
            decorative,
        } = self;
        let colour = colour_for(colour_key.as_deref().unwrap_or(&name));
        // It fades in once it's loaded (not with animations off).
        let picture = picture.map(|source| {
            img(source)
                .id(SharedString::from(format!("{id}-picture")))
                .absolute()
                .inset_0()
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .fade_in(
                    skaera::Animation::new(Duration::from_secs_f32(LOAD))
                        .with_easing(motion::ease_out),
                )
        });
        let dot = presence.and_then(|presence| presence.colour(style));
        // Under a picture, the initials' colour is a circle a point inside
        // the edge: filled to it, the two circles' soft edges let the light
        // colour show round the picture as a thin ring.
        let has_picture = picture.is_some();
        let behind_picture =
            has_picture.then(|| div().absolute().inset(px(1.)).rounded_full().bg(colour));
        let avatar = div()
            .id(id)
            .relative()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .when(!has_picture, |avatar| avatar.bg(colour))
            .children(behind_picture)
            .flex()
            .items_center()
            .justify_center()
            .text_color(skaera::black().opacity(0.78))
            .text_size(px((size * 0.36).round()))
            .font_family(style.font.clone())
            .font_weight(FontWeight::BOLD)
            .when(presence == Some(Presence::Offline), |avatar| {
                avatar.opacity(OFFLINE_OPACITY)
            })
            .when(show_initials, |avatar| avatar.child(initials(&name)))
            .children(picture)
            .when_some(dot, |avatar, dot| {
                // Whole points, and the ring a circle of its own rather
                // than a border, so the dot stays round and crisp small.
                let edge = (size * 0.3).round().clamp(8., 18.);
                let ring = edge + if size < 32. { 4. } else { 6. };
                avatar.child(
                    div()
                        .absolute()
                        .right(px(-(ring - edge) / 2. + size * 0.02))
                        .bottom(px(-(ring - edge) / 2. + size * 0.02))
                        .size(px(ring))
                        .rounded_full()
                        .bg(cutout.unwrap_or(style.main))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(edge)).rounded_full().bg(dot)),
                )
            });
        if decorative {
            avatar
        } else {
            avatar.role(skaera::Role::Image).aria_label(spoken)
        }
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// Up to two initials of `name`: its first two words' first letters
/// ("Harbour Light" is "HL"), or the first letter of a one-word name.
pub fn initials(name: &str) -> SharedString {
    let mut words = name
        .split(|c: char| c.is_whitespace() || c == '_' || c == '-' || c == '.')
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()));
    let first = words.next();
    let second = words.next();
    first
        .into_iter()
        .chain(second)
        .flat_map(char::to_uppercase)
        .collect::<String>()
        .into()
}

/// The initials' colour for `key`: one of the muted accents (not the grey
/// one), the same every time for the same key.
pub fn colour_for(key: &str) -> Hsla {
    // FNV-1a: stable from release to release, unlike the standard hasher.
    let hash = key.bytes().fold(0x811c9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
    });
    let hues = ACCENTS.len() - 1;
    rgb(ACCENTS[hash as usize % hues].dark).into()
}
