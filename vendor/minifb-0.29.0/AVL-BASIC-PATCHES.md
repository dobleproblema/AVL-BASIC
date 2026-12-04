# minifb 0.29.0 in AVL BASIC

This copy is based on the [published minifb 0.29.0 crate](https://crates.io/crates/minifb/0.29.0)
from upstream commit `c97def08215cbb8b83d1d1a1091cd356e610d068`.

AVL BASIC modifies the macOS window and event lifecycle to support repeated
graphics sessions from a terminal, restore terminal focus, and make Metal
display synchronization selectable. The changes are in `build.rs`, `src/lib.rs`,
`src/os/macos/mod.rs`, and `src/native/macosx/`.

See `LICENSE-MIT` and `LICENSE-APACHE` for the upstream license terms.
