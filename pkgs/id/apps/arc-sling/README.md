# Arc Sling

A pure-Roc deterministic integer slingshot ballistics puzzle inspired by _Angry Birds_ and _Scorched Earth_. Aim through seeded wind across **6 escalating destructible fortress stages**, trigger bridge-aware falling chain collapses, manage shot budgets and 3 shot types, earn 1–3 stars per stage and a campaign grade (S/A/B/C/D/F from total stars), read the always-visible goal/DANGER line under the playfield, buy a `hint` that lines up a real target shot for 50 pts, and inspect simultaneous prior failed arcs alongside winning arcs via `id-replay-overlay`.

## Shared Packages

- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — bounded simultaneous multi-attempt replay timeline (`max_attempts = 64`), filtering (`ByPlayer`, `WinnersOnly`, `FailuresOnly`, `LastN`), cumulative failure markers, and canonical `"id.replay-overlay/v1"` JSON encoding.
- `pkgs/id/packages/id-rng/` (`Rng`) — deterministic xorshift64 seeded wind generation per stage.

## Multi-Host Fit (All 8 Platforms)

Pure, zero-I/O, escape-free (`0x1B`-free), <= 78-column line-mode design supporting:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`, `web/arc-sling-web.wasm`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Stages (6 Escalating Fortresses)

| Stage | Name          | Wind Range | Shots | Heavy | Split | Par (3*/2*) | Targets |
| ----- | ------------- | ---------- | ----- | ----- | ----- | ----------- | ------- |
| 1     | Glass Outpost | -2..+2     | 4     | 1     | 1     | 1 / 2       | 1       |
| 2     | Timber Watch  | -3..+3     | 5     | 2     | 1     | 2 / 3       | 2       |
| 3     | Twin Arches   | -4..+4     | 5     | 2     | 2     | 2 / 3       | 2       |
| 4     | Stone Bastion | -4..+4     | 6     | 2     | 2     | 2 / 4       | 2       |
| 5     | Cascade Keep  | -4..+4     | 6     | 3     | 2     | 3 / 4       | 3       |
| 6     | Grand Citadel | -4..+4     | 7     | 3     | 3     | 3 / 5       | 3       |

Every stage is verified at test time to start 100% structurally supported (grounded pillars, vertical stacks, and horizontal lintel spans anchored within 5 cells on both sides).

## Ballistics & Physics

- **Grid**: `64 x 16` ASCII sky (`x` in `0..63`, `y` in `0..15`), sling launch origin at `(3, 2)`.
- **Closed-form integer parabola** (milli-cell scale `1000`, half-tick step `s` to prevent tunneling):
  - `x(s) = ox + (vx * s) / 2 + (wind_accel * s * s) / 8`
  - `y(s) = oy + (vy * s) / 2 - (gravity * s * s) / 8`
  - 5-degree integer sine lookup table with linear interpolation (`sin_x1000`, `cos_x1000`).
- **Materials**:
  - `G` **Glass** (1 HP) — `stone` and `split` shots shatter and pierce through.
  - `W`/`w` **Wood** (2 HP / 1 HP cracked).
  - `#`/`S`/`s` **Stone** (3 / 2 / 1 HP).
  - `T` **Target** (1 HP) — destroy all targets to clear the stage.
- **Chain-collapse physics**: Breaking a pillar removes support from overhead lintels and stacks. Unsupported blocks drop row-by-row, inflicting impact self-damage and crush damage on blocks/targets beneath them, triggering cascading collapses.
- **Shot types**:
  - `stone` — gravity `140`, `1` dmg, pierces destroyed glass/target (`pierce = 1`).
  - `heavy` — gravity `170`, `3` dmg + `1` Manhattan-1 splash damage.
  - `split` — gravity `135`, splits into 3 shards at apex (`vy <= 0`).

## Controls

