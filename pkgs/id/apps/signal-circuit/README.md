# Signal Circuit

A deterministic Shenzhen I/O / Turing Complete-inspired logic-gate circuit-routing puzzle simulator written in pure Roc, integrating the shared [`pkgs/id/packages/id-replay-overlay/`](../../packages/id-replay-overlay/package.roc) (`Overlay`) package for multi-attempt ghost timelines and failure markers.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **Circuit Grid**: `10 x 5` grid (`x = 0` fixed input pins, `x = 1..8` buildable interior, `x = 9` fixed output pins).
- **Components & 3-Valued Logic (`Undriven` / `Low` / `High`)**:
  - Logic gates (counted toward `gate_count`): `AND` (`&`), `OR` (`|`), `XOR` (`X`), `NAND` (`N`), `NOT` (`!`), `DELAY` (`D`, 1-cycle synchronous register adding +1 tick latency).
  - Routing parts (counted toward `part_count`): `WIRE` (`W`, directional wire with 90-degree turn reception), `SPLIT` (`S`, 1-to-3 fan-out splitter), `CROSS` (`+`, insulated orthogonal wire crossover).
  - Every component has an orientation (`e`, `s`, `w`, `n`) rotatable clockwise via `rot`.
  - Unconnected pins remain `Undriven` (`?`) and never falsely pass a `0` truth-table expectation. Combinational feedback loops that do not settle within 28 ticks are flagged as `oscillated`.
- **8 Progressive Truth-Table Levels**:
  1. **Inverter** (`A -> Q = !A`, 2 rows, par 1 gate / 10 cycles)
  2. **Half-Adder** (`A,B -> S = A^B, C = A&B`, 4 rows, par 2 gates / 14 cycles)
  3. **2-to-1 Mux** (`A,S,B -> Q = S ? B : A`, 8 rows, par 4 gates / 16 cycles)
  4. **Parity Checker** (`A,B,C -> P = A^B^C`, 8 rows, par 2 gates / 14 cycles)
  5. **Comparator** (`A,B -> EQ = !(A^B)`, 4 rows, par 2 gates / 12 cycles)
  6. **Majority Voter** (`A,B,C -> M = (A+B+C >= 2)`, 8 rows, par 5 gates / 18 cycles)
  7. **Decoder** (`EN,S -> Y0 = EN&!S, Y1 = EN&S`, 4 rows, par 3 gates / 16 cycles)
  8. **Priority Encoder** (`D2,D1,D0 -> Y1,Y0`, 8 rows, par 4 gates / 18 cycles)
- **Scoring & Persistence**:
  - Passing all truth-table rows awards `100 * level` base points plus up to `+100` gate-par bonus and `+100` cycle-par bonus (1–3 stars).
  - `best_score`, `best_levels_cleared`, `attempt`, and the `id.replay-overlay/v1` attempt timeline persist across `reset` and `seed <n>`.

## Controls

| Command                                                       | Effect                                                                                                 |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `left`/`a`/`h`, `right`/`d`/`l`, `up`/`w`/`k`, `down`/`s`/`j` | Move cursor on the `x=1..8, y=0..4` grid                                                               |
| `at <x> <y>`                                                  | Jump cursor to `(x, y)`                                                                                |
| `put <x> <y> <gate> [e\|s\|w\|n]`                             | Place a gate/wire directly at `(x, y)`                                                                 |
| `place <gate> [dir]` or `<gate> [dir]`                        | Place a gate/wire at the cursor (`and`, `or`, `xor`, `nand`, `not`, `wire`, `split`, `delay`, `cross`) |
| `rot [x y]` / `rotate [x y]`                                  | Rotate component clockwise (`e -> s -> w -> n`)                                                        |
| `del [x y]` / `erase [x y]`                                   | Remove component at cursor or `(x, y)`                                                                 |
| `clear`                                                       | Clear all placed components on the current level                                                       |
| `run` / `sim` / `test`                                        | Run full truth-table simulation and score circuit                                                      |
| `next` / `prev` / `level <1-8>`                               | Navigate between the 8 progressive levels                                                              |
| `truth` / `trace` / `records` / `help` / `back`               | Toggle truth table, replay overlay, raw JSON records, or help                                          |
| `reset` / `seed <n>`                                          | Archive attempt and restart campaign (preserving best score & timeline)                                |

