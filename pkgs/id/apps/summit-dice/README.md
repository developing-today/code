# Summit Dice

**GOAL:** peak three of the six trails (three steps each) within the pitch limit — 12 pitches at level 1 — before a fall or nightfall, while racing an AI rival up the mountain and outscoring it. You have ten stamina and two starting ropes (up to four). Every pitch rolls a pair of dice showing which trails you can climb, while seeded weather fronts shift slip and avalanche risk across three alpine routes. Reaching three peaks is a **win** (`YOU WIN`); falling or running out of pitches at nightfall is a **loss** (`YOU LOSE`), with the points verdict (`VICTORY`, `TIE`, or `RIVAL LED`) shown alongside either way.

## Play

The view declares the controls verbatim, listing exactly the commands valid in the current state. At base camp on the Sheltered route with a split roll, for example:

```
Buttons: [Left] [Right] [Rope] [Camp] [Glacier] [Ridge] [Hint] [Rematch]
```

`Rope` appears only when it would be accepted (ropes left and a split roll), the current route is omitted, `Next` appears only once the expedition is over, and after the end the row is just `Buttons: [Next] [Rematch] [Hint]`. The narrow layout carries the same row, and no other bracketed tokens appear in the view. Button labels, the text box, and the terminal all drive the same commands. Words are case-insensitive (and brackets/spaces are ignored), and they are normalised to the single-letter tape keys before anything is recorded, so `LEFT`, `[Left]`, and `a` are the same move and snapshots stay canonical. Unknown words are never split into letters — they get a loud `ERROR:` line and change no gameplay state.

- `Left` / `Right` (`a` / `d`, `<` / `>`) — take the left or right die to climb its trail. On doubles, either choice climbs two steps on that trail.
- `Rope` (`x`) — spend a rope on a split roll (two different dice) to climb both trails in one pitch. Ropes also act as anchors, cutting slip risk by 20%. With no ropes left, or on doubles, this is refused with a notice instead of silently doing nothing.
- `Camp` (`c`, `rest`) — **Base camp / rest**: spends one pitch, locks all current trail progress against avalanches and falls, restores stamina to `10`, clears `1` slip, and grants `+1` rope (max `4`) if you banked at least two new steps since your last camp.
- `Sheltered` / `Glacier` / `Ridge` (`1` / `2` / `3`) — switch routes before committing the next pitch (free action; changing your mind before climbing replaces the pending switch so saves stay compact). Re-selecting the current route gives a notice.
- `Hint` (`help`, `h`, `?`) — advice from the visible state only (exhaustion, slip danger, avalanche risk, doubles, near-peak trails, rope plays); it never peeks at future rolls or weather and costs no pitch. The first two hints on a mountain are free; each further hint adds 1 **debt** (see Scoring), and re-pressing `Hint` on the same advice is free.
- `Rematch` (`reset`, `restart`) — restart the same seed at the same level, preserving your setup. Once you have committed a pitch the mountain is memorised, so each rematch adds 3 debt (cap 9) and your hint count carries over; resetting before any pitch is free but cannot shed existing debt.
- `Next` (`again`) — after a summit, fall, or nightfall, start the next mountain at a level-scaled seed offset. A summit escalates one level (cap 9); a fall or nightfall eases one level (floor 1), so losing never spirals into a harder dead end. Levels 1–5 remove one pitch before nightfall each (12 → 11 → 10 → 9 → 8); level 6+ also starts with one rope instead of two, level 7 with 9 stamina, and level 8+ with 8. Debt and hints are per-mountain and clear on `Next`. Pressing it mid-climb gives a notice instead of being ignored.

Every input gets feedback: an `Event:` line for what just happened, an `ERROR:` line for unknown commands, a `NOTICE:` line for refused commands (both change no gameplay state), and `DANGER:` warnings for exhaustion, a second slip, Ridge-in-Blizzard avalanche risk, critical stamina, and the last pitch before nightfall. After the expedition ends, further climb commands get an "expedition over" notice pointing at `Next` / `Rematch`.

## Forked Alpine Routes

| Key | Route         | Stamina        | Progress                    | Slip Risk (Clear / Gusty / Blizzard) | Special                                                                                 |
| --- | ------------- | -------------- | --------------------------- | ------------------------------------ | --------------------------------------------------------------------------------------- |
| `1` | **Sheltered** | 1              | +1 step (+2 doubles)        | 0% / 0% / 0%                         | Safe lower traverse; immune to slips and avalanches                                     |
| `2` | **Glacier**   | 1 (+1 on slip) | +1 step (+2 doubles)        | 0% / 20% / 40%                       | Every 2nd safe pitch that gains a step finds a gear cache (+1 rope, +2 pts)             |
| `3` | **Ridge**     | 2              | +2 steps (+1 spill on rope) | 10% / 40% / 70%                      | +2 exposure pts per safe pitch that gains a step; Blizzard without rope risks avalanche |

Route bonuses and gear caches only pay out when the pitch actually gains a step — re-climbing an already-peaked trail spends the pitch for no progress and no bonus, so score cannot be farmed in place.

## Weather, Stamina & Falls

