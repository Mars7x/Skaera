//! Skaero: what apps depend on.
//!
//! Everything in `skaero-core` is here at the same paths (`skaero::Window`,
//! `skaero::div`, `actions!`, `#[derive(IntoElement)]`, `#[skaero::test]`),
//! so the `skaero::...` paths the macros generate resolve in an app just as
//! they do inside the core. The widget set is at `skaero::widgets`.

pub use skaero_core::*;
pub use skaero_widgets as widgets;
