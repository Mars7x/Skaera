//! Skaera's examples, one window each, built on the `skaera` crate as an app
//! would be. Run one with `cargo run -p skaera-examples --example <name>`:
//!
//! - `about`: an app's About dialog.
//! - `backdrop_blur`: frosted glass over busy art.
//! - `controls`: buttons, the switch, the spinner, a progress bar and a
//!   segmented control.
//! - `dialogs`: toasts, a form dialog, alerts, a file conflict and the shortcuts dialog.
//! - `feedback`: widget group c, feedback and identity: a banner,
//!   tooltips on icon buttons, avatars with status dots, badges and tags,
//!   progress rows in each state, and a status page.
//! - `hdr`: HDR: the interface at SDR reference white, a PQ gradient and an
//!   HDR JPEG XL, to look at on an HDR display (`docs/hdr.md`).
//! - `header_bar`: a window with the widgets' frame and header bar.
//! - `inputs`: widget group d, inputs: entries, a password entry, a search
//!   bar opened by Ctrl+F or typing, checks and radios, a link, spin
//!   buttons, a scale, an expander row and circular buttons.
//! - `image_grid`: a benchmark of hundreds of pictures through `img()`.
//! - `menus`: widget group b, menus and popovers: a menu button and its
//!   menu (shortcuts as key caps, checks, radios, a submenu), a sort menu,
//!   a split button, an account card, and a context menu, native or in
//!   the window.
//! - `navigation`: widget group a, structure and navigation: a split view
//!   with its sidebar, view switchers, a navigation view, a clamp and a
//!   path bar, collapsing as the window narrows to a phone's width.
//! - `preferences`: preference groups, rows, a page and a dialog.
//! - `text_input`: two text fields, plain and password.
//! - `window_shadow`: a client-side decorated window.
//!
//! The package has this empty library only because Cargo needs one target
//! that isn't an example.
