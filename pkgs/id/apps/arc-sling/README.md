# Arc Sling

A pure-Roc deterministic integer slingshot ballistics puzzle inspired by _Angry Birds_ and _Scorched Earth_. Aim through seeded wind across **6 escalating destructible fortress stages**, trigger bridge-aware falling chain collapses, manage shot budgets and 3 shot types, earn 1–3 stars per stage and a campaign grade (S/A/B/C/D/F from total stars), read the always-visible goal/DANGER line under the playfield, buy a `hint` that lines up a real target shot for 50 pts (paid from score, any remainder carried as debt collected from future shot earnings — never free, capped at 3 lined-up hints per stage, and retry/reset/seed cannot refund it or reset the cap), earn capped mercy shots after a loss (+1 per failed attempt, max +2, charged 25 pts each through the same assist-debt ledger so failing on purpose is never free and mercy shots cannot inflate the clear bonus), and inspect simultaneous prior failed arcs alongside winning arcs via `id-replay-overlay`.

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

| Command                                             | Effect                                                                                                                                                                                                                   |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `angle <5..85>` / `ang <n>`                         | Set launch angle (clamped to `5..85` deg; bare `angle` shows usage)                                                                                                                                                      |
| `power <10..100>` / `pow <n>`                       | Set launch power (clamped to `10..100`%; bare `power` shows usage)                                                                                                                                                       |
| `w`/`up`/`^`, `s`/`down`/`v`                        | Adjust angle by `+5` / `-5` deg                                                                                                                                                                                          |
| `d`/`right`/`>`, `a`/`left`/`<`                     | Adjust power by `+5` / `-5`% (WASD: `d` is power, not down)                                                                                                                                                              |
| `fine-up/down/left/right`                           | 1-unit aim nudges (space forms `fine up` etc. also work)                                                                                                                                                                 |
| `preview` / `p`                                     | Toggle preview dots (`.`; launch arc only, stops at x=25 so it is calibration, not a free exact-impact oracle)                                                                                                           |
| `stone` / `heavy` / `split`                         | Switch shot type (also `ammo <type>` / `shot <type>`)                                                                                                                                                                    |
| `fire` / `shoot` / `launch` / `f` / `space` / `" "` | Launch projectile through seeded wind                                                                                                                                                                                    |
| `hint`                                              | Grid-search and line up a target-removing shot (50 pts; unpaid remainder becomes debt, max 3 lined-up hints per stage, see below)                                                                                        |
| `goal` / `score`                                    | Show the goal/DANGER line / score, stars, and grade                                                                                                                                                                      |
| `next` / `n`                                        | Next stage after clearing; after a loss, retry the stage; after victory, start a new-seed campaign                                                                                                                       |
| `retry` / `restart` / `again`                       | Retry current stage; score/blocks/collapses restore to stage-entry snapshot (no retry or hint-refund farming), replay ghosts and aim retained; after a loss, +1 mercy shot per failed attempt (cap +2, 25 pts debt each) |
| `reset`                                             | Restart campaign from Stage 1 with current seed, keeping preview toggle and aim; total hint cost carries over as debt unless the campaign was won                                                                        |
| `seed <0..999999>`                                  | Start a fresh deterministic campaign with seed `n` (out-of-range rejected, not wrapped), keeping preview toggle; hint debt carries as with `reset`                                                                       |
| `overlay` / `replays`                               | Toggle multi-replay overlay summary view                                                                                                                                                                                 |
| `legend` / `l`                                      | Toggle ASCII symbol legend                                                                                                                                                                                               |
| `help` / `h` / `?`                                  | Toggle command help                                                                                                                                                                                                      |
| `records`                                           | Toggle canonical JSON export (`stdio_program` and `view`)                                                                                                                                                                |

The playfield (and help/legend/overlay views) declare state-aware button
rows in view text, with labels that are exact commands and no dead buttons:

```
Buttons: [^] [v] [<] [>] [fire] [stone] [heavy] [split] [hint] [retry] [reset]
Buttons: [preview] [goal] [score] [help] [legend] [overlay] [records]
```

While playing there is no `[next]`, and `[heavy]`/`[split]` disappear once
that ammo is spent; once cleared or failed the primary row becomes
`Buttons: [next] [retry] [reset]`. The host default-controls deck, auto
text box, and Quake terminal all drive the same commands: input is
canonicalised before it reaches the command tape (case-insensitive, one
pair of `[brackets]` stripped, whitespace collapsed, aliases such as
`w`/`shoot`/`fine up`/`ang 50` mapped to `up`/`fire`/`fine-up`/`angle 50`),
so every surface records the identical tape. Above the buttons, the `GOAL:`
line states targets/shots/par and the current grade, turns into a
`DANGER:` warning when shots run low (last shot, or no more shots than
targets), and reports the campaign grade on victory. Empty, unknown,
bare, extra-word (`reset junk` does not wipe), delimiter-bearing
(`reset;`), and control/non-ASCII-bearing inputs all answer with a loud
`ERROR:` notice and zero gameplay change (inspect view, aim, shots, and
score all preserved) instead of failing silently or being partially
ignored; huge angle/power numbers clamp in their own direction rather
than wrapping. Win escalates through the 6 stages; loss eases via the
capped, debt-charged mercy shots above.

