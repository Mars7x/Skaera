//! iOS's settings. None are read yet: the accent, motion, contrast and text
//! size are the [`Desktop`]'s own.

use super::Desktop;
use skaera::App;
use std::sync::mpsc::Receiver;

pub(super) fn request() -> Option<Receiver<Desktop>> {
    None
}

pub(super) fn follow(_cx: &mut App, _look: bool, _window: bool) {}
