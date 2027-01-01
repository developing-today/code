# Sand Factory

A deterministic 24×14 falling-sand physics, cellular reaction, and conveyor logistics game inspired by _Noita_, _The Powder Toy_, _Sandustry_, and _Factorio_ — built in pure Roc with escalating factory contracts, reusable blueprints, canonical RLE snapshots, and shareable ID-graph contraption exports.

## Quickstart

- **Contract mode** (default): complete 4 escalating production contracts before each deadline (2× par) while staying within budget and protecting containment and hoppers from acid and lava hazards. Campaign score carries through `next`; winning contract 4 completes the campaign and `next` starts New Game+.
- **Sandbox mode** (`mode sandbox`): unlimited budget and disabled hazard failure for open-ended physics experiments. Sandbox is **unscored** (records report score 0, outcome `sandbox`): entering it zeroes score/collections, `reset` there zeroes them again, and `mode contract` restarts the current contract with the campaign score kept — sandbox points can never be farmed into a campaign.

## Controls

| Command                          | Action                                                                                                                                                 |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `paint <mat> <x> <y>`            | Paint `<mat>` (symbol or name) at `(x, y)` using current brush radius                                                                                  |
| `line <mat> <x1> <y1> <x2> <y2>` | Draw a straight line of `<mat>` between two grid coordinates                                                                                           |
| `brush <1-3>`                    | Set square brush radius (`1` = single cell, `2` = 3×3, `3` = 5×5)                                                                                      |
| `tool <mat>`                     | Select the active material used by `place` / `x`                                                                                                       |
| `w` / `a` / `s` / `d`            | Move the cursor (`@`) up, left, down, or right                                                                                                         |
| `x` / `place`                    | Paint the active `tool` at the cursor                                                                                                                  |
| `erase`                          | Clear cells at the cursor (`.`, free in contract mode)                                                                                                 |
| `step [N]`                       | Advance the simulation by `1` or `N` ticks (`1..50`)                                                                                                   |
| `mode <contract\|sandbox>`       | Sandbox (unscored, progress discarded, campaign kept) or back to a fresh contract                                                                      |
| `contract <1-4>`                 | Replay an unlocked contract; later contracts are locked until won via `next`                                                                           |
| `blueprints`                     | List built-in and saved blueprints                                                                                                                     |
| `blueprint load <name>`          | Stamp a blueprint at the cursor (clamped inside grid bounds)                                                                                           |
| `blueprint save <name>`          | Capture a 6×4 region starting at the cursor                                                                                                            |
| `blueprint export [name]`        | Emit shareable `id.sand-factory/v1:...` ID-graph triples                                                                                               |
| `undo`                           | Restore the grid and budget prior to the last edit                                                                                                     |
| `clear`                          | Clear interior cells while preserving the outer stone frame                                                                                            |
| `reset`                          | Reset current contract/sandbox (keeps blueprints, tool, brush, cursor, campaign)                                                                       |
| `legend` / `help`                | Show the material/reaction table or command guide                                                                                                      |
| `hint`                           | Contract tip for **3 budget** (free in sandbox/after finish; lowers grade)                                                                             |
| `next`                           | After a win: next contract, campaign score carried. After a loss (hazard or deadline): retry, campaign score restored, failed-attempt points discarded |
| `run`                            | Advance 10 ticks (same as `step 10`)                                                                                                                   |
| `up`/`down`/`left`/`right`       | Cursor aliases for `w`/`s`/`a`/`d` (also `^`/`v`/`<`/`>`)                                                                                              |
| `records`                        | Emit host JSON with `app_result` and escaped `graph_triples`                                                                                           |

## Materials

