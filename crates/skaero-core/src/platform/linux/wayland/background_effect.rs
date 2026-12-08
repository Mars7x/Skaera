//! Skiff: the standard way to blur what's behind a window
//! (`ext-background-effect-v1`), as GNOME's Mutter offers it from 51 and
//! Plasma from 6.7. The bindings are made here from the protocol's own
//! file (`protocols/ext-background-effect-v1.xml`), as the
//! `wayland-protocols` this fork pins (0.31) predates it. Can go once the
//! fork moves to a `wayland-protocols` that has it (0.32). The copy's
//! `capability` enum isn't marked a bitfield, which would need the
//! `bitflags` crate: its one value is read as is, and Skiff asks for blur
//! without reading it.

#![allow(
    missing_docs,
    non_upper_case_globals,
    non_camel_case_types,
    unused_imports
)]
#![allow(clippy::all)]

use wayland_client;
use wayland_client::protocol::*;

pub mod __interfaces {
    use wayland_client::protocol::__interfaces::*;
    wayland_scanner::generate_interfaces!("protocols/ext-background-effect-v1.xml");
}
use self::__interfaces::*;

wayland_scanner::generate_client_code!("protocols/ext-background-effect-v1.xml");
