# Starfall Barrage

Vertical bullet-hell danmaku shoot-'em-up written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Pilot your starfighter across a 15x11 vertical arena through 3 enemy waves and a multi-pattern Dreadnought Boss:
- **Focus Mode (`focus` / `f`)**: Toggle between Normal (2-tile speed, 3-column spread fire) and Focus (1-tile precision micro-dodge, high-DPS concentrated center laser).
- **Bullet Grazing**: Skim adjacent to enemy bullets (`*`) to rack up `+45` graze bonus points and earn an extra Starbomb every 20 grazes!
- **Starbomb (`bomb` / `b` / `space`)**: Clears every enemy bullet on screen (+25 pts each) and blasts all enemies for 24 damage.

## Controls

| Command | Effect |
| --- | --- |
| `up`/`w`, `down`/`s`, `left`/`a`, `right`/`d` | Move (2 tiles normal, 1 tile focused) and auto-fire |
| `focus` / `f` | Toggle Focus Speed & Concentrated Beam (0-tick toggle) |
| `bomb` / `b` / `space` | Detonate screen-clear Starbomb |
| `wait` / `.` | Hold position and fire 1 tick |
| `reset` / `seed <n>` | Restart sortie or switch deterministic bullet seed |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or arena view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "starfall-barrage"`, `result_kind: "score"`, `outcome` (`"cleared"`/`"defeated"`/`"in_progress"`), `wave`, `boss_hp`, `grazes`, `enemies_destroyed`, `bombs_used`, `lives_left`, `score`, and `leaderboard_eligible`.

## Living Roc Host ABI Cross-Reference

Starfall Barrage targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `851edb5ae4e0`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
