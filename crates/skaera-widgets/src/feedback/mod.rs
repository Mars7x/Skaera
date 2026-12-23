//! Feedback and identity, the widgets for saying how things stand and who
//! someone is: [`StatusPage`] (a page with nothing to show, or that couldn't
//! load), [`Banner`] (a floating pill with news and a button), [`Tooltip`]
//! (what an icon button does, on hover or keyboard focus), [`HoverStatus`]
//! (what's under the pointer, at the page's foot), [`Avatar`] (a picture or
//! initials, with a status dot), [`Badge`] and [`Tag`] (counts, sales, file
//! types), [`StatusIndicator`] (a coloured dot before words: someone's
//! presence on a status button) and [`ProgressRow`] (work under way in a
//! boxed list).
//!
//! Each works at a phone's width: a status page's words wrap in a
//! narrower column, a banner's button drops under its words, and a
//! progress row's detail goes under its title.
//!
//! None of them says anything by colour alone: an avatar's status is in
//! its name too, a failed row says why in words, and a tag's colour only
//! sorts what its words already say.

pub mod avatar;
pub mod badge;
pub mod banner;
pub mod hover_status;
pub mod progress_row;
pub mod status_indicator;
pub mod status_page;
pub mod tooltip;

#[cfg(test)]
mod tests;

pub use avatar::{Avatar, Presence};
pub use badge::{Badge, Tag, TagTone};
pub use banner::{Banner, BannerKind};
pub use hover_status::HoverStatus;
pub use progress_row::{ProgressRow, ProgressState};
pub use status_indicator::{StatusIndicator, status_dot};
pub use status_page::StatusPage;
pub use tooltip::Tooltip;

use crate::style::Style;
use skaera::{Hsla, rgb};

/// The warning colour, for a banner's or a tag's warning: yellow, darkened on
/// the light palette so it reads as text.
pub fn warning(style: &Style) -> Hsla {
    if style.light {
        rgb(0x8a5a00).into()
    } else {
        rgb(0xe5a50a).into()
    }
}

/// The success colour as text: a tag's "Installed", a row that's done. The
/// palette's own success colour is a fill; this one reads on the page.
pub fn success_text(style: &Style) -> Hsla {
    if style.light {
        rgb(0x1c7a4f).into()
    } else {
        rgb(0x57c48a).into()
    }
}
