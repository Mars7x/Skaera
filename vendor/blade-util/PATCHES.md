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
