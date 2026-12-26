# Brass Lantern IF

A featured pure-Roc interactive fiction anthology inspired by classic parser adventures (_Zork_, _Colossal Cave_). It integrates all three episodes and all five modules of `pkgs/id/packages/id-brass-lantern/`:

1. **Episode 1 — Signal Bell** (`Episode`, `Checkpoint`): restore a harbor signal bell using a brass lantern and lamp oil (`BL1:...`).
2. **Episode 2 — Floodgate** (`Floodgate`, `FloodgateCheckpoint`): fit a valve wheel, drain the race, raise the floodgate, and escort the keeper (`BL3:...`).
3. **Episode 3 — Harbor** (`Harbor`): coil the rescue line, read the harbor log, steer the beacon east, and rescue the fogbound pilot (`BL2:...`).

## Multi-Host Fit (8 Platforms)

Pure, zero-I/O, deterministic, escape-free (`0x1B`-free, <= 78 columns) line-mode output supporting:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-mode native host entrypoint (`Game.stdio_program`, toggling raw JSON on `"records"`).

## Manifest & Capabilities

`app.toml` declares app ID `brass-lantern-if` (`name = "Brass Lantern IF"`, `version = "0.1.0"`, `primary_genre = "interactive-fiction"`, `genres = ["interactive-fiction", "bbs-door", "adventure"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/brass-lantern-if` (`mode = "adapter"`, `wasm_bundle = "web/brass-lantern-if-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` envelope `{}`.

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
| `hint`                                             | Context hint, max 6/run, escalating debt 5/10/15… pts (free when won/lost)                        |
| `goal` / `objective`                               | Current objective, score/rank, oil, and episodes cleared                                            |
| `undo`                                             | Undo previous state-changing command (32 steps; 1st free, then debt 2/4/6…; never erases debt/bank) |
| `saves` / `checkpoints`                            | Show inner `BL1`/`BL3`/`BL2` tokens and the outer anthology save                                    |
| `score` / `status`                                 | Show score breakdown (max 400 pts)                                                                  |
| `oil` / `lantern`                                  | Check remaining lantern oil turns (seed budget: 40/34/28 for seed % 3 = 0/1/2)                      |
| `seed [0..999999]`                                 | Inspect/switch seed (oil tier + rescue channel: even=east, odd=west); bank/debt kept, abandon fee  |
| `legend` / `map`                                   | Show anthology legend and map key                                                                   |
| `help` / `?`                                       | Show anthology and active-episode engine verbs                                                      |
| `records`                                          | Toggle records summary (raw JSON in `roc-stdio`)                                                    |
| `reset` / `restart` / `again`                      | Mid-run: replay seed (+10 abandon debt). After win/loss: next seed, harder/eased round, debt rules  |
| `new` / `new seed`                                 | Next seed (wraps 999999 → 0); win escalates, loss eases, mid-run abandon fee; bank/debt carried    |
| `quit` / `exit` / `q`                              | No-quit guidance; erases nothing (debt/bank stay)                                                   |

### Episode-Specific Verbs

- **Episode 1 (Signal Bell):** `take lantern`, `take oil`, `light lantern`, `ring bell`
- **Episode 2 (Floodgate):** `read note`, `take wheel`, `fit wheel`, `drain`, `raise gate`, `escort keeper`
- **Episode 3 (Harbor):** `read log` (`read harbor log`), `take line` (`take rope`), `aim east`, `aim west`, `throw line`

Every view states **Goal**, **Danger** (oil burn / low-oil tiers), and **Score** (net score, S–F grade, bank, round, debt, hints) lines, and declares state-aware **button rows** — every row starts `Buttons:` and lists exact accepted command strings for the current room/state only (core `[look] [hint] [inv] [score] [undo] [goal] [help]`, current exits, current-room actions such as `[take lantern] [examine lantern] [examine stair]`, and `[episode 1] [episode 2] [episode 3] [next] [reset] [new]`; no `[north]` into the dark stair, no `[fit wheel]` away from the pump, no `[hint]` past the cap; win/lose swap in their own rows). Hosts may lift the `[verb]` tokens as tappable buttons; the typed-command text box / Quake terminal always stays live with the same commands. Aliases collapse to **canonical history keys** (`l`→`look`, `get lantern`→`take lantern`, `go e`→`east`, `x lamp`→`examine lantern`, `ep bell`/`next`→`episode N`), and junk, cross-episode, or malformed input is a loud `ERROR: … Nothing changed.` with zero game-state change (only the host `tick` heartbeat is silent).

**Seed varies the solution:** seed sets weather, the oil budget (40/34/28 for seed % 3 = 0/1/2), and the rescue channel — even seeds aim the beacon **east** (legacy), odd seeds **west**; the harbor log, objective, examine text, and hint state the channel for the current seed, so a memorised `aim east` fails on odd seeds. Seed 0 is the legacy layout.

**Win/lose & campaign:** clear all 3 episodes to win. Oil burns on every state-changing move; at 0 oil with episodes uncleared the run is **lost** (`outcome: "lost"`, GAME OVER button row, no further moves or discovery scoring) until `undo`, `reset`, or `new`. Winning on the last drop of oil still wins. A win **banks** the net score once (undo-and-rewin and re-winning the last-banked seed pay nothing) and the next round trims oil by 2 (floor 24 = perfect play), clearing debt/hint counters. A loss counts once, caps the grade at D, and retry advances the seed with +4 ease oil and an eased round — but **keeps debt and hint/undo counters**. Mid-run `reset`/`new`/`seed` abandonment costs +10 debt; `quit` erases nothing.

## Scoring (400 pts max)

- **Episode 1 (Signal Bell):** 100 pts (lantern +15, oil +20, lit +25, bell rung +40)
- **Episode 2 (Floodgate):** 120 pts (wheel +20, fitted +25, drained +25, raised +25, keeper safe +25)
- **Episode 3 (Harbor):** 100 pts (line +25, beacon east +30, pilot safe +45)
- **Discoveries:** 60 pts (12 unique examine/read clues at +5 pts each)
- **All-Clear Bonus:** 20 pts when all 3 episodes are cleared
- **Rank (derived, no extra points):** New Arrival (0), Deckhand (>0), Apprentice Keeper (≥120), Lantern Keeper (≥240), Keeper of the Light (≥340), Harbor Legend (400)
- **Debt:** hints cost 5/10/15… (max 6/run), undos after the first cost 2/4/6…, mid-run abandonment +10; debt is deducted from the run score and is paid off only by banking a win — reset/new/seed/quit/undo never erase it
- **Grade (net score):** S ≥380, A ≥340, B ≥300, C ≥240, D ≥180, E ≥100, else F; a lost run is capped at D
- **Bank/Round:** wins bank the net score once per seed; each won round trims the next oil budget by 2 (floor 24), a loss eases the retry (+4 oil, round down) on the next seed

## Export & Save Schemas

### `records` JSON

Emits a single JSON object containing `app_id`, `seed`, `episode`, `episode_name`, `episodes_cleared`, `ep1_cleared`, `ep2_cleared`, `ep3_cleared`, `oil`, `max_oil`, `turns`, `discoveries`, `max_discoveries`, `score`, `max_score`, `grade`, `bank`, `round`, `debt`, `hints`, `undos`, `wins`, `losses`, `beam_dir`, `outcome` (`playing`/`won`/`lost`), `checkpoints` (`ep1`, `ep2`, `ep3`), `snapshot`, and `app_result` (`result_kind: "completion"`).

### Canonical Snapshot / Restore

`snapshot` produces:

```text
BL1:<seed>:<ep>:<ep1_body>:<ep2_body>:<ep3_body>:<oil>:<turns>:<disc_mask>
```

Fresh run (seed `0`): `BL1:0:1:E0000:Q00000:P000:40:0:0` (oil field is the seed budget; legacy saves with up to 60 oil still restore byte-for-byte). When campaign meta is nonzero, an additive suffix is appended — `:<hints>:<undos>:<debt>:<bank>:<round>:<wins>:<losses>:<ease>:<banked_seed+1>:<banked_round>:<flags>` — so meta-free runs encode byte-identically to the legacy format and debt/bank survive snapshot/restore.

`restore` strictly validates canonical decimal fields, bounds, and all three episode bodies via `Checkpoint.restore`, `FloodgateCheckpoint.restore`, and `Harbor.restore`, then verifies `snapshot(restored) == raw`. Forgery bounds include `oil + turns ≤ 60` (every turn burns 1 oil from a ≤60 start), minimum turns for each cleared episode, travel discoveries requiring turns, and debt at least the hint/undo debt floor for the claimed counters. Any malformed, unknown-version, padded, or unreachable save falls back cleanly to `init(0)`.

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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
