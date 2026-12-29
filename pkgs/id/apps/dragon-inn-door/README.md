# Dragon Inn Door

A Legend of the Red Dragon (LORD)-inspired daily-turn fantasy tavern BBS door RPG written in pure Roc and built on three shared packages:

- `pkgs/id/packages/id-dragon-inn/` (`Inn`) — deterministic 3-turn daily tavern restoration loop, renown, cellar unlock, orders, and `DI1:` inn snapshot.
- `pkgs/id/packages/id-rpg-core/` (`Health`, `Inventory`, `Npc`, `Quest`, `Combat`) — vitality & lives, capacity/weight-bounded bag & equipment slots, conditioned NPC dialogue & vendor stock, DAG quest journal, 1v1 training master duel, and 3-phase **Red Dragon** boss fight with telegraphs & loot rolls.
- `pkgs/id/packages/id-economy/` (`Currency`) — integer minor-unit `GLD` ledger with `treasury`, `hero`, `vault`, `armory`, `healer`, and `inn` accounts and continuous `Currency.conserved` verification.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free line-mode design (`app.toml`: `id = "dragon-inn-door"`, `name = "Dragon Inn Door"`, `version = "0.1.0"`, `primary_genre = "bbs-door"`, `genres = ["bbs-door", "rpg", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/dragon-inn-door"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/dragon-inn-door-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`; `game/Game.roc` returns `wants = |_m| "{}"`) supporting:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`). The web build optimizes for size, validates the WASM and checks its byte budget.
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted by `view`, `layout`, or `stdio_view`.

## Town Map (Redbrook)

```text
+-----------------------------------------+
| [inn] Red Dragon Inn   [forest] Woods   |
| [armory] Hilda's Shop  [bank]   Vault   |
| [healer] Apothecary    [master] Yard    |
| [dragon] Vermithrax's Lair              |
+-----------------------------------------+
```

- **inn** — Barnaby the Barkeep (`talk`, `rest` for 10g, and `id-dragon-inn` chores: `forage`, `brew`, `repair`, `story`, plus cellar `order <provisions|preserves|crates>` at renown >= 4).
- **forest** — Whispering Woods (10 daily forest fights: `goblin`, `wolf`, `bandit`, `troll`, `wyvern`).
- **armory** — Hilda Steelhand (`buy <item>`, `equip <item>`, `talk` for `q_troll`).
- **bank** — Redbrook Bank (`bank deposit <amt>`, `bank withdraw <amt>`, conserved `GLD` ledger).
- **healer** — Apothecary (`heal` for full HP restore, 15g).
- **master** — Training Yard (`challenge` Master Turgon in a `Combat.DuelState` when `xp >= level * 40` to level up).
- **dragon** — Dragon's Lair (`dragon` starts the 3-phase `Combat.BossFight` vs **Vermithrax the Red**).

## Controls

| Command                                                     | Effect                                                                                                                                                                                                                                                       |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `go <inn\|forest\|armory\|bank\|healer\|master\|dragon>`    | Travel between town locations (outside combat; aliases `tavern`, `woods`, `shop`, `yard`, `lair`)                                                                                                                                                            |
| `forest` / `fight` / `f`                                    | Start a seeded forest encounter (costs 1 daily fight)                                                                                                                                                                                                        |
| `attack` / `a`                                              | Strike in forest combat, master duel, or Red Dragon fight                                                                                                                                                                                                    |
| `heal` / `h`                                                | Drink a Red Tonic (or full heal for 15g at Apothecary)                                                                                                                                                                                                       |
| `flee` / `run`                                              | Escape combat or forfeit the active duel back to the Inn                                                                                                                                                                                                     |
| `buy <item>`                                                | Buy `dagger`, `short_sword`, `long_sword`, `dragon_bane`, `leather`, `chain`, `plate`, or `tonic`                                                                                                                                                            |
| `equip <item>`                                              | Equip a weapon or armor piece from the bag                                                                                                                                                                                                                   |
| `inv` / `inventory` / `bag`                                 | Toggle inventory & equipped stats view                                                                                                                                                                                                                       |
| `bank deposit\|dep\|d <amt>` / `bank withdraw\|wd\|w <amt>` | Move `GLD` between purse (`hero`) and savings (`vault`)                                                                                                                                                                                                      |
| `rest`                                                      | Rest at the Red Dragon Inn (10g full restore, or a free hearth nap only up to half HP if broke)                                                                                                                                                              |
| `talk`                                                      | Speak with the local NPC; accepts available quests & turns in completed quests                                                                                                                                                                               |
| `quests` / `journal`                                        | Toggle quest journal view (`q_forest` -> `q_troll`, `q_master`, `q_dragon`)                                                                                                                                                                                  |
| `forage` / `brew` / `repair` / `story`                      | Daily `id-dragon-inn` tavern turns (3/day)                                                                                                                                                                                                                   |
| `order <provisions\|preserves\|crates>`                     | Dispatch cellar commissions once `renown >= 4`                                                                                                                                                                                                               |
| `challenge`                                                 | Duel Master Turgon to advance to the next level                                                                                                                                                                                                              |
| `dragon`                                                    | Face Vermithrax the Red (3 phases, enrage tick 18, Flame Breath telegraphs)                                                                                                                                                                                  |
| `nextday` / `next day`                                      | Advance via `Inn.tomorrow`, refreshing 10 daily fights & 3 tavern turns                                                                                                                                                                                      |
| `hint` / `goal` / `objective`                               | Name the next objective with the exact command to type (capped at 20 per saga, -25 score each; the view shows only the `GOAL:` line plus hint price/remaining)                                                                                               |
| `next` / `rematch`                                          | After a win/loss: start a new hero on day 1 (prestige/wins and assist debt carry over; after a win the dragon, forest foes, and deadline get harder). Mid-run it acts as `hint` (same cap/cost)                                                              |
| `undo`                                                      | Take back the last recorded command (capped at 20 per saga, -25 score each; works after a win/loss and on a full tape). The removed command is replaced on the tape by an `assist` marker, so the debt survives `reset`/`next`/restore and is never refunded |
| `graph`                                                     | Toggle `id.dragon-inn-door/v1:...` graph triples view                                                                                                                                                                                                        |
| `legend` / `map` / `help` / `?`                             | Toggle town legend or command help                                                                                                                                                                                                                           |
| `records`                                                   | Toggle raw JSON export (`stdio_program` and `view`)                                                                                                                                                                                                          |
| `tick`                                                      | No-op (leaves game state unchanged)                                                                                                                                                                                                                          |
| `reset`                                                     | Fresh hero preserving the saga setup: seed, wins (dragon difficulty/deadline), prestige, and assist debt/caps; recorded on the tape like `next` (refused at a full tape, where `undo` makes room)                                                            |

## Progression

1. Start at Level 1 in the Red Dragon Inn with `40/40 HP`, `3 lives`, `120 GLD`, `Twig Club` (`+2 ATK`), `Cloth Tunic` (`+1 DEF`), and `1 Red Tonic`.
2. Talk to Barnaby (`talk`) to accept **Clear the Whispering Woods** (`q_forest`) and **Slay the Red Dragon** (`q_dragon`).
3. Spend up to 10 daily `forest` fights earning XP and gold, bank spare gold at `bank`, upgrade gear at `armory`, and recover at `inn` or `healer`.
4. Completing `q_forest` (2 goblin kills) unlocks **Mossbridge Troll Bounty** (`q_troll`) at Hilda's Armory.
5. When `xp >= level * 40`, run `challenge` to duel **Master Turgon** and level up (`+15 max HP`, `+4 ATK`, `+2 DEF`, `+50g`, `+10 prestige`).
6. Enter the lair (`dragon`) to fight **Vermithrax the Red** (`140 HP`, 3 phases: _Awakened Wyrm_ -> _Crimson Fury_ -> _Inferno Ascendant_). Slaying the dragon records `dragon_slain`, sets `app_result.outcome = "won"`, and awards `+200 XP`, `+500g`, `+100 prestige`, and loot drops (`dragon_scale`, `ember_gem`).
7. Win or lose is not a dead end, and neither is terminal farming: after `won`/`lost`, play commands are refused with a grade/score summary pointing at `next`/`rematch` (new hero on day 1, prestige and `wins` carried over), `undo` (replay the final blow / fatal `nextday`), `hint`, inspect toggles, or `reset`. After each win Vermithrax returns with `+40 HP`/`+3 ATK`, forest foes scale up, and the deadline moves 3 days earlier (floor day 15). The live view header always shows `Score`, arcade `Grade` (`F` at the starting 100, then `D`/`C`/`B` at 200/450/800, `A` at 1300, `S` at 1800), `Renown x/4`, prestige, wins, the slay-by-day goal, a `DANGER:` line for severe threats (low HP, last life, lethal next hit, enraged/telegraphed dragon, deadline within a day, game over) or `WARNING:` for milder ones (closing deadline, spent day), the `GOAL:` slay-by-day line, hint/undo remaining counts and assist debt (the next objective itself is only revealed by the paid `hint`), and a contextual `Buttons: [forest] [talk] ...` row whose bracketed labels are complete commands hosts can send verbatim from the default-controls deck, text box, or Quake terminal (multi-word labels such as `[bank deposit 10]` and `[buy tonic]` included; `[undo]` appears only while an undo is available, `[hint]` drops out once hints are spent, and `[bank withdraw 10]` only appears with vault gold). Score counts at most 100 prestige points (prestige carries across heroes, so re-levelling fresh heroes cannot farm it) and subtracts assist debt (hints + undos), floored at zero.

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object including:

- `app_id`: `"dragon-inn-door"`
- `seed`, `day`, `level`, `xp`, `hp`, `max_hp`, `gold`, `bank`, `fights_left`, `kills`, `dragon_slain`, `prestige`, `wins`, `hints_used`, `undos_used`, `assist_debt`, `renown`, `score` (score includes `wins * 1000`, so it survives a `next` run), `grade`, `phase`, and `buttons` (the declared button row as a JSON array of verbatim commands, for hosts that prefer structured default controls over parsing the text row)
- `conserved`: boolean from `Currency.conserved(m.bank)`
- `inn_snapshot`: inner `id-dragon-inn` `DI1:...` token
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples using `id.dragon-inn-door/v1:hero`, `id.dragon-inn-door/v1:quest:<id>`, `id.dragon-inn-door/v1:slay:<n>`, and `id.dragon-inn-door/v1:event:<n>`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `grade`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `DI1:<seed>:<command_count>:<semicolon_separated_commands>`. Seeds are normalized modulo `1000000`, the command log is capped at `2000` entries (`max_command_log = 2000`; commands are refused at the cap rather than silently dropped), and the event log retains the latest `24` entries (`max_event_log = 24`). Aliases are canonicalised before dispatch and recording (`f`/`fight` -> `forest`, `a` -> `attack`, `h` -> `heal`, `run` -> `flee`, `?` -> `help`, `map` -> `legend`, `bag` -> `inv`, `journal` -> `quests`, `next day` -> `nextday`, `goal` -> `hint`, `rematch` -> `next`, `go tavern|woods|shop|yard|lair`, `bank dep|wd`, `buy sword` -> `buy short_sword`, ...), so new tapes contain only canonical commands and replay byte-for-byte; `next` and `reset` preserve the command log (and saga setup: wins, prestige, assist debt/caps) so a multi-hero saga replays whole. `undo` removes the last non-`assist` command and appends an `assist` marker charging its cap slot and -25 score; undoing a `hint` swaps it for that equal-cost marker, so neither undo, `reset`, `next`, nor restore can refund assist debt (forged `assist` markers only ever add debt). Input is case-insensitive; extra words are rejected with a `Too many words` notice and never acted on (`reset junk` does not wipe, `forest;attack` cannot smuggle a second command), and other invalid input echoes the problem and changes nothing (`No place 'volcano'`, `Unknown bank action 'steal'`, `Invalid amount 'lots'`, unknown commands).
`restore` strictly validates the `DI1` tag, canonical decimal `seed` (`< 1000000`) and `command_count` (`<= 2000`), replays every command from `init(seed)`, and confirms the replayed snapshot matches. Legacy tapes that recorded raw aliases are rewritten to canonical form first (`canonical_tape`; seed/count passed through untouched), so they still restore instead of falling back. Any malformed or tampered input falls back cleanly to `init(0)`.

## Verification

From the repository root (`game/Game.roc` defines 58 inline `expect` tests; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are checked in):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/dragon-inn-door/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dragon-inn-door/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dragon-inn-door/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/dragon-inn-door/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dragon-inn-door/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dragon-inn-door/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dragon-inn-door/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/dragon-inn-door/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app dragon-inn-door
```

