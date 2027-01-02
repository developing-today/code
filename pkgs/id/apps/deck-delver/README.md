# Deck Delver

A pure Roc roguelike deckbuilder inspired by _Slay the Spire_ and _Balatro_. Climb a seeded 8-floor branching spire by chaining combo multipliers, stacking block for massive slams, igniting enemies with escalating Burn synergies, buying upgrades and relics from the merchant, and surviving multi-phase bosses.

Built on `id-rpg-core` (`Health`), `id-economy` (`Currency`), and `id-roguelike` (`RunHistory`, `Progression`). `app.toml` declares `id = "deck-delver"`, `name = "Deck Delver"`, `version = "0.1.0"`, `primary_genre = "deckbuilder"`, `genres = ["deckbuilder", "roguelike", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/deck-delver"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/deck-delver-web.wasm"`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` (`game/Game.roc` returns `wants = |_m| "{}"` and contains 75 `expect` checks).

## Controls

Commands are case-insensitive, tolerate extra spaces, and accept the old bracketed spelling (`[play 1]`). Every screen declares a verbatim `Buttons: [...]` row for the default-controls deck; each label is exactly the command typed in the text box / terminal, and only currently available actions are declared (affordable cards, unsold stock, existing lanes). Invalid commands always explain themselves and change nothing. Bare numbers work contextually (combat = play, reward = pick, map = go, event = choose). The view always shows a `GOAL:` line, and combat shows a `DANGER:` line totalling telegraphed incoming damage against block/HP.

| Command                                       | Context         | Action                                                                                            |
| --------------------------------------------- | --------------- | ------------------------------------------------------------------------------------------------- |
| `play <N> [target]` / `p <N> [T]` / `<N>`     | Combat          | Play card `N` from hand (optional 1-based enemy target `T`; bad targets are rejected)             |
| `end` / `e` / `pass`                          | Combat          | Discard hand, tick Burn, resolve telegraphed enemy intents, draw 5                                |
| `pick <1-3>` / `skip`                         | Reward          | Draft one reward card into your deck or skip                                                      |
| `go <1\|2>` / `1` / `2`                       | Map             | Choose left (`1`) or right (`2`) branch; the Floor 8 boss is lane `1` only                        |
| `buy card <1-3>`                              | Shop            | Buy a card from the merchant using `GOLD` (`econ.Currency`)                                       |
| `buy relic <1-2>`                             | Shop            | Buy an unowned relic from the merchant (owned/sold relics are never charged)                      |
| `remove <deck#>`                              | Shop            | Burn gold to permanently remove a card (min 5-card deck; deck is listed in the shop)              |
| `rest`                                        | Campfire        | Recover 30% max HP (scaled by ascension `healing_bps`); rejected at full HP                       |
| `smith <deck#>`                               | Campfire        | Upgrade a deck card (`+`)                                                                         |
| `event <1\|2>`                                | Event           | Choose bold risk/reward (`1`) or safe boon (`2`)                                                  |
| `leave`                                       | Shop/Camp/Event | Continue to the map branch selector                                                               |
| `deck` / `relics` / `map` / `help` / `status` | Any             | Toggle overlay views without modifying `cmd_log`                                                  |
| `hint`                                        | In run          | Suggest a move for this screen; max 3 per run, -10 score each                                     |
| `undo`                                        | In run          | Rewind the last command by replay; max 3 per run, -15 score each, never after a recorded win/loss |
| `ascend <0-20>`                               | Before 1st card | Set Ascension / heat difficulty before the first card/end on Floor 1                              |
| `next`                                        | Won/Lost        | New seed keeping history: ascension +1 after a win, same ascension after a loss                   |
| `rematch` / `reset`                           | Any             | Restart the same seed and ascension, keeping history (abandoning mid-run records a loss)          |
| `records`                                     | `roc-stdio`     | Emit canonical JSON (`app_result`, `graph_records`, `run_history`, `stats`, `profile`)            |

## Core Mechanics

- **Energy & Piles**: Base 3 Energy/turn, max 15 cards played per turn (bounds 0-cost draw cycles); Draw → Hand (5 cards, max 10) → Discard → Exhaust. Deterministic Fisher-Yates reshuffle seeded per run via `Progression.next_word`. Block resets each turn unless retained by `barricade` (`Bulwark`) or `Obsidian Sigil`.
- **Combo Multiplier (_Balatro_-style)**: Each Combo stack adds `+20%` to Attack damage (`x1.00`, `x1.20`, `x1.40`, ...), capped at `x2.00` (5 stacks); Finisher likewise counts at most 5 Combo, and Shield Bash converts at most 20 Block.
- **Status Effects**:
  - `Burn`: Deals true damage (bypasses enemy block) at end of turn, then decays by 1.
  - `Vulnerable`: Incoming Attack damage increased by `+50%`.
  - `Weak`: Outgoing Attack damage reduced by `-25%`.
  - `Focus`: Increases Burn applied and Arcane card damage/block.
  - `Thorns`: Reflects damage back to attacking enemies.
