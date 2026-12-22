# Licensing

Skaera's own code is MIT OR Apache-2.0. Code that came from elsewhere keeps
its upstream licence, and changes to it are offered under that licence.

| Directory | Upstream | Licence |
| --- | --- | --- |
| `crates/skaera-core/` | crates.io `gpui` 0.2.2 (zed-industries/zed `69e2130`, `crates/gpui`) | Apache-2.0 (`crates/skaera-core/LICENSE-APACHE`, `LICENSE-APACHE`) |
| `crates/skaera-wayland/`, `crates/skaera-render/` | moved out of `skaera-core` (gpui's `platform/linux/` and `platform/blade/`) | Apache-2.0 (each crate's `LICENSE-APACHE`), as `skaera-core` |
| `vendor/blade-graphics/` | crates.io `blade-graphics` 0.7.0 (kvark/blade `896b1cc`) | MIT (`LICENSE-MIT`) |
| `vendor/kbvm/` | crates.io `kbvm` 0.2.0 (mahkoh/kbvm `c590a12`) | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `vendor/taffy/` | crates.io `taffy` 0.9.0 (DioxusLabs/taffy `599b1b7`) | MIT (`vendor/taffy/LICENSE.md`) |
| `crates/skaera-macros/`, and in `crates/skaera-core/src/util/` `collections.rs`, `refineable.rs`, `sum_tree/`, `helpers.rs` and `arc_cow.rs` | crates.io `gpui-macros`, `gpui_collections`, `gpui_derive_refineable`, `gpui_refineable`, `gpui_sum_tree`, `gpui_util` 0.2.2 (zed-industries/zed) | Apache-2.0 (`crates/skaera-macros/LICENSE-APACHE`, `crates/skaera-core/LICENSE-APACHE`) |
| `vendor/blade-util/`, `vendor/blade-macros/` | crates.io `blade-util` 0.3.0, `blade-macros` 0.3.0 (kvark/blade) | MIT (`LICENSE-MIT`) |
| `crates/skaera/` | None: new | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `crates/skaera-decode/` | None: new (the decoders moved out of `skaera-core`'s `images/`) | Apache-2.0 (`LICENSE-APACHE`), as `skaera-core` |
| `crates/skaera-widgets/` | None: moved in from Skiff and Aera; `src/text_input.rs` started from gpui 0.2.2's `examples/input.rs` | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), but `src/text_input.rs` Apache-2.0 as gpui's; its Inter fonts are OFL (`assets/fonts/LICENSE-OFL.txt`), and eight of its icons Lucide's, ISC (`assets/icons/LICENSE-Lucide.txt`) |
| `examples/` | `window_shadow.rs` is gpui 0.2.2's; the rest are new | Apache-2.0 (`LICENSE-APACHE`), but the icons in `calendar/icons/` Lucide's, ISC (`calendar/icons/LICENSE-Lucide.txt`) |
