//! iOS's settings. None are read yet: the accent, motion, contrast and text
//! size are the [`Desktop`]'s own. Windows have no buttons, as an app is left with a swipe.

use super::Desktop;
use crate::window::ButtonLayout;
use skaera::App;
use std::sync::mpsc::{Receiver, sync_channel};

pub(super) fn request() -> Option<Receiver<Desktop>> {
    let (send, receive) = sync_channel(1);
    let desktop = Desktop {
        buttons: ButtonLayout::parse(":"),
        ..Desktop::default()
    };
    send.send(desktop).ok()?;
    Some(receive)
}

pub(super) fn follow(_cx: &mut App, _look: bool, _window: bool) {}
