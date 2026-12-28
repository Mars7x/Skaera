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
- `src/tree/cache.rs`, `Cache::store`: a measurement (`RunMode::ComputeSize`)
  worked out afresh drops the node's final layout. Measuring may lay out the
  node's children for that measurement (a block lays out its children to
  learn its height), over the layouts its final layout left them, so that
  final layout no longer holds for them; reused, the children kept the
  measurement's layouts. Upstream's tree is laid out once after its nodes
  are marked dirty, but Skaera keeps nodes from frame to frame: a sidebar
  page reused under a new parent was measured at no width and then at its
  own (one cache slot, so both measured afresh each frame), its rows laid
  out at their content width by those measurements, and then its final
  layout from the frame before reused, leaving the rows at their content
  width and the footer under the last row. Measuring afresh is rare once
  a frame's layout settles, so this costs a re-layout only where something
  changed. taffy 0.10.1's cache has upstream's rule too. Skaera's test:
  `layout::taffy::tests::a_sidebars_rows_keep_their_width_when_the_next_frame_measures_them`.
- `src/tree/cache.rs`, `Cache::store`: nine spare places for measurements,
  used when the slot one belongs in is taken. Upstream has a slot for each
  kind of question (nine) and writes over what's there, so a box asked its
  size at one width and then at another, by turns, is measured each time
  with all it holds, and that multiplies for each box they're nested in: a
  calendar's week, about 800 boxes some 18 deep, took 13,574 layouts a
  frame, and with the spare places 3,269. `Cache::get` already looked
  through every place, so the answers are the same.
  Skaera's test:
  `layout::taffy::tests::whats_deep_in_nested_boxes_isnt_measured_over_and_over`.
- `src/compute/leaf.rs`, `compute_leaf_layout`: a leaf's `aspect_ratio` gives it
  its height only where that isn't known. Upstream made a known height taller
  to fit the ratio as well, so in a block 300 wide and 200 tall a square
  picture with `size_full` came out 300 tall: too large, and too low. In a flex
  box it was right, as those lay their items out by another way in. Skaera's
  test: `element::img::tests::a_picture_that_shows_while_another_loads_fits_the_box_too`.
- `Cargo.toml`: `grid` 1.0.1, where upstream has 0.18, which has a known security
  problem.
- `src/compute/flexbox.rs`, `distribute_remaining_free_space`: items are a
  `gap` apart in a line with an auto margin too. Upstream gives the room that's
  left to the margin and places the items with no gap between them, so what's
  at a row's end after `ml_auto` came out short of the end by the gap. In a row
  whose title takes all the room (`flex_1`) that came and went with the scale,
  as rounding left a sliver of room or didn't. Skaera's test:
  `preferences::tests::a_value_stays_at_its_rows_end_at_any_scale`.
