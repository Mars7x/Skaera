# taffy: our changes

## Upstream

- Crate: `taffy` 0.9.0 from crates.io.
- Repository: <https://github.com/DioxusLabs/taffy>, commit
  `599b1b7d7410d97e13bafc4c01fbe6d7a9cf060a`.
- License: MIT (`LICENSE.md`, from that commit; the published crate ships
  none).

Skaera's core lays out with it. It is excluded from the workspace, as
`kbvm` is, and built as `skaera-core`'s dependency. The published crate's
`Cargo.toml.orig` and `.cargo_vcs_info.json` are left out.

## Changes

- `src/tree/cache.rs`, `Cache::get`: a node's final layout (`RunMode::PerformLayout`)
  is reused only for the same known dimensions. Upstream also reused a
  layout made with a dimension unknown for a later one with that dimension
  known, if the size had come out the same. The children it laid out then
  are kept with it, but a child's percentage sizes resolve only against a
  known size, so they could be wrong: a block inside a flex column is
  measured first without a width (`determine_content_based_container_width`
  lays its children out to learn it), and its `w_full` flex column's
  `w_full` field came out at its least width and stayed so in the final
  layout. Measurements (`RunMode::ComputeSize`) keep upstream's rule, as
  they return only a size. taffy 0.10.1's cache still has upstream's rule.
  Skaera's test:
  `layout::taffy::tests::a_full_width_child_keeps_its_width_in_a_block_under_a_flex_column`.
