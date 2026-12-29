# Chain Blobs

A classic 6x12 gravity-chain falling-pair blob puzzler (_Puyo Puyo_ / _Dr. Mario_ inspired) written in pure Roc and built on two shared packages:

- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — bounded multi-attempt replay timeline (`id.replay-overlay/v1`), live frame capture, cumulative failure markers, and JSON serialization.
- `pkgs/id/packages/id-rng/` (`Rng`) — deterministic xorshift64 seeded pair generator (`init(seed)` and `seed <n>`).

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 columns) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Manifest & Capabilities

`app.toml` declares app ID `chain-blobs` (`name = "Chain Blobs"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "puzzle", "replay-overlay"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/chain-blobs` (`mode = "adapter"`, `wasm_bundle = "web/chain-blobs-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc:1833` emits the empty `wants` document `{}` (`wants = |_m| "{}"`) and carries 52 inline `expect` checks.

## Mechanics

- **6x12 Well** with 4 blob colors (`R`, `G`, `B`, `Y`) and nuisance/stone blobs (`#`) in higher stages.
- **Rotation & Wall Kicks**: CW (`rot`/`cw`/`w`) and CCW (`ccw`/`q`) with classic single-step wall/floor/ceiling/obstacle kicks.
- **Independent-Blob Gravity**: When a pair locks over a ledge, each blob settles independently down its own column.
- **BFS Flood-Fill Pops**: 4+ orthogonally connected same-color blobs pop together, clearing orthogonally adjacent `#` stones.
- **Escalating Chain Multipliers**: Wave points are `(popped_colors * 10 + cleared_nuisance * 15) * mult`, where `mult` scales `1x`, `4x`, `8x`, `16x`, `32x`, ...
- **Modes**:
  - `stage` (default): Stages `1..5` with 0, 4, 8, 12, and 16 nuisance stones and clear score targets (`80`, `160`, `280`, `400`, `600`). Clear all stones and reach the target score to win.
  - `endless`: Empty well with no target score cap.
  - `fever`: Pre-built sequential 3-chain stair pattern with an adjacent nuisance stone. The seed varies it (odd seeds mirror the well, colors rotate by `seed % 4`, and the opening pair rotates with the board), so a memorised drop from one seed does not solve every seed. Clear the stone with a 2+ chain and reach 500 pts to win.
- **Top-Out**: Game ends with `phase = "lost"` when the spawn cells (column `2`, rows `0-1`) are blocked after cascades settle. A `DANGER` warning shows when the settled stack reaches row `3` or higher.
- **GOAL, Buttons, Grade**: Every board view carries a `GOAL:` line (stones left + score progress, or endless grade thresholds) and a declared, state-aware `Buttons:` row whose labels are exactly commands that work when typed in that state (moves in play, `[resume]` while paused, `[next] [reset] [help]` after a clear/top-out). Completion shows an S-F grade from the hint-adjusted score (target modes grade against the target, a 3+ chain clear is an S; endless: C 300, B 600, A 1000, S 1500).
- **Hints**: `hint` runs the greedy simulation but is paid and capped: 25 pts per hint, max 3 per board. Paid from score when possible; any shortfall becomes hint debt repaid from future lock gains (and settled against the score at a terminal lock), so it lowers score/grade without making a clear unreachable. Refused hints (past the cap, no legal drop, paused, game over) are not charged.
- **Progression**: `next` after a stage clear advances a stage; after stage 5 or a Fever clear it escalates to fast endless (stage-5 gravity, 2 rows per tick); after a top-out it retries the same mode/stage. `reset` restarts the same seed/mode/stage, archiving a live attempt and keeping the overlay record and tape.
- **Multi-Attempt Replay Overlay**: Stage clears, top-outs, and mid-run board switches archive attempts into `id-replay-overlay` with full frame history and failure markers.

## Controls

| Command                      | Effect                                                                                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `left` / `l` / `a`           | Move falling pair left                                                                                                            |
| `right` / `r` / `d`          | Move falling pair right                                                                                                           |
| `rot` / `cw` / `w`           | Rotate clockwise (with wall kick)                                                                                                 |
| `ccw` / `q`                  | Rotate counter-clockwise (with wall kick)                                                                                         |
| `down` / `s`                 | Soft drop 1 row (locks when blocked)                                                                                              |
| `drop` / `space`             | Hard drop and resolve cascades                                                                                                    |
| `tick`                       | Host gravity: pair falls 1 row (2 rows at stage 3+ or 20+ pieces), locks when blocked; spawn blockage (col 2 rows 0–1) is top-out |
| `stage <1..5>`               | Switch to `stage` mode and load stage `1..5`                                                                                      |
| `mode endless\|fever\|stage` | Switch game mode                                                                                                                  |
| `hint`                       | Best drop by greedy simulation: -25 pts, max 3/board, debt at 0                                                                   |
| `pause` / `p` / `resume`     | Toggle / clear pause (tick and moves frozen while paused)                                                                         |
| `next`                       | After clear: next stage / fast endless; after top-out: retry                                                                      |
| `seed <n>`                   | Re-seed deterministically (`n % 1000000`), keeping mode/stage                                                                     |
| `reset`                      | Restart same seed/mode/stage, keeping the attempt record                                                                          |
| `replay`                     | Toggle ASCII replay overlay summary (`id.replay-overlay/v1`)                                                                      |
| `records`                    | Toggle raw JSON export (`program` and `stdio_program`)                                                                            |
| `help` / `?`                 | Toggle help screen                                                                                                                |

Input is canonicalised before dispatch and before tape recording: case-insensitive, bracketed button labels (`[rot]`, `[<]`, ...), one-letter aliases, and `hard drop` / `soft drop` all fold to the plain verb. Extra words, empty input, unknown commands, and mistimed commands (moves after a clear, `next` mid-run, moves while paused) get an explanatory notice and change nothing else.

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object containing:

- `app_id`: `"chain-blobs"`
- `seed`, `mode`, `stage`, `phase`, `paused`, `score`, `max_chain`, `pops`, `nuisance_left`, `nuisance_cleared`, `pieces_locked`, `hints_used`, `hint_debt`, `grade`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline JSON from `Overlay.encode_json`
- `app_result`: `{ "app_id": "chain-blobs", "result_kind": "score", "players": ["p1"], "score": <score>, "outcome": <phase>, "summary": ... }`

### Canonical Snapshot / Restore

`snapshot` emits `CB1:<seed>:<count>:<semicolon_separated_commands>` (tape bound 960 entries; consecutive host ticks merge into one `tick <n>` entry).
`restore` strictly validates the `CB1` tag, canonical decimal `seed` (`< 1000000`) and `count`, replays every command from `init(seed)`, and verifies the replayed tape canonicalises to the recorded tape. Legacy tapes holding alias verbs (`l`, `cw`, `space`, `?`, ...) or unmerged ticks still restore, with their original tape preserved verbatim so their snapshot bytes are unchanged. A forged tape containing a bare `seed` entry is rejected. Any malformed or tampered input falls back to `init(0)`.

## Verification

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/chain-blobs/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chain-blobs/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chain-blobs/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chain-blobs/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/chain-blobs/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chain-blobs/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chain-blobs/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app chain-blobs
```

- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
- `roc test pkgs/id/apps/chain-blobs/game/main.roc` runs the 52 inline `expect` checks in `game/Game.roc`.

## Fever Mode

Fever boards are seed-variant (see Mechanics) and deliberately not
documented move-by-move here: finding the trigger column is the puzzle,
and the paid `hint` is the in-game way to buy that information. Inline
`expect` tests cover full Fever clears to completion on multiple seeds
through the real input path, plus a top-out loss, `next` progression,
and snapshot round-trips of the whole run.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, `game/Game.roc:103-113`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:103-113`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`, `game/Game.roc:115-120`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:1832-1833` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  matching `app.toml:22-23` (`purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:103-113`, `Game.stdio_program` at `game/Game.roc:115-120`, 52 inline
  `expect` checks).