## Deterministic Coverage

The inline `expect` tests cover the full loop deterministically: town navigation, forest combat, banking conservation, quests, inn chores, master duel level-up, dragon win to completion, deadline loss to completion, harder `next` rematch, verbatim button labels, extra-word/case handling, hint/undo caps and non-refundable debt, saga-preserving `reset`, legacy alias-tape restore, and forged-marker clamping. No worked solution or seed walkthrough is published here; use the in-game `hint` (capped, -25 score) for the next objective.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "dragon-inn-door"`, `name = "Dragon Inn Door"`, `version = "0.1.0"`, `primary_genre = "bbs-door"`, `genres = ["bbs-door", "rpg", "adventure"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/dragon-inn-door"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/dragon-inn-door-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc` declares `wants = |_m| "{}"`; 58 inline `expect` checks in `game/Game.roc`; `program/build.sh` and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`, while `web/build.sh` uses the size-optimized compiler and validates the browser module against its existing budget)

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
- **Wants & capability parity (`app.toml` vs `game/Game.roc`, manifest-vs-code discrepancy noted)**: conforms to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); `app.toml` declares `purity = "pure"` alongside non-empty `permissions = ["graph", "graph.read"]`, whereas `wants` (`game/Game.roc:2254-2255`) returns `wants = |_m| "{}"` unconditionally with zero runtime host subscriptions or capability requests (graph triples are emitted inline in `records`; `Game.program` at `game/Game.roc:90`, `Game.stdio_program` at `game/Game.roc:97`, 58 inline `expect` checks).