- **Multi-Phase Bosses**: Floor 8 features _Cinder Sovereign_ or _Iron Warden_. At ≤50% HP, bosses shift to Phase 2: clearing `Weak`/`Vulnerable`, gaining `+12 Block` and `+2 Strength`, and switching to escalated intents.
- **Economy**: `GOLD` uses `econ.Currency.Bank` with `mint` (combat/event rewards), `transfer` (merchant purchases), and `burn` (card removal). Every `records` snapshot reports `conserved`.
- **Snapshots**: Canonical replay format `DD1:<seed>:<ascension>:<cmd;cmd;...>`. Malformed or non-round-tripping snapshots safely fall back to `init(0)`.

## Card Catalog (27 Cards)

Starter deck (10 cards): 4× `Strike`, 4× `Defend`, 1× `Quick Jab`, 1× `Ember Spark`.

### Starter (3)

| Card        | Cost | Effect        | Upgraded (`+`) |
| ----------- | ---- | ------------- | -------------- |
| Strike      | 1E   | 6 dmg         | 9 dmg          |
| Defend      | 1E   | 5 blk         | 8 blk          |
| Ember Spark | 1E   | 4 dmg, 2 Burn | 6 dmg, 3 Burn  |

### Strike / Momentum (8)

| Card        | Cost     | Effect                       | Upgraded (`+`)          |
| ----------- | -------- | ---------------------------- | ----------------------- |
| Quick Jab   | 0E       | 4 dmg, +1 Combo              | 6 dmg, +1 Combo         |
| Flurry      | 1E       | 3×2 dmg, +1 Combo            | 4×2 dmg, +1 Combo       |
| Tempo Surge | 1E (0E+) | +2 Combo, Draw 1             | 0E cost                 |
| Finisher    | 2E       | 6 + 4/Combo dmg, reset Combo | 9 + 6/Combo dmg         |
| Twin Fang   | 1E       | 5×2 dmg, 1 Vulnerable        | 6×2 dmg, 2 Vulnerable   |
| Feint       | 0E       | 3 blk, +1 Combo, Draw 1      | 5 blk, +1 Combo, Draw 1 |
| Adrenaline  | 0E       | +2E, Draw 1 _(Exhaust)_      | +2E, Draw 2 _(Exhaust)_ |
| Riposte     | 1E       | 7 dmg, 5 blk, +1 Combo       | 10 dmg, 7 blk, +1 Combo |

### Guard / Bastion (8)

| Card          | Cost     | Effect                                      | Upgraded (`+`)        |
| ------------- | -------- | ------------------------------------------- | --------------------- |
| Raise Shield  | 1E       | 8 blk                                       | 11 blk                |
| Iron Wall     | 2E       | 15 blk, 1 Weak all                          | 20 blk, 2 Weak all    |
| Fortify       | 1E (0E+) | +Block equal to current, max 15 _(Exhaust)_ | 0E cost               |
| Shield Bash   | 1E       | Damage equal to Block                       | Block + 4 dmg         |
| Bulwark       | 1E       | 6 blk, Retain Block 2 turns                 | 9 blk, Retain 3 turns |
| Spiked Plate  | 1E       | 6 blk, +3 Thorns                            | 9 blk, +4 Thorns      |
| Aegis Oath    | 2E       | 12 blk, Draw 2                              | 16 blk, Draw 2        |
| Braced Strike | 1E       | 7 dmg, 7 blk                                | 10 dmg, 10 blk        |

### Arcane / Burn (8)

| Card        | Cost     | Effect                                | Upgraded (`+`)              |
| ----------- | -------- | ------------------------------------- | --------------------------- |
| Searing Ray | 1E       | 6 dmg, 4 Burn                         | 8 dmg, 6 Burn               |
| Catalyst    | 1E (0E+) | 2× target Burn _(Exhaust)_            | 0E, 2× Burn + 3 _(Exhaust)_ |
| Ember Nova  | 2E       | 7 dmg, 5 Burn all                     | 10 dmg, 7 Burn all          |
| Focus       | 1E       | +2 Focus, Draw 1                      | +3 Focus, Draw 1            |
| Hex Bolt    | 1E       | 5 dmg, 2 Vuln, 2 Weak                 | 7 dmg, 3 Vuln, 3 Weak       |
| Cinder Veil | 1E       | 7 blk, 3 Burn                         | 10 blk, 4 Burn              |
| Kindle      | 0E       | 3 Burn, Draw 1                        | 5 Burn, Draw 1              |
| Pyroclasm   | 2E       | Detonate 2× Burn true dmg _(Exhaust)_ | 3× Burn _(Exhaust)_         |

## Relic Synergy Table (9 Relics)

