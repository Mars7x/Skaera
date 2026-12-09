# kbvm: our changes

## Upstream

- Crate: `kbvm` 0.2.0 from crates.io.
- Repository: <https://github.com/mahkoh/kbvm>, commit
  `c590a12249a93bba5c03effa0eb6dd463dde6237`, folder `kbvm`.
- License: MIT OR Apache-2.0 (`LICENSE-MIT` and `LICENSE-APACHE` at the
  repository root).
- The pristine crate is in this repository's first commit, tagged
  `upstream/gpui-0.2.2`, at `kbvm/`.

Skaero uses it, with the `compose` feature, instead of libxkbcommon. It is
excluded from the workspace (its tests read data files the published crate
doesn't ship) but built as `skaero-wayland`'s dependency.

## Changes

- `src/xkb/diagnostic.rs` (commit `40fa387`): one `Ok(counter)` is written
  `Ok::<usize, std::fmt::Error>(counter)`. `log`'s key-value support adds
  `From<fmt::Error>` impls to the build, which made the closure's error type
  ambiguous.
- Packaging leftovers removed: `Cargo.toml.orig` (commit `90939ee`), and
  `Cargo.lock` and `release-notes.md` (when the crate moved to `vendor/`).
  `Cargo.toml` is upstream's generated manifest, unchanged.
