# Hyperfold Maze

Four-dimensional non-Euclidean spatial puzzle written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Navigate **5 chambers** through **4 parallel W-slices** (`W = 0, 1, 2, 3`) to reach each chamber's Exit Beacon (`E`) on its required target W-slice while beating par move targets:
- **Phase-Locked Walls (`0`, `1`, `2`, `3`)**: Solid only in their matching W-slice (`W == digit`) and completely passable in all other W-slices.
- **Non-Euclidean Fold Portals (`P`)**: Stepping onto `P` folds space, mirroring your horizontal coordinate (`x -> 8 - x`) and rotating you `+2` W-slices!
- **Harmonic Switches (`+`) & Gates (`=`)**: Toggling a switch opens or closes harmonic gates across all 4 W-slices simultaneously.
- **Undo Stack (`undo` / `z`)**: Step back safely from dead ends while tracking efficiency.

## Controls

| Command | Effect |
| --- | --- |
| `north`/`w`, `south`/`s`, `west`/`a`, `east`/`d` | Move 1 tile on the current W-slice |
| `fold` / `q` | Shift W-slice forward `W -> (W + 1) mod 4` (if open) |
| `unfold` / `e` | Shift W-slice backward `W -> (W + 3) mod 4` (if open) |
| `undo` / `z` | Undo last move or fold in current chamber |
| `retire` | End puzzle run early (`outcome: "retired"`) |
| `reset` / `seed <n>` | Restart campaign or rotate starting slice offset |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or chamber view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "hyperfold-maze"`, `result_kind: "completion"`, `outcome` (`"completed"`/`"retired"`/`"in_progress"`), `levels_cleared`, `levels_total`, `moves`, `par_moves`, `w_flips`, `portals_used`, `undos_used`, `score`, and `leaderboard_eligible`.

## Living Roc Host ABI Cross-Reference

Hyperfold Maze targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `b53c15e31db4`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
