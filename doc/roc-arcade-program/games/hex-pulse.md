# Hex Pulse (`hex-pulse`)

> Canonical per-game specification for `doc/roc-arcade-program/games/hex-pulse.md`, matching `#28437`, `#28450`, and `pkgs/id/apps/hex-pulse/`.

> **Manifest Description:** Super Hexagon-inspired 6-lane radial rhythm-dodge survival game with converging hexagonal wall patterns, beat-sync near-miss grazes, focus shield pulse, 6 escalating difficulty tiers, and frame-accurate ghost replay overlay.

## Metadata

| Field                  | Value                                                                                                   |
| ---------------------- | ------------------------------------------------------------------------------------------------------- |
| **Slug**               | `hex-pulse`                                                                                             |
| **Title**              | Hex Pulse                                                                                               |
| **Status**             | `implemented-on-main`                                                                                   |
| **Type**               | `game`                                                                                                  |
| **Genre / Tags / Era** | Arcade rhythm-dodge survival; `arcade`, `rhythm`, `action`, `survival`, `replay-overlay`; modern-arcade |
| **Catalog Issue(s)**   | `#28437`, `#28450` (Set 5), `#28438` / `#28444`                                                         |
| **Program Issue(s)**   | `#28315`                                                                                                |
| **Code Location**      | `pkgs/id/apps/hex-pulse/`                                                                               |
| **Last Verified**      | `2026-12-31` (`roc test` + `roc_app_census.py --check --app hex-pulse`)                                 |

## Core Concept

Hex Pulse is a pure-Roc, deterministic 6-lane radial rhythm-dodge survival game inspired by Super Hexagon. The player orbits a central hexagonal core (`L0`–`L5`) at ring `1` as converging 6-bit hexagonal wall patterns collapse inward from ring `10`. Survival demands tight clockwise/counter-clockwise rotation, cross-core flips, beat-synced near-miss grazes, and tactical Shield/Focus Pulse activations across six escalating difficulty tiers (`Point`, `Line`, `Triangle`, `Square`, `Pentagon`, `Hexagon`).

## Mechanics

- **Primary Actions & Controls:**
  - `left` / `l` / `a` / `ccw`: Rotate `-1` lane (wraps `0 -> 5`) + advance 1 beat tick.
  - `right` / `r` / `d` / `cw`: Rotate `+1` lane (wraps `5 -> 0`) + advance 1 beat tick.
  - `left2` / `q` and `right2` / `e`: Rapid `-2` / `+2` lane rotation + advance 1 beat tick.
  - `flip` / `f` / `180`: Instant opposite-lane cross-core jump (`+3` lanes) + advance 1 beat tick.
  - `hold` / `h` / `s` / `wait` / `tick` / `.`: Hold current lane + advance 1 beat tick.
  - `pulse` / `p` / `shield` / `focus`: Spend 50% pulse energy to shatter all walls at `ring <= 2`, activate 3 ticks of impact-absorbing Shield, and activate 3 ticks of Focus (slows `speed = 2` walls to `1`).
- **Wall Patterns & Rules:**
  - `c_wall` (single-gap C-wall, 5 blocked lanes / 1 open).
  - `barricade` (paired opposite-gap barricades and alternating triads).
  - `spiral` (3–4 sequential C-walls rotating the open lane step-by-step in `spin_dir`).
  - `reverse` (flips `spin_dir` and rotates wall masks on even beat ticks).
  - `pulse_beat` (high-speed `speed = 2` C-wall paired with a trailing barricade).
  - Every generated wall guarantees at least 1 open lane (`open_lane_count(mask) >= 1`).
- **Beat-Sync Near-Miss Graze:**
  - Clearing a wall with both adjacent lanes blocked, or after rotating into a gap adjacent to a blocked lane, increments `graze_streak` and awards `(15 + streak * 5)` bonus points (`2x` on downbeat `beat_phase == 0`) plus `+15` (`+25` on downbeat) pulse energy.
- **Difficulty Tier Progression:**
  - `Point` (`0–9`), `Line` (`10–19`), `Triangle` (`20–31`), `Square` (`32–45`), `Pentagon` (`46–59`), `Hexagon` (`60+`, `hexagon_mastery` survival up to `512` ticks).

## Features

- **In-Game UI:** Side-by-side radial `HEX CORE` and 6-lane `R1..R10` radar, beat pulse bar, spin direction indicator, pulse energy meter, live ghost marker (`G`) sampled at the current tick, and state-aware `Buttons:` bar.
- **Multi-Attempt Ghost Overlay (`id.replay-overlay/v1`):** Records hexagonal integer coordinates `(lane_x, lane_y)` and state tags (`L<lane>:T<tier>:<tag>`) every tick across attempts, with `ghost` view inspecting attempts and failure markers.
- **Persistence:** `best_ticks`, `best_score`, `best_tier`, `best_graze_streak`, bounded `history` (16 runs), and `timeline` survive `reset` and `seed <n>`. Canonical `HP1:<base_seed>:<count>:<tape>` snapshot/restore with strict tamper rejection.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `text` / `true`
- **Web Route / Wasm Bundle:** `/hex-pulse` / `web/hex-pulse-web.wasm`
- **Purity & Permissions:** `pure`, `permissions = []` (`wants = |_m| "{}"`)
- **Records Schema:** `records` JSON emits full state metrics, `replay_overlay` (`id.replay-overlay/v1`), and `app_result` (`result_kind = "score"`).
- **Determinism & Replay Contract:** Pure integer math with seeded LCG (`rng_mod = 2_147_483_648`), zero floating-point drift, zero I/O, exact replay verification on `restore`.

## Numeric Values & Tuning Targets

| Parameter               | Value / Range         | Notes                                                   |
| ----------------------- | --------------------- | ------------------------------------------------------- |
| Lanes / Rings           | `6` lanes, `10` rings | Wrap-around `0..5`, collision at ring `1`               |
| Max ticks / tape cap    | `512` ticks / `4096`  | `HP1` tape cap prevents unbounded snapshot growth       |
| Pulse cost / energy cap | `50` / `100`          | Starts at `50`; `+5`/tick, `+15` graze, `+25` beat      |
| Shield & Focus duration | `3` ticks             | Absorbs 1 fatal crash (`+20` pts); slows `speed 2 -> 1` |
| Tier thresholds         | `0/10/20/32/46/60`    | Point, Line, Triangle, Square, Pentagon, Hexagon        |

## UX & Accessibility Rules

- Zero ANSI escape bytes (`0x1B`); all lines strictly clipped to `<= 78` columns for terminal, SSH, telnet, Gopher, Gemini, HTML, and web parity.
- Every interactive view shows the exact command labels in `Buttons: [...]` and returns clear `ERROR:` notices without mutating state on invalid input.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/hex-pulse/game/Game.roc`
- Manifest: `pkgs/id/apps/hex-pulse/app.toml`
- Tests: `roc test pkgs/id/apps/hex-pulse/game/main.roc` (28 inline `expect` tests)
- Shared Roc Packages: `pkgs/id/packages/id-replay-overlay/`
- Census Check: `python3 -I pkgs/id/scripts/roc_app_census.py --check --app hex-pulse`

## Living Roc Host ABI Cross-Reference

Hex Pulse targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `25334fc817e1`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
