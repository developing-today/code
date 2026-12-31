# Combo Forge

Best-of-3 2D footsies and frame-advantage fighting game written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Control spacing across a 12-tile stage (`0..11`), build super meter (`0..100`), exploit plus-frames (`+1..+4`) to link multi-hit combos, punish minus-frames (`-2`), and mix throws against blocking rivals.

- **Triangle Priority**: `light` interrupts `throw` and slow `heavy` at neutral; `block` stops `light`/`heavy` and punishes `heavy` for `+2` frame advantage; `throw` breaks `block` at range 1; `special` (50 meter, range 3) beats `light`/`throw` for 32 damage.
- **Frame Advantage & Combos**: Positive `frame_adv` locks out rival reversals so your follow-up `light`, `heavy`, or `special` chains into a scaled combo!

## Controls

| Command | Effect |
| --- | --- |
| `forward` / `f` / `d` | Advance 1 tile toward rival |
| `back` / `b` / `a` | Retreat 1 tile (auto-guarding light pokes) |
| `light` / `j` | Fast jab (range 2, 10 dmg, `+2` on hit, beats throw) |
| `heavy` / `k` | Heavy blow (range 2, 22 dmg, `+3` counter-hit, `-2` on block) |
| `throw` / `t` | Close-range grapple (range 1, 18 dmg, breaks block!) |
| `block` / `g` | Guard (reduces strike to 2 chip, `+2` frame punish vs heavy) |
| `special` / `u` | EX Special (50 meter, range 3, 32 dmg, armor vs light/throw) |
| `wait` / `.` | Hold neutral and gain `+8` meter |
| `reset` / `seed <n>` | Restart match or switch rival seed |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or stage view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "combo-forge"`, `result_kind: "match"`, `outcome` (`"won"`/`"lost"`/`"draw"`/`"in_progress"`), `rounds_won`, `rounds_lost`, `max_combo`, `counter_hits`, `throws_landed`, `specials_landed`, `kills`, `deaths`, `assists`, `opponent_elo`, `score`, and `leaderboard_eligible`.

## Living Roc Host ABI Cross-Reference

Combo Forge targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `851edb5ae4e0`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