## Export & Save Schemas

- **`records` JSON**: Emits a single JSON object containing `app_id`, `seed`, `level`, `level_name`, `attempt`, `turns`, `score`, `best_score`, `levels_cleared`, `best_levels_cleared`, `gate_count`, `part_count`, `gate_par`, `cycle_par`, `last_cycles`, `rows_passed`, `rows_total`, `phase`, `replay_overlay` (`id.replay-overlay/v1` via `Overlay.encode_json`), and `app_result` (`{ app_id, result_kind: "score", players: ["p1"], score, outcome, summary }`).
- **Canonical Snapshot / Restore**: `SC1:<base_seed>:<count>:<tape>` where `<tape>` is `;`-separated canonical commands replayed strictly from `init(base_seed)`. Malformed prefixes, out-of-range seeds, count mismatches, or invalid/tampered commands reject cleanly to `init(0)`.

## Manifest (`app.toml`)

Verified line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh), and [`stdio/main.roc`](stdio/main.roc) (29 inline `expect` checks in `game/Game.roc`):

| Field                                       | Declared Value                                                                                            | Verified Against Source                                                                                                                                                                                                                                              |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id`                                  | `"signal-circuit"`                                                                                        | Matches `app_id` in `records` and `app_result` (`game/Game.roc:1542`, `1551`)                                                                                                                                                                                        |
| `[app].name` / `version`                    | `"Signal Circuit"` / `"0.1.0"`                                                                            | Matches README title and initial release                                                                                                                                                                                                                             |
| `[app].primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "simulation", "logic", "circuits", "replay-overlay"]`                            | Matches logic-gate circuit-routing puzzle wrapping `id-replay-overlay`                                                                                                                                                                                               |
| `[program]`                                 | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) binds `Game.program` (`game/Game.roc:96-106`)                                                                                                                                                                                 |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/signal-circuit"`                                                           | [`web/main.roc`](web/main.roc) binds `Game.program`                                                                                                                                                                                                                  |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 line-mode hosts; [`stdio/main.roc`](stdio/main.roc) binds `Game.stdio_program` (`game/Game.roc:108-113`)                                                                                                                                                           |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                         | Escape-free line-mode text views (`<= 78` cols)                                                                                                                                                                                                                      |
| `[platforms].wasm_bundle`                   | `"web/signal-circuit-web.wasm"`                                                                           | Built via [`web/build.sh`](web/build.sh) -> [`build-midway.sh`](../../scripts/build-midway.sh)                                                                                                                                                                       |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `wants = \|_m\| "{}"` (`game/Game.roc:1575`, verified by `expect` #28 at `game/Game.roc:2200-2216`); conforms to [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol) |

## Verification

```sh
roc test pkgs/id/apps/signal-circuit/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app signal-circuit
```

### Manifest (`app.toml`) Audit

- **Run:** `20270102-000606z` (2027-01-02T00:06:06Z / 2027-01-01T18:06:06-06:00)
- **Model:** `Gemini` (executing runtime exposes only the generic name `Gemini`)
- **Selection seed:** `Gemini|2027-01-02T00:06:06Z|2027-01-01T18:06:06-06:00`
- **Base SHA:** `eeb891f7e24a7fb888bd1ecd81d0065652eba71b`
- **Parity:** `id = "signal-circuit"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` at `game/Game.roc:1575`, `29` inline `expect` checks in `game/Game.roc`.
- **Notes:** Fixed broken Markdown table row caused by unescaped pipe characters in `wants = |_m| "{}"` cell; no semantic drift between app.toml and game/Game.roc.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