| Relic          | Base Price     | Passive Effect                             | Best Archetype                     |
| -------------- | -------------- | ------------------------------------------ | ---------------------------------- |
| Iron Buckle    | Starter / 110G | Start every combat with +6 Block           | Bastion / All                      |
| Ruby Ring      | 125G           | +2 base Attack damage per hit              | Momentum (`Flurry`, `Twin Fang`)   |
| Lucky Coin     | 110G           | +25% gold from combat rewards              | Economy / Shop                     |
| Whetstone      | 125G           | First Attack each turn deals +4 damage     | Momentum / Tempo                   |
| Ember Core     | 125G           | Whenever you apply Burn, apply +2 extra    | Arcane (`Catalyst`, `Ember Nova`)  |
| Hourglass      | 145G           | +1 Energy on Turn 1 and every 3rd turn     | High-cost / All                    |
| Vampiric Fang  | 110G           | Heal +3 HP after combat and +1 HP per kill | Sustain / Ascension                |
| Tome of Echoes | 145G           | Every 4th card played: Draw 1 & +1 Combo   | Momentum / 0-cost spam             |
| Obsidian Sigil | 145G           | Retain up to 10 Block between turns        | Bastion (`Shield Bash`, `Fortify`) |

## Spire Map Legend

| Glyph           | Node     | Description                                                       |
| --------------- | -------- | ----------------------------------------------------------------- |
| `B`             | Battle   | Standard encounter → gold + 3-card draft                          |
| `E`             | Elite    | Tougher encounter → extra gold + relic + card draft               |
| `S`             | Shop     | Merchant (guaranteed on Floor 4 lane 1)                           |
| `C`             | Campfire | `rest` or `smith` (guaranteed on Floor 6 lane 2 & Floor 7 lane 1) |
| `?`             | Event    | _Shrine of Embers_, _Gilded Altar_, or _Cursed Tome_              |
| `X`             | Boss     | Floor 8 multi-phase boss (_Cinder Sovereign_ / _Iron Warden_)     |
| `*` / `v` / `>` | Marker   | Current node / visited / selectable next floor branch             |

## Manifest & Platforms

`app.toml` declares `[app]` (`id = "deck-delver"`, `name = "Deck Delver"`, `version = "0.1.0"`,
`primary_genre = "deckbuilder"`, `genres = ["deckbuilder", "roguelike", "strategy"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`,
`route = "/deck-delver"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`,
`line_mode = true`, `wasm_bundle = "web/deck-delver-web.wasm"`, `purity = "pure"`,
`permissions = ["graph", "graph.read"]`). `game/Game.roc:1943-1944` defines `wants = |_m| "{}"` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
and contains 75 inline `expect` checks. All three build scripts (`program/build.sh`, `web/build.sh`,
and `stdio/build.sh`) delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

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
  and [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` and `arm64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity (`app.toml` vs `game/Game.roc`)**: conforms to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); `app.toml` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, whereas `wants` (`game/Game.roc:1943-1944`, checked by inline `expect` #38 at `game/Game.roc:2237-2241` (`L2240`)) returns `wants = |_m| "{}"` unconditionally with zero runtime host subscriptions or capability requests (`Game.program` at `game/Game.roc:64`, 75 inline `expect` checks).

## Verification

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/deck-delver/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/deck-delver/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/deck-delver/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/deck-delver/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app deck-delver
```

`hint` (3/run, -10 score) names an affordable play or the screen's options with the danger total; `undo` (3/run, -15 score) rewinds the last logged command by replay and leaves a marker in the log so the cap survives snapshot/restore. Win and loss screens show the full score breakdown. Snapshot format is unchanged (`DD1:<seed>:<ascension>:<cmd;cmd;...>`); old saves restore exactly, and hint/undo markers are additive commands inside that format.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T05:54:57Z` / `2026-12-30T23:54:57-06:00` (base commit `03fa390debce7ca11d6a660c574bac910611105c`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "deck-delver"`, `name = "Deck Delver"`, `version = "0.1.0"`, `primary_genre = "deckbuilder"`, `genres = ["deckbuilder", "roguelike", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/deck-delver"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/deck-delver-web.wasm"`.
- **Source parity (`game/Game.roc`, 2,587 lines; 75 inline `expect` checks at `L2037-2581`):** `program/main.roc`, `web/main.roc`, and `stdio/main.roc` bind the declared platforms; `records` (`game/Game.roc:1949-1957`) emits `app_id = "deck-delver"` and `RunHistory.encode_ledger_graph_lines`.
- **Flagged discrepancy (documented for follow-up, `app.toml` left unchanged):** `app.toml` declares `purity = "pure"` alongside non-empty `permissions = ["graph", "graph.read"]`, whereas `game/Game.roc:1943-1944` unconditionally returns `wants = |_m| "{}"` with zero runtime capability requests (and `game/Game.roc:2236` comments `wants advertises v1.` while `L2240` asserts `Str.starts_with(wants(m), "{")`).
