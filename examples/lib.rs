//! Skaera's examples, one window each, built on the `skaera` crate as an app
//! would be. Run one with `cargo run -p skaera-examples --example <name>`:
//!
//! - `about`: an app's About dialog.
//! - `backdrop_blur`: frosted glass over busy art.
//! - `calendar`: a calendar window of sample events, with a sidebar, month,
//!   week and agenda, and cards and dialogs to add and change them.
//! - `collections`: 800 files as a grid, a list and a column view, a page
//!   of covers, and drag and drop.
//! - `controls`: buttons, the switch, the spinner, a progress bar and a
//!   toggle group.
//! - `dialogs`: toasts, a form dialog, alerts, a file conflict and the shortcuts dialog.
//! - `feedback`: feedback and identity: a banner,
//!   tooltips on icon buttons, avatars with status dots, badges and tags,
//!   progress rows in each state, and a status page.
//! - `game`: what a game's window asks for: the pointer held, the screen kept on,
//!   files of one type, and faces in a menu.
//! - `hdr`: HDR: the interface at SDR reference white, a PQ gradient and an
//!   HDR JPEG XL, to look at on an HDR display (`docs/hdr.md`).
//! - `header_bar`: a window with the widgets' frame and header bar.
//! - `hello`: the smallest app, a button that counts its clicks (the
//!   README shows it).
//! - `inputs`: entries, a password entry, a search
//!   bar opened by Ctrl+F or typing, checks and radios, a link, spin
//!   buttons, a scale, an expander row and circular buttons.
//! - `image_grid`: a benchmark of hundreds of pictures through `img()`.
//! - `menus`: menus and popovers: a menu button and its
//!   menu (shortcuts as key caps, checks, radios, a submenu), a sort menu,
//!   a split button, an account card, and a context menu, native or in
//!   the window.
//! - `navigation`: structure and navigation: a split view
//!   with its sidebar, view switchers, a navigation view, a clamp and a
//!   path bar, collapsing as the window narrows to a phone's width.
//! - `preferences`: preference groups, rows, a page and a dialog.
//! - `scroll_bench`: a benchmark timing frames while scrolling 600 covers
//!   and a list of 50,000 files.
//! - `tabs`: a strip of tabs to drag, throw and pull out into windows of
//!   their own.
//! - `text_input`: two text fields, plain and password.
//! - `window_shadow`: a client-side decorated window.
//!
//! The package has this empty library only because Cargo needs one target
//! that isn't an example.