| Symbol | Name    | Cost | Behavior                                                             |
| ------ | ------- | ---: | -------------------------------------------------------------------- |
| `.`    | empty   |    0 | Open space                                                           |
| `#`    | stone   |    1 | Solid structural wall; dissolved slowly by acid (interior only)      |
| `s`    | sand    |    1 | Falling powder; sinks through water/oil/acid; smelts into glass      |
| `~`    | water   |    1 | Flowing liquid; sinks below oil; grows plants; cools lava            |
| `^`    | fire    |    2 | Ignites wood/oil/plants; melts ice; decays into steam or empty       |
| `S`    | steam   |    2 | Rising vapor; collectible by hoppers; vents at top edge              |
| `a`    | acid    |    3 | Dissolves wood/stone/iron/plant/sand/gold slowly — **never glass**   |
| `w`    | wood    |    1 | Solid fuel; ignites on fire/lava; dissolved by acid                  |
| `o`    | oil     |    2 | Flammable liquid; floats on water; chain-ignites with fire           |
| `g`    | glass   |    1 | Acid-proof containment wall; collectible target                      |
| `i`    | iron    |    2 | Industrial plating; corroded slowly by acid                          |
| `L`    | lava    |    3 | Hazardous liquid heat source; fuses sand into glass                  |
| `*`    | ice     |    2 | Solid coolant; melts to water near fire or lava                      |
| `p`    | plant   |    2 | Seed/plant; grows when watered; flammable                            |
| `G`    | gold    |    3 | Heavy ore; sinks through liquids; refined in heated furnaces         |
| `>`    | right   |    2 | Conveyor pushing resting solids right into air, hoppers, or furnaces |
| `<`    | left    |    2 | Conveyor pushing resting solids left into air, hoppers, or furnaces  |
| `E`    | emitter |    4 | Spawns the contract's feed material below every 2 ticks              |
| `C`    | hopper  |    4 | Collects adjacent goods; destroyed by acid or lava                   |
| `F`    | furnace |    5 | When heated (`L`/`^`), refines `G` (+steam) and smelts `s` → `g`     |

## Cellular Simulation & Reaction Matrix

Every tick alternates horizontal scan direction (`tick % 2 == 0`) to prevent directional bias and runs 5 deterministic passes:

1. **Emitters** (`E`) spawn material every 2 ticks when the cell below is empty.
2. **Machines & Reactions** resolve before gravity pulls neighbors apart:
   - `Lava + Water` → `Stone + Steam`
   - `Lava + Sand` → `Glass`
   - `Lava + Ice` → `Stone + Water`
   - `Fire + Wood / Oil / Plant` → chain `Fire` (with periodic `Steam` from burning wood)
   - `Fire + Ice` → `Water + Steam`
   - `Fire + Water` → `Steam`
   - `Acid` dissolves `w`, `#`, `i`, `p`, `s`, `G` when `(tick + x + y) % 2 == 0` (**never `g`**)
   - `Water + Plant` → grows a new `p` into an empty neighbor
   - `Furnace + Heat + Gold Ore` → `Refined Gold + Gold + Steam` (+25 gold / +35 refined, quota-capped)
   - `Furnace + Heat + Sand` → `Glass` (auto-collected for +20 beside a Hopper `C`, quota-capped)
   - Conveyors (`>`/`<`) push resting solids laterally, feeding adjacent Hoppers (`C`) or heated Furnaces (`F`)
3. **Density Swaps** sink powders (`s`, `G`) through lighter liquids (`~`, `o`, `a`) and float oil (`o`) above water (`~`).
4. **Gravity & Dispersion** settle powders downward/diagonally and spread liquids horizontally.
5. **Steam Rise** lifts `S` upward and diagonally.

## Factory Contracts

| #   | Contract                | Budget | Par | Deadline | Emitter | Quota                               | Hazard Row |
| --- | ----------------------- | -----: | --: | -------: | ------- | ----------------------------------- | ---------: |
| 1   | **Glassworks**          |     60 | 40t |      80t | `s`     | 3 Glass                             |  `y >= 13` |
| 2   | **Alchemical Refinery** |     70 | 50t |     100t | `~`     | 3 Steam, 2 Plant                    |  `y >= 13` |
| 3   | **Gold Smelter**        |     80 | 60t |     120t | `G`     | 2 Gold, 2 Refined                   |  `y >= 12` |
| 4   | **Perpetual Reactor**   |     95 | 75t |     150t | `o`     | 2 Glass, 2 Gold, 2 Steam, 1 Refined |  `y >= 11` |

The view always shows `GOAL:` (quota progress and deadline), `DANGER:`
(none / deadline within 10 ticks / acid-lava one row from the hazard line /
budget nearly spent / over par), `GRADE:` (S/A/B/C on a win from tick vs
par, budget left and hints used; F on a loss; projected while playing;
ungraded in sandbox), a `HINT:` line stating the 3-budget hint cost (the
tip itself is not shown for free), the seed, and a verbatim state-aware
button deck for default-controls / text-box / Quake-terminal hosts — every
label is exactly the command to send: live play shows
`Buttons: [w] [a] [s] [d] [x] [erase] [step] [run] [undo] [hint] [help] [legend] [reset]`,
a finished contract shows `Buttons: [next] [reset] [hint] [help] [legend] [blueprints]`,
and sandbox shows `[mode contract]` instead of `[hint]`/`[legend]`.
Invalid input (empty, unknown, wrong word count, out-of-range `step`,
cursor at the edge, locked contract, unaffordable hint, stepping a finished
contract) is loud and changes nothing beyond the notice. Missing the
deadline is a loss, exactly like a hazard breach; meeting the quota on the
deadline tick still wins. The seed shapes each contract layout (two wood
baffles at seed-derived columns plus a feed jitter cell, never blocking the
emitter); New Game+ advances the seed for a fresh layout.