- Seeded weather (`Clear`, `Gusty`, `Blizzard`) rotates in 2-pitch fronts independently of the dice stream. The HUD shows the current weather and slip risk before you commit a pitch; there is no forecast of future fronts.
- Reaching `3` slips or attempting a climb at `0` stamina triggers a **fall** (`fallen`): uncamped progress reverts to your locked base camp checkpoint.
- Avalanches (on `Ridge` in `Blizzard` without a rope anchor) drop one uncamped step on every trail above its locked camp height and cost 1 extra stamina.
- Running out of pitches is `nightfall`. Both endings are losses; only `summited` (three peaks) wins.

## AI Rival Climber & Scoring

An AI rival climbs deterministically under the same weather front, choosing routes and base camps based on stamina and slip pressure. At `summited`, `nightfall`, or `fallen`, the view prints a side-by-side **score breakdown** (`Steps`, `Peaks ×5`, `Speed`, `Bonus`, `Camps`, `Lost`, and `TOTAL`) plus the win/lose banner, points verdict (`VICTORY`, `TIE`, or `RIVAL LED`), and an **S–F grade**, and prompts for `Next` (harder after a summit, easier after a loss) or `Rematch` (same seed and level). `S` demands a fast, slip-free, debt-free summit (score ≥ 32); a summit never grades below `D`, and a loss grades `D`/`E`/`F` by how much mountain was banked.

Scoring:

- **1 pt** per step kept
- **5 pts** per peak (3 steps on one trail)
- **2 pts** per unused pitch when `summited`
- **+2 pts** per safe, progress-making `Ridge` climb and **+2 pts** per `Glacier` gear cache
- **minus debt** (floor 0): +3 per rematch after pitching, +1 per hint past the first two, capped at 9. Debt and hint count are stored in snapshots, so quitting and restoring cannot shed them.

## Portability

This pure solo game (`id = "summit-dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, 42 inline `expect` tests in `game/Game.roc`) runs on all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, web route `/summit-dice`, and `wasm_bundle = "web/summit-dice-web.wasm"`. Seeds repeat every 6,000 starting positions. The legacy `M1` save format stores the 4-digit offset seed and up to 24 action characters (at most 30 bytes total: one optional route switch plus one pitch action per pitch) and restores exactly as before. New state rides in additive suffixes that only appear when needed: `~<level><notice>` for a level above 1 or a showing notice/hint, extended to `~<level><notice-or-'-'>;<debt><hints>` (single digits, both capped at 9) when debt or hints are nonzero. Level-1, notice-free, debt-free snapshots stay byte-identical to the legacy format. Loading validates the prefix, seed digits/range, tape-path characters and per-level length bound, suffix shape, and debt/hint reachability, then replays the choices and verifies the exact canonical encoding; invalid data resets to seed `0`.

## Build and test

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc check game/Game.roc
roc check game/main.roc
roc test game/main.roc
python3 ../../scripts/roc_app_census.py
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`roc-stdio/README.md`](../../examples/roc-stdio/README.md):

- **World platform (`program/main.roc`)**: exports `Game.program` (`game/Game.roc:63`) for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "text"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: exports `Game.program` (`game/Game.roc:63`) for `roc-web-wasm` (`route = "/summit-dice"`, `mode = "adapter"`, `wasm_bundle = "web/summit-dice-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: exports `Inspect.stdio(Game.program)` via `midway.Inspect` (`id-midway-kit`) for `roc-stdio` line-mode terminals, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same text surface).
- **Capabilities & purity**: conforms to [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) and [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:127-128` (`wants = |_m| "{}"`; no host capability requests; 42 inline `expect` checks).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `summit-dice` Roc Plaza dice app (`pkgs/id/apps/summit-dice`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

### Records JSON Schema & Persistence Anchors (`game/Game.roc:937-950`, `L969-980`, `L999-1035`)

`records` (`game/Game.roc:937-950`) emits 29 top-level keys (`snapshot` at `L969-980`, `restore` at `L999-1035`):

| Field                                                                      | Type            | Description                                                                                                      |
| -------------------------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------- |
| `peaks`, `steps`, `pitches`, `ropes`, `score`                              | number          | Climber peaks, kept steps, pitches used, remaining ropes, and total score                                        |
| `route`, `weather`                                                         | string          | Active alpine route (`Sheltered`/`Glacier`/`Ridge`) and weather front (`Clear`/`Gusty`/`Blizzard`)               |
| `stamina`, `camps`, `camp_steps`, `slips`, `avalanches`                    | number          | Remaining stamina, base camps taken, locked camp steps, slip count, and avalanche count                          |
| `gear_caches`, `route_bonus`, `gear_bonus`, `lost_steps`, `altitude_m`     | number          | Glacier caches, route/gear bonus totals, lost steps, and derived altitude in meters                              |
| `rival_steps`, `rival_peaks`, `rival_camp`, `rival_score`, `rival_outcome` | number / string | AI rival progress, camp height, score, and phase                                                                 |
| `level`, `notice`, `debt`, `hints`, `grade`, `verdict`                     | number / string | Expedition level (`1..=9`), active notice code, rematch/hint debt, hint count, `S`–`F` grade, and points verdict |
| `app_result`                                                               | object          | `{ app_id: "summit-dice", result_kind: "completion", players: ["climber"], score, outcome, summary }` (`L948`)   |
