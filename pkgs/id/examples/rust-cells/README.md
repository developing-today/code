# Cells

Cells is a deterministic, manually stepped 5×5 Conway world. Eight neighbors, B3/S23 and a dead exterior define each generation. The initial glider moves one cell east and south in four steps. Players can toggle a seed cell by typing `toggle X Y` while generation is zero, advance with `step`, and restore the original glider with `reset`. Coordinates start at (0,0) in the top left. Rendering, unknown input and reconnecting do not tick the clock.

The example uses `plaza_sdk::plaza_guest!` from the Rust Plaza guest SDK to export the 14 core import-free [Plaza ABI v1](../roc-world/ABI.md) entry points (`plaza_abi_version`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, and `plaza_error_len`) plus `memory`. Unlike the Roc `roc-world` examples (which also export the two optional paired guest-profile getters `plaza_compiler_dialect_version` and `plaza_state_codec_version`, for 16 `plaza_*` exports), this Rust guest omits both profile getters and is admitted under the legacy unprofiled rule. Its source is the distributed artifact. It builds with the Rust `wasm32-unknown-unknown` target and only a local SDK dependency. A Roc compiler, Zig host build or separate simulation runtime is unnecessary for this guest.

From this directory, on a development machine with that target installed:

```sh
cargo build --release --locked --target wasm32-unknown-unknown
node verify-glider.mjs target/wasm32-unknown-unknown/release/rust_cells.wasm
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module target/wasm32-unknown-unknown/release/rust_cells.wasm
```

Use an authorized `id world join` session to send `/input 73746570` (`step`) or `/input 7265736574` (`reset`). For example, `/input 746f67676c6520342034` toggles (4,4) in the seed. The `records` export exposes `generation` and a row-major list of live coordinates. The independently specified Wasm oracle compares all four boards, checks the portable screen, and restores the generation-two snapshot into a fresh instance. The version-one snapshot contains the generation and 25 cell glyphs; malformed or unknown versions restore the initial glider. The guest requests no capabilities.

## Crate configuration and wire schemas

Verified against `Cargo.toml` (`rust-cells`, Rust edition 2021,
`crate-type = ["cdylib", "rlib"]`, release `opt-level = "s"` and
`strip = true`, `plaza-sdk = { path = "../rust-world" }`) and
`src/lib.rs`:

- **Initial glider (`SIZE = 5`)**: live cells at `(1,0)`, `(2,1)`,
  `(0,2)`, `(1,2)`, and `(2,2)` at `generation = 0`.
- **Input parsing (`Cells::update`)**: splits UTF-8 input on ASCII
  whitespace (`step`, `reset`, or `toggle <x> <y>`). Non-UTF-8 bytes,
  extra tokens, out-of-bounds coordinates, or `toggle` when
  `generation > 0` are ignored; `step` uses `checked_add(1)` (no-op at
  `u32::MAX`).
- **Portable `view` output**: `Screen::new(24, 7)` JSON containing header
  `Cells / <generation>`, 5 rows of `#` (live) and `.` (dead), and footer
  `step | reset`.
- **`records` JSON**: `{"generation":<u32>,"live":[[x,y],...]}` in
  row-major order (`y` then `x`).
- **`snapshot` / `restore` format**: `1:<generation>:<25 '#' or '.' chars>`;
  any non-`1` version, invalid length, invalid glyph, or non-UTF-8 bytes
  restores the initial glider.
