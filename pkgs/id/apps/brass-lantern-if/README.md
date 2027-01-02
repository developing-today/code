# Brass Lantern IF

A featured pure-Roc interactive fiction anthology inspired by classic parser adventures (_Zork_, _Colossal Cave_). It integrates all three episodes and all five modules of `pkgs/id/packages/id-brass-lantern/`:

1. **Episode 1 — Signal Bell** (`Episode`, `Checkpoint`): restore a harbor signal bell using a brass lantern and lamp oil (`BL1:...`).
2. **Episode 2 — Floodgate** (`Floodgate`, `FloodgateCheckpoint`): fit a valve wheel, drain the race, raise the floodgate, and escort the keeper (`BL3:...`).
3. **Episode 3 — Harbor** (`Harbor`): coil the rescue line, read the harbor log, steer the beacon east, and rescue the fogbound pilot (`BL2:...`).

## Multi-Host Fit (8 Platforms)

Pure, zero-I/O, deterministic, escape-free (`0x1B`-free, <= 78 columns) line-mode output supporting:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` line-mode native host entrypoint (`Game.stdio_program`, toggling raw JSON on `"records"`).

## Manifest & Capabilities

`app.toml` declares app ID `brass-lantern-if` (`name = "Brass Lantern IF"`, `version = "0.1.0"`, `primary_genre = "interactive-fiction"`, `genres = ["interactive-fiction", "bbs-door", "adventure"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/brass-lantern-if` (`mode = "adapter"`, `wasm_bundle = "web/brass-lantern-if-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc:1820-1821` returns `"{}"` from `wants` (`wants = |_m| "{}"`, per [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)), and the module carries 54 inline `expect` checks.

## Controls

| Command                                            | Effect                                                                                              |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `look` / `l`                                       | Describe the current room (no oil burned)                                                           |
| `go <dir>` / `n`/`s`/`e`/`w`/`u`/`d`               | Move between rooms (`north`/`south`/`east`/`west`/`up`/`down`)                                      |
| `take <item>` / `get <item>`                       | Pick up an item (`lantern`, `oil`, `wheel`, `line`/`rope`)                                          |
| `drop <item>`                                      | Guarded refusal (quest items are never left behind)                                                 |
| `use <item>`                                       | Context-sensitive action (`lamp`, `bell`, `note`, `wheel`, `pump`, `gate`, `keeper`, `log`, `line`) |
| `examine <item>` / `x <item>`                      | Inspect room objects & unlock up to 12 discoveries (+5 pts each)                                    |
| `inv` / `i` / `inventory`                          | Show inventory, oil remaining, and cleared episodes                                                 |
| `episode 1\|2\|3` / `ep 1\|2\|3` / `next` / `prev` | Switch between Signal Bell, Floodgate, and Harbor without losing progress                           |
| `hint`                                             | Context-sensitive hint for the active episode (game-over guidance when out of oil)                  |
| `goal` / `objective`                               | Current objective, score/rank, oil, and episodes cleared                                            |
| `undo`                                             | Undo the previous state-changing command (up to 32 steps)                                           |
| `saves` / `checkpoints`                            | Show inner `BL1`/`BL3`/`BL2` tokens and the outer anthology save                                    |
| `score` / `status`                                 | Show score breakdown (max 400 pts)                                                                  |
| `oil` / `lantern`                                  | Check remaining lantern oil turns (seed budget: 40/34/28 for seed % 3 = 0/1/2)                      |
| `seed [0..999999]`                                 | Inspect or switch deterministic weather seed and restart                                            |
| `legend` / `map`                                   | Show anthology legend and map key                                                                   |
| `help` / `?`                                       | Show anthology and active-episode engine verbs                                                      |
| `records`                                          | Toggle records summary (raw JSON in `roc-stdio`)                                                    |
| `reset` / `restart` / `again`                      | Restart the anthology under the current seed                                                        |
| `new` / `new seed`                                 | Start a fresh run on the next seed (wraps 999999 → 0)                                               |
| `quit` / `exit` / `q`                              | Friendly no-quit guidance pointing at `reset`/`new`                                                 |

### Episode-Specific Verbs

- **Episode 1 (Signal Bell):** `take lantern`, `take oil`, `light lantern`, `ring bell`
- **Episode 2 (Floodgate):** `read note`, `take wheel`, `fit wheel`, `drain`, `raise gate`, `escort keeper`
- **Episode 3 (Harbor):** `read log` (`read harbor log`), `take line` (`take rope`), `aim east`, `aim west`, `throw line`

Every view states the current **goal** (next milestone for the active episode) and declares a **button row** in the view text — `Buttons: [look] [hint] [inv] [score] [undo] [goal] [help]`, a `Move:` row, per-episode `Actions:` (e.g. `[take lantern] [take oil] [light lantern] [ring bell]`), and a `Meta:` row (`[episode 1] [episode 2] [episode 3] [reset] [new]`); win/lose states swap in `[new] [reset] [score] [records]` / `[undo] [reset] [new]`. Hosts may lift the `[verb]` tokens as tappable buttons, and bracketed labels typed verbatim (e.g. `[take lantern]`) parse as the bare command; the typed-command text box always stays live. Aliases collapse to **canonical history keys** in the prompt/undo history (`l`→`look`, `get lantern`→`take lantern`, `go e`→`east`, `x lamp`→`examine lantern`, `ep bell`/`next`→`episode N`), and unknown or malformed commands always answer with guidance instead of a silent no-op (only the host `tick` heartbeat is silent).

**Win/lose:** clear all 3 episodes to win. Oil burns on every state-changing move; at 0 oil with episodes uncleared the run is **lost** (`outcome: "lost"`, GAME OVER button row, no further moves or discovery scoring) until `undo`, `reset`, or `new`. Winning on the last drop of oil still wins.

## Scoring (400 pts max)

- **Episode 1 (Signal Bell):** 100 pts (lantern +15, oil +20, lit +25, bell rung +40)
- **Episode 2 (Floodgate):** 120 pts (wheel +20, fitted +25, drained +25, raised +25, keeper safe +25)
- **Episode 3 (Harbor):** 100 pts (line +25, beacon east +30, pilot safe +45)
- **Discoveries:** 60 pts (12 unique examine/read clues at +5 pts each)
- **All-Clear Bonus:** 20 pts when all 3 episodes are cleared
- **Rank (derived, no extra points):** New Arrival (0), Deckhand (>0), Apprentice Keeper (≥120), Lantern Keeper (≥240), Keeper of the Light (≥340), Harbor Legend (400)

## Export & Save Schemas

### `records` JSON

Emits a single JSON object containing `app_id`, `seed`, `episode`, `episode_name`, `episodes_cleared`, `ep1_cleared`, `ep2_cleared`, `ep3_cleared`, `oil`, `max_oil`, `turns`, `discoveries`, `max_discoveries`, `score`, `max_score`, `outcome` (`playing`/`won`/`lost`), `checkpoints` (`ep1`, `ep2`, `ep3`), `snapshot`, and `app_result` (`result_kind: "completion"`).

### Canonical Snapshot / Restore

`snapshot` produces:

```text
BL1:<seed>:<ep>:<ep1_body>:<ep2_body>:<ep3_body>:<oil>:<turns>:<disc_mask>
```

Fresh run (seed `0`): `BL1:0:1:E0000:Q00000:P000:40:0:0` (oil field is the seed budget; legacy saves with up to 60 oil still restore byte-for-byte).

`restore` strictly validates canonical decimal fields, bounds, and all three episode bodies via `Checkpoint.restore`, `FloodgateCheckpoint.restore`, and `Harbor.restore`, then verifies `snapshot(restored) == raw`. Any malformed, unknown-version, padded, or unreachable save falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/brass-lantern-if/game/main.roc
roc check pkgs/id/apps/brass-lantern-if/program/main.roc
roc check pkgs/id/apps/brass-lantern-if/web/main.roc
roc check pkgs/id/apps/brass-lantern-if/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app brass-lantern-if
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
