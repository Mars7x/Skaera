# blade-util: our changes

## Upstream

- Crate: `blade-util` 0.3.0 from crates.io.
- Repository: <https://github.com/kvark/blade>, commit
  `23e378613440513e1045f4e0f7c5979e67645d3b`, folder `blade-util`.
- License: MIT (`LICENSE-MIT` at the repository root).

## Changes

Added in commit `0d1849d` ("Zed's and blade's helper crates in the fork,
trimmed"), so nothing comes from blade on crates.io.
- `src/` is upstream's, unchanged.
- `Cargo.toml` is written by hand: `blade-graphics` by path
  (`../blade-graphics`), the workspace's versions spelled out, and
  `publish = false`. Upstream's `log` dependency is left out, as `src/`
  never uses it.
- Upstream's `README.md` and `Cargo.lock` are not included.

**The belt gives memory back** (`src/belt.rs`). Upstream's `BufferBelt`
only ever grows: every chunk it makes is kept for the belt's life, a
one-off upload of a large picture included.
- `BufferBeltDescriptor::dedicated_size`: an allocation bigger than this
  gets a buffer of its own, destroyed once the GPU is past the sync point
  it was flushed with, rather than kept as a chunk (0 for none).
- `BufferBeltDescriptor::max_idle_flushes`: `BufferBelt::trim` destroys
  free chunks unused for this many flushes (0 keeps them). Each chunk
  remembers the flush it was last used in.
- `BufferBelt::trim(&mut self, gpu)` does both; call it after `flush`.
- A test (`belt::tests`) on a GPU where there is one.

**`src/belt.rs` follows `wait_for`'s `Result`**, taking an error as not done.
