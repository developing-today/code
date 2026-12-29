# Tidal Abbey

Carry three pearls out of a drowned abbey before high tide. Each bell lifts a chamber out of the sea and lowers the water level by one (from `3` down to `0`).

**GOAL:** in each of the 3 chambers, ring the bell **B**, take the pearl **\***, and leave by the eastern arch **>** before the tide turns run out. Level 1 allows 96 turns; winning unlocks the next level with a tighter tide (88, 80, 72, then a 64-turn floor — a clean route takes 59). Score: +50 per bell, +100 per pearl, plus a win bonus of `2 × level` per unused turn, banked into the next level. Grades: S/A/B for a win by score, C/D/F for a loss by pearls carried. At 12 turns left the view shows **DANGER**; the run ends in an explicit **WIN** or **LOSE** banner. Reaching the last arch on the final turn still wins. Only actions that change the game cost a turn; blocked or unknown inputs explain themselves in a notice and cost nothing.

Buttons: [w, a, s, d, x, z, h, n, reset]

That exact row is shown in-game on every surface (text/terminal and buttons send the same commands):

- `w`/`a`/`s`/`d` move **@**. Aliases `WASD`, `up`/`down`/`left`/`right`, `north`/`south`/`west`/`east` canonicalise to the same tape character.
- `x` rings **B** while standing on it (alias `ring`/`bell`); the bell becomes **b** and deep water **~** becomes a walkable causeway **=**. Ringing anywhere else says so instead of failing silently. Pick up **\*** by walking over it, then step through **>**; each arch requires both its bell and its pearl, and refuses with a reason otherwise.
- `z` recalls to the current chamber's entrance or its rung bell (alias `recall`/`checkpoint`), keeping pearls and water level — the anti-softlock. Recall resets the gates to their starting positions in the first two rooms; in the spire, recall to the bell leaves the gate to the pearl open. Recalling while already at the checkpoint is a free, explained no-op.
- `h` shows a contextual hint (alias `hint`) for 1 turn and −5 points, so hints are a choice, not a free overlay.
- `n` starts the next, harder level (alias `next`), only after a WIN; before that it explains it is locked. Banked score carries over.
- `reset` replays the current level, keeping its tide limit and banked score (it no longer wipes the whole campaign).

- **Salt Court** starts with a bell above the entrance passage. Try `d d w w x`, then head south to the new crossing.
- **Cloister** introduces a floor switch **o**. Each visit swaps every shut gate **+** with an open gate **-**. Look northwest before setting out for the bell.
- **Sea Spire** has two switches. The gate to the pearl and the gate to the arch open on opposite beats.

Once won or flooded, move/ring/recall/hint inputs answer with the WIN/LOSE state instead of being silently ignored; `n` (after a win) and `reset` remain live.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `TA2<history>` — the full canonical command history (moves, `x`, `z`, `h`, `n`, and `r` for reset; max 603 bytes) — so level, banked score and resets replay exactly. Legacy `TA1<tape>` snapshots still restore. `restore` replays from `init(0)` and falls back to `init(0)` on unknown versions, blocked/no-op commands, or trailing inputs after a win or high tide (canonical comparison). All seeds use the same maps; waiting costs nothing.
- **Records & Wants:** `records` emits JSON with `room`, `level`, `limit`, `grade`, `water`, `bells`, `pearls`, `turns`, and an `app_result` object (`app_id: "tidal-abbey"`, `result_kind: "completion"`, `players: ["keeper"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `{}`.

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity & metadata:** `id = "tidal-abbey"`, `name = "Tidal Abbey"`, `version = "0.1.0"`, `primary_genre = "adventure"`, `genres = ["adventure", "puzzle"]`
- **Program entrypoint:** `[program]` `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/tidal-abbey"`, `wasm_bundle = "web/tidal-abbey-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & I/O:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:292-293` sets `wants = |_m| "{}"` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) and defines 38 inline `expect` checks covering the full WIN route, flooded LOSE, DANGER, hint cost, aliases, invalid-input notices, next-level escalation, and legacy `TA1` restore)

| Platform       | Entrypoint         | Build script            | Output                     |
| -------------- | ------------------ | ----------------------- | -------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/tidal-abbey.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/tidal-abbey-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/tidal-abbey-stdio`  |

All three build scripts delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh). In `roc-stdio`, sending `records` switches the view to print the JSON `records` output instead of the text grid. Run unit tests and host builds from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/tidal-abbey/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/tidal-abbey/game/main.roc
python3 pkgs/id/scripts/roc_app_census.py --check --app tidal-abbey
nix develop ./pkgs/id --command bash pkgs/id/apps/tidal-abbey/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tidal-abbey/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tidal-abbey/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (`94/94` workflows verified across `187` workflow files).
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- [ID Roc Game CI Workflow](../../../../.github/workflows/id-roc-game.yml) — repository CI workflow covering `pkgs/id/apps/*` Roc game checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
