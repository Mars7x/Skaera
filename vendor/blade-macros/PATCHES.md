# blade-macros: our changes

## Upstream

- Crate: `blade-macros` 0.3.0 from crates.io.
- Repository: <https://github.com/kvark/blade>, commit
  `875b9c87e15e83ed48414c094f9a2b3fb189925d`, folder `blade-macros`.
- License: MIT (`LICENSE-MIT` at the repository root).

## Changes

Added in commit `0d1849d` ("Zed's and blade's helper crates in the fork,
trimmed"), so nothing comes from blade on crates.io.
- `src/` is upstream's, unchanged.
- `Cargo.toml` is written by hand, with `publish = false` and no
  dev-dependencies.
- `doctest = false`: the doc examples use `blade-asset`, `mint` and
  `bytemuck`, which upstream had as dev-dependencies and which aren't here,
  so they failed to build and stopped `cargo test --workspace`.
- Upstream's `tests/` (which also need `blade-asset`) are not included.
