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

`game/Game.roc` emits the empty `wants` envelope `{"v":1,"subscribe":[],"requests":[]}` and carries 35 inline `expect` checks.

## Mechanics

- **6x12 Well** with 4 blob colors (`R`, `G`, `B`, `Y`) and nuisance/stone blobs (`#`) in higher stages.
- **Rotation & Wall Kicks**: CW (`rot`/`cw`/`w`) and CCW (`ccw`/`q`) with classic single-step wall/floor/ceiling/obstacle kicks.
- **Independent-Blob Gravity**: When a pair locks over a ledge, each blob settles independently down its own column.
- **BFS Flood-Fill Pops**: 4+ orthogonally connected same-color blobs pop together, clearing orthogonally adjacent `#` stones.
- **Escalating Chain Multipliers**: Wave points are `(popped_colors * 10 + cleared_nuisance * 15) * mult`, where `mult` scales `1x`, `4x`, `8x`, `16x`, `32x`, ...
- **Modes**:
  - `stage` (default): Stages `1..5` with 0, 4, 8, 12, and 16 nuisance stones and clear score targets (`80`, `160`, `280`, `400`, `600`). Clear all stones and reach the target score to win.
  - `endless`: Empty well with no target score cap.
  - `fever`: Pre-built sequential 3-chain stair pattern with an adjacent nuisance stone. Dropping the opening pair into column 4 (`right`, `right`, `drop`) triggers `1x -> 4x -> 8x` (`535` pts, `12` colored pops, `1` stone cleared).
- **Top-Out**: Game ends with `phase = "lost"` when column `2`, row `0` is occupied after cascades settle.
- **Multi-Attempt Replay Overlay**: Stage clears, top-outs, and mid-run board switches archive attempts into `id-replay-overlay` with full frame history and failure markers.

## Controls

| Command                      | Effect                                                                 |
| ---------------------------- | ---------------------------------------------------------------------- |
| `left` / `l` / `a`           | Move falling pair left                                                 |
| `right` / `r` / `d`          | Move falling pair right                                                |
| `rot` / `cw` / `w`           | Rotate clockwise (with wall kick)                                      |
| `ccw` / `q`                  | Rotate counter-clockwise (with wall kick)                              |
| `down` / `s`                 | Soft drop 1 row (locks when blocked)                                   |
| `drop` / `space`             | Hard drop and resolve cascades                                         |
| `tick`                       | Host gravity: pair falls 1 row (2 rows at stage 3+ or 20+ pieces), locks when blocked; spawn blockage (col 2 rows 0–1) is top-out |
| `stage <1..5>`               | Switch to `stage` mode and load stage `1..5`                           |
| `mode endless\|fever\|stage` | Switch game mode                                                       |
| `hint`                       | Run greedy simulation over all `(col, dir)` drops and report best move |
| `seed <n>`                   | Re-seed deterministically (`n % 1000000`)                              |
| `reset`                      | Reset for the current seed                                             |
| `replay`                     | Toggle ASCII replay overlay summary (`id.replay-overlay/v1`)           |
| `records`                    | Toggle raw JSON export (`program` and `stdio_program`)                 |
| `help` / `?`                 | Toggle help screen                                                     |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object containing:

- `app_id`: `"chain-blobs"`
- `seed`, `mode`, `stage`, `phase`, `score`, `max_chain`, `pops`, `nuisance_left`, `nuisance_cleared`, `pieces_locked`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline JSON from `Overlay.encode_json`
- `app_result`: `{ "app_id": "chain-blobs", "result_kind": "score", "players": ["p1"], "score": <score>, "outcome": <phase>, "summary": ... }`

### Canonical Snapshot / Restore

`snapshot` emits `CB1:<seed>:<count>:<semicolon_separated_commands>`.
`restore` strictly validates the `CB1` tag, canonical decimal `seed` (`< 1000000`) and `count`, replays every command from `init(seed)`, and verifies `snapshot(replayed) == raw`. Any malformed or tampered input falls back to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/chain-blobs/game/main.roc
roc check pkgs/id/apps/chain-blobs/program/main.roc
roc check pkgs/id/apps/chain-blobs/web/main.roc
roc check pkgs/id/apps/chain-blobs/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app chain-blobs
```

## Verified Fever 3-Chain Run (Seed 0)

Verified by `expect` tests #23, #29, and #33 in `game/Game.roc`:

| Step | Command                  | Result                                                                                                                                                                                |
| ---- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | `mode fever`             | 3-chain stair ready; 1 stone `#` at `(5,10)`; `active = (Red, Yellow)` at `(2,1)` `Up`                                                                                                |
| 1    | `hint`                   | `Hint: col 4, rot Up (+535, 3-chain).`                                                                                                                                                |
| 2    | `right`, `right`, `drop` | `1x`: 4 Red + 1 `#` (`55`); `4x`: 4 Green (`160`); `8x`: 4 Blue (`320`). Total `535`, `max_chain = 3`, `pops = 12`, `phase = won`, attempt recorded as `cleared` in `replay_overlay`. |
