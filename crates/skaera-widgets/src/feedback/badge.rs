//! Small pills beside text: a [`Badge`] with a count, and a [`Tag`] with a
//! word or two (a sale, a file type, a state), tinted by what it sorts.
//!
//! Both sit beside text, never over a game's cover. A file's type can sit
//! on its picture ([`Tag::over_picture`]), drawn to read there. Neither takes the keyboard. Given an id, each is a
//! label screen readers hear; without one it's drawn only, for a row or
//! tab that carries its count or words itself (in its description).

use crate::icons::icon;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, Div, ElementId, FontWeight, Hsla, Pixels, Rgba, SharedString, Window,
    canvas, div, px, quad, size, transparent_black,
};

/// How high a badge is.
pub const BADGE_HEIGHT: f32 = 20.;
/// How high a tag is.
pub const TAG_HEIGHT: f32 = 22.;
/// The most a badge counts to; more shows as "99+".
pub const MOST: usize = 99;

/// A count in a neutral pill: what waits behind a tab or a sidebar row.
/// Neutral, never the accent: the count says it, not its colour.
#[derive(IntoElement)]
pub struct Badge {
    count: usize,
    on_fill: bool,
    id: Option<ElementId>,
    label: Option<SharedString>,
}

impl Badge {
    pub fn new(count: usize) -> Self {
        Badge {
            count,
            on_fill: false,
            id: None,
            label: None,
        }
    }

    /// What it shows: the count, or "99+" past [`MOST`].
    pub fn text(count: usize) -> SharedString {
        if count > MOST {
            format!("{MOST}+").into()
        } else {
            count.to_string().into()
        }
    }

    /// It sits on a fill (a chosen tab's), so it's a step stronger to
    /// stand apart from it.
    pub fn on_fill(mut self, on_fill: bool) -> Self {
        self.on_fill = on_fill;
        self
    }

    /// The id screen readers know it by, unique in the window: without
    /// one it's drawn only.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// What screen readers hear in place of the bare count: "3 unread".
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn build(self, style: &Style) -> Div {
        let shown = Badge::text(self.count);
        let node = self.id.map(|id| {
            div()
                .id(id)
                .absolute()
                .inset_0()
                .role(skaera::Role::Label)
                .aria_label(self.label.unwrap_or_else(|| shown.clone()))
        });
        div()
            .relative()
            .flex_none()
            .min_w(px(BADGE_HEIGHT))
            .h(px(BADGE_HEIGHT))
            .px(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::style::radius::SMALL))
            .bg(if self.on_fill {
                style.selected
            } else {
                style.fill
            })
            .text_color(if self.on_fill {
                style.text
            } else {
                style.muted
            })
            .text_size(text::CAPTION.px())
            .line_height(text::CAPTION.line_px())
            .font_weight(FontWeight::SEMIBOLD)
            .child(shown)
            .children(node)
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

/// What a tag's tint sorts it as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagTone {
    /// Grey: plain text files, "Free".
    #[default]
    Neutral,
    /// The accent's tint: a sale, pictures, "Update ready".
    Accent,
    /// Green: done, "Installed".
    Success,
    /// Yellow: archives, something to look at.
    Warning,
    /// Red: documents in PDF, something wrong.
    Error,
}

impl TagTone {
    /// The tone a file of type `extension` (without its dot, any case) is
    /// tagged in: documents red, pictures and video the accent, archives
    /// yellow, the rest grey.
    pub fn for_extension(extension: &str) -> TagTone {
        match extension.to_ascii_lowercase().as_str() {
            "pdf" | "doc" | "docx" | "odt" | "rtf" | "epub" => TagTone::Error,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "jxl" | "avif" | "heic" | "heif" | "svg"
            | "tif" | "tiff" | "bmp" | "raw" | "mp4" | "mkv" | "webm" | "mov" | "avi" => {
                TagTone::Accent
            }
            "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "iso" => {
                TagTone::Warning
            }
            _ => TagTone::Neutral,
        }
    }

    /// Its fill and its text, in `style`.
    pub fn colours(self, style: &Style) -> (Hsla, Hsla) {
        let tint = |colour: Hsla, light: f32, dark: f32| {
            colour.opacity(if style.light { light } else { dark })
        };
        match self {
            TagTone::Neutral => (style.fill, style.muted),
            TagTone::Accent => (tint(style.accent, 0.15, 0.22), accent_text(style)),
            TagTone::Success => (tint(style.success, 0.14, 0.2), super::success_text(style)),
            TagTone::Warning => {
                let warning = super::warning(style);
                (tint(warning, 0.16, 0.18), warning)
            }
            TagTone::Error => (tint(style.error, 0.1, 0.16), style.error),
        }
    }
}

/// The accent as text on the accent's tint: lighter than the accent on the
/// dark palette, darker on the light one, so it reads.
pub fn accent_text(style: &Style) -> Hsla {
    let mut colour = style.accent;
    colour.l = if style.light {
        (colour.l - 0.08).max(0.)
    } else {
        (colour.l + 0.12).min(1.)
    };
    colour
}

