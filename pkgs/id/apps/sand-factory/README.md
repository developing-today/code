# Sand Factory

A deterministic 24×14 falling-sand physics, cellular reaction, and conveyor logistics game inspired by _Noita_, _The Powder Toy_, _Sandustry_, and _Factorio_ — built in pure Roc with escalating factory contracts, reusable blueprints, canonical RLE snapshots, and shareable ID-graph contraption exports.

## Quickstart

- **Contract mode** (default): complete 4 escalating production contracts while staying within budget and protecting containment and hoppers from acid and lava hazards.
- **Sandbox mode** (`mode sandbox`): unlimited budget and disabled hazard failure for open-ended physics experiments.

## Controls

| Command                          | Action                                                                |
| -------------------------------- | --------------------------------------------------------------------- |
| `paint <mat> <x> <y>`            | Paint `<mat>` (symbol or name) at `(x, y)` using current brush radius |
| `line <mat> <x1> <y1> <x2> <y2>` | Draw a straight line of `<mat>` between two grid coordinates          |
| `brush <1-3>`                    | Set square brush radius (`1` = single cell, `2` = 3×3, `3` = 5×5)     |
| `tool <mat>`                     | Select the active material used by `place` / `x`                      |
| `w` / `a` / `s` / `d`            | Move the cursor (`@`) up, left, down, or right                        |
| `x` / `place`                    | Paint the active `tool` at the cursor                                 |
| `erase`                          | Clear cells at the cursor (`.`, free in contract mode)                |
| `step [N]`                       | Advance the simulation by `1` or `N` ticks (`1..50`)                  |
| `mode <contract\|sandbox>`       | Switch between Contract and Free Sandbox modes                        |
| `contract <1-4>`                 | Load Factory Contract 1–4 (preserves saved blueprints)                |
| `blueprints`                     | List built-in and saved blueprints                                    |
| `blueprint load <name>`          | Stamp a blueprint at the cursor (clamped inside grid bounds)          |
| `blueprint save <name>`          | Capture a 6×4 region starting at the cursor                           |
| `blueprint export [name]`        | Emit shareable `id.sand-factory/v1:...` ID-graph triples              |
| `undo`                           | Restore the grid and budget prior to the last edit                    |
| `clear`                          | Clear interior cells while preserving the outer stone frame           |
| `reset`                          | Reset the current contract or sandbox (preserves saved blueprints)    |
| `legend` / `help`                | Show the material/reaction table or command guide                     |
| `records`                        | Emit host JSON with `app_result` and escaped `graph_triples`          |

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
   - `Lava + Water` → `Stone + Steam` (+10)
   - `Lava + Sand` → `Glass` (+15)
   - `Lava + Ice` → `Stone + Water` (+10)
   - `Fire + Wood / Oil / Plant` → chain `Fire` (with periodic `Steam` from burning wood)
   - `Fire + Ice` → `Water + Steam` (+5)
   - `Fire + Water` → `Steam`
   - `Acid` dissolves `w`, `#`, `i`, `p`, `s`, `G` when `(tick + x + y) % 2 == 0` (**never `g`**)
   - `Water + Plant` → grows a new `p` into an empty neighbor (+10)
   - `Furnace + Heat + Gold Ore` → `Refined Gold + Gold + Steam` (+60)
   - `Furnace + Heat + Sand` → `Glass` (+15, or +35 auto-ejected into an adjacent Hopper `C`)
   - Conveyors (`>`/`<`) push resting solids laterally, feeding adjacent Hoppers (`C`) or heated Furnaces (`F`)
3. **Density Swaps** sink powders (`s`, `G`) through lighter liquids (`~`, `o`, `a`) and float oil (`o`) above water (`~`).
4. **Gravity & Dispersion** settle powders downward/diagonally and spread liquids horizontally.
5. **Steam Rise** lifts `S` upward and diagonally.

## Factory Contracts

| #   | Contract                | Budget | Par | Emitter | Quota                               | Hazard Row |
| --- | ----------------------- | -----: | --: | ------- | ----------------------------------- | ---------: |
| 1   | **Glassworks**          |     60 | 40t | `s`     | 3 Glass                             |  `y >= 13` |
| 2   | **Alchemical Refinery** |     70 | 50t | `~`     | 3 Steam, 2 Plant                    |  `y >= 13` |
| 3   | **Gold Smelter**        |     80 | 60t | `G`     | 2 Gold, 2 Refined                   |  `y >= 12` |
| 4   | **Perpetual Reactor**   |     95 | 75t | `o`     | 2 Glass, 2 Gold, 2 Steam, 1 Refined |  `y >= 11` |

Completing a contract awards:

- `+250` completion bonus
- `+(par_ticks - tick) * 5` speed bonus (when `tick <= par_ticks`)
- `+budget_left * 3` efficiency bonus

In contract mode, letting acid or lava reach the hazard row / outer walls or destroy a hopper ends the run in `lost` phase.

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

Malformed snapshots passed to `restore` safely fall back to `init(0)`.

## Verified Seed-0 Contract 1 Walkthrough

Starting at `init(0)` (Contract 1 _Glassworks_, budget `60`, par `40t`, quota `3 Glass`):

```text
paint glass 15 8
paint glass 17 8
paint glass 19 8
paint hopper 15 9
paint hopper 17 9
paint hopper 19 9
step 2
```

Verified result (`game/Game.roc` test #29):

- `phase`: `"won"`
- `tick`: `1`
- `budget_left`: `45` (spent `15`: 3×1 glass + 3×4 hopper)
- `collected.glass`: `3`
- `score`: `640` (`3×20` glass + `250` completion + `39×5` par bonus + `45×3` budget bonus)

## Platforms & Manifest

Declared in `app.toml`:

- **App metadata**: `id = "sand-factory"`, `name = "Sand Factory"`, `version = "0.1.0"`, `primary_genre = "falling-sand"`, `genres = ["falling-sand", "automation", "sandbox"]`
- **Program & web interface**: `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/sand-factory"`
- **Supported platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sand-factory-web.wasm"`
- **Purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` — passive `graph_triples` are emitted in `records`, with 48 inline `expect` tests)
- **Build scripts**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh`

Lane SW: arrow/word cursor aliases, `run` (= step 10), declared
button row, budget/over-par DANGER line, and `next` after a win opens
the next contract (retry after a loss).