Contract points come only from collections that count toward the quota,
capped at the requirement (glass 20, gold 25, steam 15, plant 20, refined
35): reactions, feedstock (sand/water) collections, and non-quota or
over-quota goods score 0, so points cannot be farmed past the contract.
Completing a contract also awards:

- `+250` completion bonus
- `+(par_ticks - tick) * 5` speed bonus (when `tick <= par_ticks`)
- `+budget_left * 3` efficiency bonus

In contract mode, letting acid or lava reach the hazard row / outer walls, destroy a hopper, or reaching the deadline with quota unmet ends the run in `lost` phase. `next` retries with the campaign score from the start of that contract (no farming points from a failed attempt); `reset` does the same for the current contract.

## Built-In Blueprints & ID-Graph Exports

- `smelter` (6×4): Conveyor rail (`>>>`) feeding Sand and Gold Ore into a Lava-heated Furnace (`F`) coupled to a Hopper (`C`).
- `separator` (6×4): Glass-walled tank demonstrating Sand sinking through Water and Oil floating above Water.
- `acid_trap` (6×4): Glass-lined basin holding Acid (`a`) over Iron (`i`) and Stone (`#`) to prove acid-proof Glass containment.

Running `blueprint export [name]` emits tab-separated ID-graph triples under `id.sand-factory/v1:...`:

```text
id.sand-factory/v1:blueprint:smelter	type	"blueprint"
id.sand-factory/v1:blueprint:smelter	name	"smelter"
id.sand-factory/v1:blueprint:smelter	dims	"6x4"
id.sand-factory/v1:blueprint:smelter	rle	"G.s.g.>>>FLg###C#g6."
```

## Canonical Snapshot Format (`SF1:...`)

`snapshot` serializes the seed, mode, contract ID, phase, tick, budget, score, collected counters, cursor/tool/brush/emitter/hazard counters, RLE-encoded 24×14 grid, and all blueprints into a single deterministic line:

```text
SF1:<seed>:<mode>:<contract>:<phase>:<tick>:<budget>:<score>:<collected>:<meta>:<grid_rle>=<blueprints>
```

Malformed or forged snapshots passed to `restore` safely fall back to
`init(0)`: restore validates reachable state (phase/quota/deadline
consistency, budget and hint accounting, score bounded by collections plus
the win bonus, emitter material, starter blueprints at 6×4, canonical
numbers and RLE). The meta field now ends with campaign score and hints
used; legacy SF1 snapshots with 8-field meta (no campaign/hints) or 9-field
meta (no hints) still restore, with the missing fields `0`, and a legacy
scoring allowance keeps pre-existing scores valid.

## Verified Seed-0 Contract 1 Walkthrough

