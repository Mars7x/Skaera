# cosmic-text: our changes

## Upstream

- Crate: `cosmic-text` 0.19.0 from crates.io.
- Repository: <https://github.com/pop-os/cosmic-text>, commit
  `c24886c2471e5606587c46090cd25dbbf209186b`.
- License: MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).

Skaera's core shapes and lays out lines of text with it. It is excluded from the
workspace, as `kbvm` is, and built as `skaera-core`'s dependency.

## Changes

- `src/font/system.rs`: `FontSystem` keeps the weights each face can be drawn at
  (`weight_axes`), and takes them from whoever has looked already
  (`know_weight_axes`, `weight_axis`). `FontMatchKey::new` opened and mapped every
  font file of the system for each new weight, style or family that was matched, to
  look for its `wght` axis: 2.7 ms with 380 faces, five times as an app started and
  again in the middle of a frame when bold or italic first came up.
- `Cargo.toml`, `src/shape.rs`: `harfrust` 0.12, `skrifa` 0.44 and `fontdb` 0.24,
  where upstream has 0.5, 0.40 and 0.23, so that they're the ones `resvg` shapes
  the words in SVGs with. `swash` takes no newer `skrifa` yet, which holds `resvg`
  at 0.49. Letters come out as they did, in every script and font tried.
- `src/font/fallback/ios.rs`: iOS's fonts to fall back on. With the list for Linux, none
  of which an iPhone has, every font there was tried in turn for each new emoji.

## Left out

- What Skaera has of its own: the buffer, the editor and its `vi` and `syntect`
  parts, cursors, line endings and the renderer (`src/buffer.rs`,
  `src/buffer_line.rs`, `src/edit/`, `src/cursor.rs`, `src/cached.rs`,
  `src/line_ending.rs`, `src/render.rs`). `Metrics` is in `src/metrics.rs`, as text
  attributes have one.
- The lists of fallback fonts for macOS, Windows and others.
- Cargo features: what upstream lets an app choose is as Skaera has it.
- The tests, benches, fonts, samples and screenshots.
