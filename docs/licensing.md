# Licensing

Skaera's own code is under MIT or Apache 2.0, at your choice. Code that came
from elsewhere keeps its own licence, and changes to it are offered under that
licence.

`LICENSE-MIT` and `LICENSE-APACHE` below are the files at the top of the
repository, unless a path is given.

## Crates

| Folder | Comes from | Licence |
| --- | --- | --- |
| `crates/skaera/` | New | MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `crates/skaera-core/` | `gpui` 0.2.2 (zed-industries/zed `69e2130`, `crates/gpui`), and Zed's helper crates below | Apache 2.0 (`crates/skaera-core/LICENSE-APACHE`) |
| `crates/skaera-wayland/` | `gpui`'s `platform/linux/`, moved out of `skaera-core` | Apache 2.0 (`crates/skaera-wayland/LICENSE-APACHE`) |
| `crates/skaera-render/` | `gpui`'s `platform/blade/`, moved out of `skaera-core` | Apache 2.0 (`crates/skaera-render/LICENSE-APACHE`) |
| `crates/skaera-macros/` | `gpui-macros` and `gpui_derive_refineable` 0.2.2 (zed-industries/zed) | Apache 2.0 (`crates/skaera-macros/LICENSE-APACHE`) |
| `crates/skaera-decode/` | New: decoders first written in `skaera-core` | Apache 2.0 (`LICENSE-APACHE`) |
| `crates/skaera-portal/` | New | Apache 2.0 (`LICENSE-APACHE`) |
| `crates/skaera-widgets/` | New: moved in from Cubby and Jellyfiche, except the parts below | MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `examples/` | New, except `window_shadow.rs`, from `gpui` 0.2.2 | Apache 2.0 (`LICENSE-APACHE`) |

Zed's helper crates in `crates/skaera-core/src/util/` are `collections.rs`,
`refineable.rs`, `sum_tree/`, `helpers.rs` and `arc_cow.rs`. They come from
`gpui_collections`, `gpui_refineable`, `gpui_sum_tree` and `gpui_util` 0.2.2,
under Apache 2.0.

## Parts of the crates with their own licence

| Files | Comes from | Licence |
| --- | --- | --- |
| `crates/skaera-widgets/src/text_input.rs` | Started from `gpui` 0.2.2's `examples/input.rs` | Apache 2.0 (`LICENSE-APACHE`) |
| `crates/skaera-widgets/assets/fonts/` | Inter | SIL Open Font License 1.1 (`crates/skaera-widgets/assets/fonts/LICENSE-OFL.txt`) |
| `crates/skaera-widgets/assets/icons/` | Based on Lucide's icons | ISC, with parts from Feather under MIT (`crates/skaera-widgets/assets/icons/LICENSE-Lucide.txt`) |
| `apple.svg`, `freebsd.svg`, `ubuntu.svg`, `fedora.svg`, `archlinux.svg`, `debian.svg`, `opensuse.svg` and `redhat.svg` among those icons | Simple Icons 13.21.0 | CC0 1.0. The logos remain trademarks of their owners |
| `crates/skaera-decode/tests/fixtures/animated.jxl` | jxl-rs's test data, by the JPEG XL Project Authors | BSD 3-Clause |

## Vendored crates

Each has a `PATCHES.md` listing what was changed.

| Folder | Comes from | Licence |
| --- | --- | --- |
| `vendor/blade-graphics/` | `blade-graphics` 0.7.0 (kvark/blade `896b1cc`) | MIT (`LICENSE-MIT`) |
| `vendor/blade-macros/` | `blade-macros` 0.3.0 (kvark/blade `875b9c8`) | MIT (`LICENSE-MIT`) |
| `vendor/blade-util/` | `blade-util` 0.3.0 (kvark/blade `23e3786`) | MIT (`LICENSE-MIT`) |
| `vendor/cosmic-text/` | `cosmic-text` 0.19.0 (pop-os/cosmic-text `c24886c`) | MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `vendor/kbvm/` | `kbvm` 0.2.0 (mahkoh/kbvm `c590a12`) | MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `vendor/taffy/` | `taffy` 0.9.0 (DioxusLabs/taffy `599b1b7`) | MIT (`vendor/taffy/LICENSE.md`) |
