# Mirror Lasers

Twelve 5×5 puzzles introduce mirrors, splitters and two or three crystals.
Every stage starts with at least one unlit crystal. Light all of them in
as few rotations as you can: each stage allows par plus a small allowance
(8 extra rotations on the first four stages, then 6, then 5), the view
warns when only two rotations remain, and running out with a crystal still
dark loses the stage. Solving or losing locks the board until you Reset
(retry the same stage), go Previous, or take Next (the following stage).
Score is live: 100 per lit crystal plus a solved bonus that shrinks past
par and per hint, graded S/A/B/C. A splitter passes light straight through
and sends a second ray to its left or right.

Tap a mirror or splitter, or move the parenthesised cursor with the arrows
and press Enter to rotate the optic under it; the on-screen button row
(`[Up] [Down] [Left] [Right] [Enter] [Hint] [Previous] [Reset] [Next]`)
drives the same commands. Hint names one optic that differs from a known
solution, parks the cursor on it, and costs 50 points of solved bonus;
pressing it again while a hint is shown is free. Text clients accept
`rotate:<cell>` with a row-major cell index from 0 to 24, `up`/`down`/
`left`/`right`, `enter`, `previous`, `hint`, `reset` and `next`, plus
word, capital and arrow aliases (`Next`, `ENTER`, `↑`, `Restart`, …) that
canonicalise to those tokens, so replays land on identical state.

The seed chooses the initial stage. Each stage starts from a known light
path with selected optics turned away. The guest traces branches in fixed
order and bounds loops using visited cells and directions.

`snapshot()` stores the version, seed, tick, complete tile grid, hint state
and cursor as canonical JSON (the cursor field is additive: legacy snapshots
without it restore with the cursor on the first optic). Losing is derived
from tick versus the rotation budget, never stored. Restore validates the
grid and recomputes beams, so replay and save/restore do not depend on
wall-clock state or host randomness.

## Build and test

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mirror-lasers/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/web/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/mirror-lasers/test-web.mjs
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/stdio/build.sh
```

Build outputs and verification:

- `program/build.sh` builds `program/mirror-lasers.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `web/build.sh` builds `web/mirror-lasers-web.wasm` with the same WASM pipeline and checks `wasm_size_budget mirror-lasers mirror-lasers-web.wasm`.
- `test-web.mjs` instantiates `web/mirror-lasers-web.wasm` via `../../examples/roc-web-wasm/web/runtime.mjs` and verifies the seed-0 route, deterministic replay, checkpoint resume, tampered-snapshot rejection, and completion records/view (zero ANSI ESC bytes).
- `stdio/build.sh` builds `stdio/mirror-lasers-stdio` (`--target=x64musl`).
- All three build scripts reject extra arguments (`exit 2`), and `test-web.mjs` throws on unexpected CLI arguments.

All rules and records live in `game/Game.roc`; `program/main.roc` and
`web/main.roc` export `Game.program`, while `stdio/main.roc` exports
`Game.stdio_program` as thin adapters over the same deterministic program.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc` and the platform adapters:

- **Identity & genres:** `id = "mirror-lasers"`, `name = "Mirror Lasers"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/mirror-lasers"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/mirror-lasers-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc:545`; 22 inline `expect` checks)
- **Adapter bindings:** `program/main.roc` and `web/main.roc` export `Game.program`; `stdio/main.roc` exports `Game.stdio_program`

## Scheduled CI coverage

Daily scheduled and manual verification runs in the
[`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) workflow
(`17 7 * * *` UTC and `workflow_dispatch`, `board-games` job,
`timeout-minutes: 60`), which executes:

- `nix develop ./pkgs/id --command roc test` on [`program/main.roc`](program/main.roc)
- `nix develop ./pkgs/id --command bash` on [`program/build.sh`](program/build.sh)
- `nix develop ./pkgs/id --command bash` on [`web/build.sh`](web/build.sh)
- `nix develop ./pkgs/id --command bash` on [`stdio/build.sh`](stdio/build.sh)

See [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
for the repository-wide schedule inventory.