Quota goods cannot be painted in contract mode — glass must be produced.
Three lava-heated furnaces, each with sand to smelt and a hopper beside it
to collect the glass (expect #29 and the Lane VI win expect):

```text
paint furnace 5 5
paint lava 6 5
paint stone 6 6
paint stone 7 5
paint hopper 5 6
paint sand 4 5
paint furnace 11 5
paint lava 12 5
paint stone 12 6
paint stone 13 5
paint hopper 11 6
paint sand 10 5
paint furnace 17 5
paint lava 18 5
paint stone 18 6
paint stone 19 5
paint hopper 17 6
paint sand 16 5
step
step
next
```

Verified result: `phase` `"won"`, `collected.glass` `3`, budget spent `45`
of `60`; `next` opens Contract 2 with the campaign score carried over.
Losing is equally reachable: idle/step to the tick-80 deadline, or paint
acid on the hazard row and `step` — then `next` retries Contract 1.

## Platforms & Manifest

Declared in `app.toml`:

- **App metadata**: `id = "sand-factory"`, `name = "Sand Factory"`, `version = "0.1.0"`, `primary_genre = "falling-sand"`, `genres = ["falling-sand", "automation", "sandbox"]`
- **Program & web interface**: `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/sand-factory"`
- **Supported platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sand-factory-web.wasm"`
- **Purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc:2329-2330` returns `wants = |_m| "{}"` with zero runtime capability requests — passive `graph_triples` are emitted in `records`, with 69 inline `expect` tests; note the manifest contract tension between `purity = "pure"` + non-empty `permissions` and empty `wants`)
- **Build scripts**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh` (all three delegate to `pkgs/id/scripts/build-midway.sh`)

Lane SW: arrow/word cursor aliases, `run` (= step 10), declared
button row, budget/over-par DANGER line, and `next` after a win opens
the next contract (retry after a loss).

Lane VI (tranche EE, #31519): hard deadline at 2× par (no more stepping
forever / soft-locked budget), campaign score carried through `next`
with failed-attempt points discarded on retry, campaign completion +
New Game+ after contract 4, per-contract `hint` always in the view,
quota-progress collection feedback, deadline/hazard-proximity DANGER
warnings, finished contracts frozen against `clear`, legacy 8-field
SF1 snapshots still restore.

Lane YO (tranche HK): verbatim state-aware `Buttons:` deck, loud invalid
input with zero state change (empty/extra words/out-of-range step/edge
cursor), hints cost 3 budget and lower the grade (tip no longer free in the
view), sandbox unscored in records with reset/entry zeroing, contract
select locked to unlocked contracts, quota-capped collection scoring with
reaction/feedstock points removed, reachable-state snapshot validation
(legacy 8/9-field SF1 preserved), always-on GOAL/DANGER/GRADE lines, seed
shapes the layout and advances on New Game+, reset/next/mode preserve
blueprints, tool, brush and cursor.

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:153`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` (`game/Game.roc:153`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/sand-factory-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `id-midway-kit` to `../../../examples/roc-stdio/platform.roc`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `app.toml` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, whereas `wants` (`game/Game.roc:2329-2330`, checked by the inline `expect` at `game/Game.roc:2729-2741`) returns `wants = |_m| "{}"` unconditionally with zero runtime host subscriptions or capability requests (graph blueprint metadata is emitted passively via `records`; 69 inline `expect` checks in `game/Game.roc`).

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/sand-factory/app.toml`, `game/Game.roc` (2910 lines, 69 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `7de87a496888`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                                                                         | Status                 |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `[app].id`                    | `"sand-factory"`                                                                                                      | `game/Game.roc:2343` (`"app_id":"sand-factory"` in `records`)                                                                                      | Match                  |
| `[app].name`                  | `"Sand Factory"`                                                                                                      | `README.md` title                                                                                                                                  | Match                  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                                                                                   | Match                  |
| `[app].primary_genre`         | `"falling-sand"`                                                                                                      | Deterministic 24x14 falling-sand cellular simulation                                                                                               | Match                  |
| `[app].genres`                | `["falling-sand", "automation", "sandbox"]`                                                                           | Contract factory automation and unscored sandbox mode                                                                                              | Match                  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `Game.program` (`game/Game.roc:142-153`)                                                                               | Match                  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                                                                                  | Match                  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `Game.program` to `roc-web-wasm`                                                                                           | Match                  |
| `[interfaces.web].route`      | `"/sand-factory"`                                                                                                     | Canonical adapter route matching `app.id`                                                                                                          | Match                  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`)                                                      | Match                  |
| `[platforms].default_surface` | `"text"`                                                                                                              | Text grid, HUD, and verbatim `Buttons:` row                                                                                                        | Match                  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command physics, blueprint, and contract controls                                                                                             | Match                  |
| `[platforms].wasm_bundle`     | `"web/sand-factory-web.wasm"`                                                                                         | `web/build.sh:9` invokes `pkgs/id/scripts/build-midway.sh`                                                                                         | Match                  |
| `[platforms].purity`          | `"pure"`                                                                                                              | `wants` returns `"{}"` unconditionally (`game/Game.roc:2329-2330`, expect at `L2728-2741`)                                                         | Discrepancy (see note) |
| `[platforms].permissions`     | `["graph", "graph.read"]`                                                                                             | Non-empty `permissions` paired with `purity = "pure"` and empty `wants`; `graph_triples` are emitted passively in `records` (`game/Game.roc:2345`) | Discrepancy (see note) |

**Discrepancy note**: `app.toml` declares `purity = "pure"` alongside non-empty `permissions = ["graph", "graph.read"]`, while `game/Game.roc:2329-2330` returns `"{}"` from `wants` with zero runtime capability requests (blueprint triples are emitted passively inside `records` at `game/Game.roc:2345`). Tracked for maintainer decision between clearing `permissions = []` (matching L1 pure behavior) or updating `purity` and wiring active graph capability requests.
