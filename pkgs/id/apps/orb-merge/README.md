# Orb Merge

A deterministic Suika-style integer-board physics drop and merge puzzle written in pure Roc, wrapping two shared packages:

- [`pkgs/id/packages/id-orb-merge/`](../../packages/id-orb-merge/package.roc) (`Contact`, `Drop`, `Game`) — integer-board circle radius table (tiers 1–10), canonical contact resolution, vertical landing with wall clipping and support detection, and seeded 3-orb preview queue in an `800 x 900` arena.
- [`pkgs/id/packages/id-replay-overlay/`](../../packages/id-replay-overlay/package.roc) (`Overlay`) — bounded multi-attempt replay timeline with drop/merge/top-out frames, failure markers, and canonical `id.replay-overlay/v1` JSON export.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **Arena**: `800 x 900` integer board units rendered as a `40 x 15` ASCII playfield with a live side panel showing the 3-orb next queue, aim coordinate, drop landing scout, merge/combo counters, danger indicator, and target tier.
- **Tiers (1–10)**: `1` Pebble (r40), `2` Drop (r55), `3` Bead (r72), `4` Amber (r94), `5` Jade (r120), `6` Cobalt (r150), `7` Ruby (r188), `8` Pearl (r235), `9` Solar (r292), `A` Nova (r360).
- **Chain merges & combo multipliers**:
  - Each drop runs `OrbGame.play` for the vertical drop and first contact, then resolves up to 16 subsequent chain contacts via `Contact.resolve` while keeping merged orbs clipped inside the arena.
  - Chain step `k` (1-indexed within a drop) producing tier `T` contributes `T * T * k` base points.
  - Consecutive merging drops increment `combo` (`x1`, `x2`, `x3`, ...); a non-merging drop resets `combo` to `0`. Drop score gain is `chain_base * combo`.
- **Target tier progression**: Starts at `T4 Amber`. Whenever `best_tier` reaches `target_tier`, awards a `target_tier * 25` bonus, increments `targets_cleared`, and advances `target_tier` up to `T10 Nova`. Reaching Nova wins immediately: the run ends (`phase = "won"`), the final +250 target bonus is paid exactly once, and further drops are refused.
- **Overflow danger line & game over**:
  - Visible dashed danger line at `y <= 180`. Any settled orb whose top edge (`y - radius`) crosses `<= 180` raises `in_danger` (`[DANGER]`).
  - A blocked drop (`TopOut` or `Full` from `Drop.land`) ends the run (`phase = "top_out"`) and records a failure marker in the replay overlay. Reaching 256 accepted drops ends the run (`phase = "turn_limit"`).
- **Deterministic seeding**: `init(seed)` and `seed <n>` normalize `seed mod 1_000_000` and produce identical orb sequences, physics, scores, snapshots, and JSON exports.

## Controls

| Command                  | Effect                                                                |
| ------------------------ | --------------------------------------------------------------------- |
| `left` / `a` / `h`       | Aim left by 40 board units (1 column)                                 |
| `right` / `d` / `l`      | Aim right by 40 board units (1 column)                                |
| `col <0-20>`             | Aim directly at column `n` (`x = n * 40`)                             |
| `x <0-800>`              | Aim directly at exact integer board coordinate `x`                    |
| `drop` / `space` / `" "` | Drop the next orb at the current aim position                         |
| `drop <0-800>`           | Aim at `x` and drop immediately                                       |
| `scout`                  | Preview landing `y`, support (`floor` or `stack`), and merge outcome  |
| `next`                   | Show the 3-orb preview queue without advancing the RNG                |
| `orbs`                   | Toggle exact integer orb list inspector (`id:tT@x,y`)                 |
| `trace` / `replay`       | Toggle `id-replay-overlay` attempt timeline & failure markers         |
| `seed <n>`               | Restart with normalized deterministic seed `n mod 1_000_000`          |
| `reset` / `retry`        | Archive the current run into the replay overlay and restart same seed |
| `records`                | Toggle raw JSON export (`stdio_program` and `view`)                   |
| `help` / `legend`        | Toggle command reference or tier radius legend                        |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object containing:

- `app_id`: `"orb-merge"`
- `seed`, `turns`, `score`, `best_tier`, `target_tier`, `targets_cleared`, `merges`, `chain_merges`, `combo`, `best_combo`, `orbs`, `in_danger`, `over`, `phase`, `aim_x`, `next`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline JSON from `Overlay.encode_json`
- `app_result`: `{ "app_id": "orb-merge", "result_kind": "score", "players": ["p1"], "score", "outcome", "summary" }`

### Canonical Snapshot / Restore

`snapshot` produces `OM1:<seed>:<count>:<tape>`, where `<tape>` is `;`-separated canonical commands.
`restore` strictly validates the `OM1` prefix, canonical decimal `seed` (`< 1_000_000`) and `count` (`<= 512`), replays every command from `init(seed)`, and verifies `snapshot(replayed) == raw`. Any malformed or tampered input falls back cleanly to `init(0)`.

## Manifest (`app.toml`)

- **App**: `id = "orb-merge"`, `version = "0.1.0"`, `primary_genre = "casual"`, `genres = ["casual", "physics", "merge", "replay-overlay"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/orb-merge"`, `wasm_bundle = "web/orb-merge-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/orb-merge/game/main.roc
roc check pkgs/id/apps/orb-merge/program/main.roc
roc check pkgs/id/apps/orb-merge/web/main.roc
roc check pkgs/id/apps/orb-merge/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app orb-merge
```
