# kbvm: our changes

## Upstream

- Crate: `kbvm` 0.2.0 from crates.io.
- Repository: <https://github.com/mahkoh/kbvm>, commit
  `c590a12249a93bba5c03effa0eb6dd463dde6237`, folder `kbvm`.
- License: MIT OR Apache-2.0 (`LICENSE-MIT` and `LICENSE-APACHE` at the
  repository root).
- The pristine crate is in this repository's first commit, tagged
  `upstream/gpui-0.2.2`, at `kbvm/`.

Skaera uses it, with the `compose` feature, instead of libxkbcommon. It is
excluded from the workspace (its tests read data files the published crate
doesn't ship) but built as `skaera-wayland`'s dependency.

## Changes

- The X11 and RMLVO registry modules are gone: `src/xkb/x11.rs`,
  `src/xkb/registry.rs` and `src/xkb/registry/`, built only with the `x11`
  and `registry` features, which Skaera never enables. `src/xkb.rs` loses
  their `mod` lines, `src/lib.rs` its docs' two lines about them, and
  `src/xkb/context.rs` the `cfg_attr` naming the gone `registry` feature
  (`load_extra_rules` is always unused here, so it's a plain
  `allow(dead_code)`). `Cargo.toml` loses the two features and their
  optional dependencies (`x11rb`, `quick-xml`, `serde`, `error_reporter`),
  none of which were in the lockfile. `README.md` is upstream's, so it
  still lists the registry.
- `src/xkb/diagnostic.rs` was patched (commit `40fa387`) to type one
  `Ok(counter)`, as `log`'s key-value features made it ambiguous; nothing
  enables those features since `skaera-core` stopped asking for them, so
  it's upstream's again.
- Packaging leftovers removed: `Cargo.toml.orig` (commit `90939ee`), and
  `Cargo.lock` and `release-notes.md` (when the crate moved to `vendor/`).
  `Cargo.toml` is otherwise upstream's generated manifest.