**Hint economy:** a lined-up hint always costs the full 50 pts — paid from
score immediately, with any remainder carried as `hint_debt` and collected
from future shot earnings before they raise the score. Retry restores the
stage-entry snapshot without refunding hint cost, and `reset`/`seed` carry
the campaign's total hint cost over as debt (hint knowledge survives a
restart), so there is no hint-refund loop; only paying the debt down or
starting the next campaign after victory clears it. A hint that finds no
target shot in its grid lines nothing up and is explicitly uncharged.
At most 3 lined-up hints per stage (one per target at most); the cap
survives retry, and a refused hint charges and moves nothing. Mercy
shots share the ledger: each grant adds 25 to the stage/campaign assist
cost, so their debt likewise survives retry/reset/seed/restore, and
the clear bonus is computed from the stage's base budget so extra
mercy shots left over cannot inflate it.

## ASCII Symbols

- `Y` / `|` — slingshot origin `(3, 2)`
- `.` — live aim preview dots (launch arc only, x<=25)
- `:` — prior failed shot ghost arc (`id-replay-overlay`)
- `x` — failed impact marker (`Overlay.failure_markers`)
- `*` — winning / target-hit shot arc
- `G`, `W`/`w`, `#`/`S`/`s`, `T` — Glass, Wood, Stone, and Target

## Export & Save Schemas

### `records` JSON

Emits a single compact JSON object containing:

- `app_id`: `"arc-sling"`
- `seed`, `stage`, `total_stages`, `stages_cleared`, `stars`, `stage_stars`, `grade`, `score`, `hint_debt`, `campaign_hint_cost`, `stage_hints`, `stage_fails`, `mercy_shots`
- `shots_fired`, `shots_left`, `targets_left`, `blocks_broken`, `collapses`
- `wind`, `angle`, `power`, `ammo`, `phase`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline from `Overlay.encode_json`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `AS1:<seed>:<command_count>:<semicolon_separated_commands>`
with canonical commands only (aliases/brackets are canonicalised before
the tape). `restore` strictly validates the `AS1` header, canonical
decimal `seed` (`< 1000000`) and `command_count` (matching the tape,
`<= 480`), replays the tape from `init(seed)`, and preserves the original
tape verbatim so `snapshot(restored) == raw` byte-identically — including
legacy tapes holding alias forms (`w`, `shoot`, `fine up`, `ang 50`).
Entries a real tape could never contain (uppercase, `[brackets]`,
tabs/control/non-ASCII, empty or over-long entries) and any other
malformed or tampered token fall back cleanly to `init(0)`; a tape can
only ever reach states reachable by playing those commands. The tape
is never truncated: at 480 commands further input is refused with a
loud `ERROR:` and zero gameplay change, so a snapshot always restores
exactly the state that was saved (legacy `AS1` tapes, including alias
forms, still restore byte-identically; their replay now applies the
mercy/hint-cap/preview rules above).

## Manifest (`app.toml`)

- **App**: `id = "arc-sling"`, `name = "Arc Sling"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics", "puzzle", "replay-overlay"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/arc-sling"`, `wasm_bundle = "web/arc-sling-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:2044-2045` returns `wants = |_m| "{}"`; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh`)

## Verification

```bash
nix develop ./pkgs/id --command bash -c '
  roc test pkgs/id/apps/arc-sling/game/main.roc &&
  roc check pkgs/id/apps/arc-sling/program/main.roc &&
  roc check pkgs/id/apps/arc-sling/web/main.roc &&
  roc check pkgs/id/apps/arc-sling/stdio/main.roc
'
python3 -I pkgs/id/scripts/roc_app_census.py --check --app arc-sling
```

All 56 authored `expect` tests pass (covering aiming bounds with at-bound feedback, hint lining up a real target shot at a points cost plus hint-debt retry/reset/seed refund-loop closure and the 3-per-stage hint cap surviving retry, capped debt-charged mercy shots after losses with no clear-bonus inflation or reset refund, preview dots stopping at x=25 instead of acting as a free impact oracle, next-after-loss retry and next-after-victory new-seed campaign with grade, GOAL/DANGER line and state-aware `Buttons:` rows with no dead buttons, alias/bracket/case canonicalisation to a byte-identical tape with legacy alias-tape restore and forged-tape fallback, loud `ERROR:` zero-change empty/extra-word/delimiter/non-ASCII/out-of-range-seed input and huge-number clamping without wrap, full-tape refusal instead of silent truncation with exact snapshot restore at the cap, toggle-off and inspect-view feedback, reset/seed preserving preview setup with snapshot round-trip, wind deflection, integer parabola determinism, glass/wood/stone HP & bridge chain collapses, split/heavy shot mechanics, Stage 1 solvability and full 6-stage campaign win to grade and next campaign, losing out of shots twice and recovering, grade boundaries, `id-replay-overlay` ghost tracking, `AS1:` snapshot round-trip & malformed fallback, `records` JSON including hint debt and mercy shots, `stdio_program` records toggle, and escape-free <= 78-col rendering).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:118-128`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`, `game/Game.roc:135`) targeting the native `x64musl` and `arm64musl` 3-callback stdio
  platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:2044-2045` returns `"{}"` (no live
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in `app.toml` under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and the
  [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol).

## Manifest Drift Audit

- **Audit Anchor:** `86ef04cf553c` (`origin/main`)
- **Manifest (`app.toml`):** `id = "arc-sling"`, `name = "Arc Sling"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres` = [`arcade`, `physics`, `puzzle`, `replay-overlay`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/arc-sling"`), `[platforms]` (all 8 standard targets, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/arc-sling-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `game/Game.roc` (2927 lines) exports `program` (`L128`) and `stdio_program` (`L135`), declares `wants = |_m| "{}"` (`L2044-2045`), and defines 56 inline `expect` assertions (`L2224-2920`). Entrypoints `program/main.roc:L10` (`Game.program`), `web/main.roc:L17` (`Game.program`), and `stdio/main.roc:L10` (`Game.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
