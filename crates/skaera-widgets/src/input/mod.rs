//! Inputs, the widgets for typing, choosing and setting numbers, in Skaera's
//! look:
//!
//! - [`Entry`] and [`PasswordEntry`]: the app's [`crate::TextInput`] in a
//!   filled pill with its label above; an error rings it in red with its
//!   message under it; a password entry has an eye and warns of Caps Lock.
//! - [`SearchEntry`] and [`SearchBar`]: search in a bar that slides down on
//!   Ctrl+F or as typing starts ([`search::typed`]), Escape emptying it and
//!   then closing it ([`search::escape`]).
//! - [`CheckButton`] (a rounded square, or a circle for a radio),
//!   [`CheckRow`] and [`RadioRow`].
//! - [`LinkButton`]: a link, opened through the desktop's portal.
//! - [`SpinButton`] and [`SpinRow`]: minus and plus either side of a
//!   number, on an [`Adjustment`].
//! - [`Scale`]: a fat pill with no knob, the fill its value.
//! - [`ExpanderRow`]: a row opening to more rows, with an optional switch.
//!
//! The rows for preference groups that hold a field, [`crate::EntryRow`]
//! and [`crate::PasswordEntryRow`], are with the other rows, in
//! [`crate::preferences`]; a circular button is [`crate::Button::circular`].
//!
//! Each works at a phone's width: fields and scales take the width they're
//! given, and rows keep their controls at their end. Choices fill in
//! place; nothing slides between them.

pub mod check;
pub mod entry;
pub mod expander;
pub mod link;
pub mod scale;
pub mod search;
pub mod spin;

#[cfg(test)]
mod tests;

pub use check::{CheckButton, CheckRow, CheckState, RadioRow};
pub use entry::{Entry, PasswordEntry, inline_error, label_above};
pub use expander::ExpanderRow;
pub use link::LinkButton;
pub use scale::Scale;
pub use search::{SearchBar, SearchDelay, SearchEntry, SearchSlide};
pub use spin::{Adjustment, SpinButton, SpinRow};