/// A word or two in a tinted pill: a sale ("-40%") beside a price, a file's
/// type ("PDF"), a state ("Installed").
#[derive(IntoElement)]
pub struct Tag {
    text: SharedString,
    tone: TagTone,
    icon: Option<SharedString>,
    id: Option<ElementId>,
    label: Option<SharedString>,
    max_width: Option<f32>,
    over_picture: Option<Hsla>,
    indicator: Option<Hsla>,
}

/// The words of a tag over a picture, in both themes: its fill is a dark
/// tint whatever the picture, so they stay light.
pub const PICTURE_TEXT: u32 = 0xf0f0f0;

/// A tag's fill over a picture, for one in `colour`: the colour darkened
/// to a little over a third, nearly opaque, so light words read on it
/// over a light photo and a dark one alike.
pub fn picture_fill(colour: impl Into<Hsla>) -> Hsla {
    let colour = Rgba::from(colour.into());
    Hsla::from(Rgba {
        r: colour.r * 0.36,
        g: colour.g * 0.36,
        b: colour.b * 0.36,
        a: 0.90,
    })
}

/// Where a tag over a picture has its fill, within its layout `bounds` at
/// `scale` device pixels to a point: a whole number of device pixels
/// across and down, starting exactly where it's laid out (inset a pixel).
/// Rounded to whole pixels where it lies, a fractional width gave its two
/// ends different edges; snapped onto whole pixels, it stepped a pixel at
/// a time as a press scaled its picture.
pub(crate) fn picture_bounds(bounds: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
    let down = |v: Pixels| px((f32::from(v) * scale).floor() / scale);
    Bounds::new(
        bounds.origin,
        size(down(bounds.size.width), down(bounds.size.height)),
    )
    .inset(px(1. / scale))
}

impl Tag {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Tag {
            text: text.into(),
            tone: TagTone::Neutral,
            icon: None,
            id: None,
            label: None,
            max_width: None,
            over_picture: None,
            indicator: None,
        }
    }

    /// A sale beside a price ("-40%"), in the accent's tint. Screen readers
    /// hear "40% off" unless told otherwise.
    pub fn sale(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        let spoken = format!("{} off", text.trim_start_matches(['-', '−']));
        Tag::new(text).tone(TagTone::Accent).label(spoken)
    }

    /// A file's type by its extension ("pdf" shows as "PDF"), tinted by
    /// [`TagTone::for_extension`].
    pub fn file_type(extension: &str) -> Self {
        Tag::new(extension.to_uppercase()).tone(TagTone::for_extension(extension))
    }

    pub fn tone(mut self, tone: TagTone) -> Self {
        self.tone = tone;
        self
    }

    /// A small icon before its words: a tick on "Installed".
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// The id screen readers know it by, unique in the window: without
    /// one it's drawn only.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The widest it's drawn: longer words end in an ellipsis.
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// What screen readers hear in place of its words.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Drawn to read over a picture, as [`crate::CheckButton::over_picture`]
    /// is: a file's type on its thumbnail. Its fill is a dark tint of
    /// `colour` (the type's own; [`picture_fill`]) under light words
    /// ([`PICTURE_TEXT`]), the same in both themes, and a whole number of
    /// pixels wide in its exact place, so it moves smoothly with a picture
    /// a press scales.
    pub fn over_picture(mut self, colour: impl Into<Hsla>) -> Self {
        self.over_picture = Some(colour.into());
        self
    }

    /// A status dot in `colour` before its words
    /// ([`crate::feedback::status_dot`]): what's going on now. The words must
    /// say the same.
    pub fn indicator(mut self, colour: impl Into<Hsla>) -> Self {
        self.indicator = Some(colour.into());
        self
    }

    pub fn build(self, style: &Style) -> Div {
        let dot = self.indicator.map(|colour| {
            super::status_dot(SharedString::from(format!("{}-indicator", self.text)), colour)
        });
        let over = self.over_picture.map(picture_fill);
        let (fill, ink) = match over {
            Some(fill) => (fill, Hsla::from(skaera::rgb(PICTURE_TEXT))),
            None => self.tone.colours(style),
        };
        let text = self.text.clone();
        let node = self.id.map(|id| {
            div()
                .id(id)
                .absolute()
                .inset_0()
                .role(skaera::Role::Label)
                .aria_label(self.label.unwrap_or(text))
        });
        div()
            .relative()
            .flex_none()
            .h(px(TAG_HEIGHT))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(5.))
            .map(|tag| match over {
                None => tag.rounded(px(crate::style::radius::SMALL)).bg(fill),
                Some(fill) => tag.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let bounds = picture_bounds(bounds, window.scale_factor());
                            window.paint_quad(quad(
                                bounds,
                                px(crate::style::radius::SMALL),
                                fill,
                                px(0.),
                                transparent_black(),
                                BorderStyle::default(),
                            ));
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
            })
            .text_color(ink)
            .text_size(text::CAPTION.px())
            .line_height(text::CAPTION.line_px())
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .when_some(self.max_width, |tag, width| tag.max_w(px(width)))
            .children(dot)
            .children(self.icon.map(|name| icon(name, 12.).text_color(ink)))
            .child(div().min_w_0().truncate().child(self.text))
            .children(node)
    }
}

impl RenderOnce for Tag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}