| Command                        | Effect                                                    |
| ------------------------------ | --------------------------------------------------------- |
| `angle <5..85>` / `ang <n>`    | Set launch angle (clamped to `5..85` deg; bare `angle` shows usage) |
| `power <10..100>` / `pow <n>`  | Set launch power (clamped to `10..100`%; bare `power` shows usage) |
| `w`/`up`/`^`, `s`/`down`/`v`   | Adjust angle by `+5` / `-5` deg                           |
| `d`/`right`/`>`, `a`/`left`/`<` | Adjust power by `+5` / `-5`% (WASD: `d` is power, not down) |
| `fine-up/down/left/right`      | 1-unit aim nudges (space forms `fine up` etc. also work)  |
| `preview` / `p`                | Toggle trajectory preview dots (`.`)                      |
| `stone` / `heavy` / `split`    | Switch shot type (also `ammo <type>` / `shot <type>`)     |
| `fire` / `shoot` / `launch` / `f` / `space` / `" "` | Launch projectile through seeded wind |
| `hint`                         | Grid-search and line up a target-removing shot (-50 pts, floored at 0) |
| `goal` / `score`               | Show the goal/DANGER line / score, stars, and grade       |
| `next` / `n`                   | Next stage after clearing; after a loss, retry the stage; after victory, start a new-seed campaign |
| `retry` / `restart`            | Retry current stage; score/blocks/collapses restore to stage-entry snapshot (no retry farming), replay ghosts retained |
| `reset`                        | Restart campaign from Stage 1 with current seed, keeping preview toggle and aim |
| `seed <n>`                     | Start a fresh deterministic campaign with seed `n`, keeping preview toggle |
| `overlay` / `replays`          | Toggle multi-replay overlay summary view                  |
| `legend` / `l`                 | Toggle ASCII symbol legend                                |
| `help` / `h` / `?`             | Toggle command help                                       |
| `records`                      | Toggle canonical JSON export (`stdio_program` and `view`) |

The playfield declares its button row in view text —
`[^] [v] [<] [>] [FIRE] [Stone] [Heavy] [Split] [Hint] [Next] [Retry] [Reset]` —
so the host default-controls deck, auto text box, and Quake terminal all
drive the same commands. Above it, the goal line states targets/shots/par,
turns into a `DANGER:` warning when shots run low (last shot, or no more
shots than targets), and reports the campaign grade on victory. Unknown or
bare commands answer with usage instead of failing silently.

## ASCII Symbols

- `Y` / `|` — slingshot origin `(3, 2)`
- `.` — live aim preview parabola
- `:` — prior failed shot ghost arc (`id-replay-overlay`)
- `x` — failed impact marker (`Overlay.failure_markers`)
- `*` — winning / target-hit shot arc
- `G`, `W`/`w`, `#`/`S`/`s`, `T` — Glass, Wood, Stone, and Target

## Export & Save Schemas

### `records` JSON

Emits a single compact JSON object containing:

- `app_id`: `"arc-sling"`
- `seed`, `stage`, `total_stages`, `stages_cleared`, `stars`, `stage_stars`, `grade`, `score`
- `shots_fired`, `shots_left`, `targets_left`, `blocks_broken`, `collapses`
- `wind`, `angle`, `power`, `ammo`, `phase`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline from `Overlay.encode_json`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `AS1:<seed>:<command_count>:<semicolon_separated_commands>`.
`restore` strictly validates the `AS1` header, canonical decimal `seed` (`< 1000000`) and `command_count`, replays the command tape from `init(seed)`, and confirms `snapshot(replayed) == raw`. Any malformed or tampered token falls back cleanly to `init(0)`.

## Manifest (`app.toml`)

- **App**: `id = "arc-sling"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics", "puzzle", "replay-overlay"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/arc-sling"`, `wasm_bundle = "web/arc-sling-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/arc-sling/game/main.roc
roc check pkgs/id/apps/arc-sling/program/main.roc
roc check pkgs/id/apps/arc-sling/web/main.roc
roc check pkgs/id/apps/arc-sling/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app arc-sling
```

All 43 authored `expect` tests pass (covering aiming bounds, hint lining up a real target shot at a points cost, next-after-loss retry and next-after-victory new-seed campaign with grade, goal/DANGER line and button row, word aliases and loud invalid input, reset/seed preserving preview setup with snapshot round-trip, wind deflection, integer parabola determinism, glass/wood/stone HP & bridge chain collapses, split/heavy shot mechanics, Stage 1 solvability and full 6-stage campaign win, failing out of shots, `id-replay-overlay` ghost tracking, `AS1:` snapshot round-trip & malformed fallback, `records` JSON, `stdio_program` records toggle, and escape-free <= 78-col rendering).
