# Signal Circuit (`signal-circuit`)

> Canonical per-game specification for `#28437` and `#28452`.

> **Manifest Description:** Deterministic logic-gate circuit-routing puzzle simulator with 8 progressive truth-table levels, par scoring, snapshot/restore, and multi-attempt replay overlay.

## Metadata

| Field                  | Value                                                                                              |
| ---------------------- | -------------------------------------------------------------------------------------------------- |
| **Slug**               | `signal-circuit`                                                                                   |
| **Title**              | Signal Circuit                                                                                     |
| **Status**             | `implemented`                                                                                      |
| **Type**               | `game`                                                                                             |
| **Genre / Tags / Era** | Logic-gate circuit-routing puzzle sim; puzzle, simulation, logic, circuits, replay-overlay; modern |
| **Catalog Issue(s)**   | `#28437`, `#28452` (Logic-Gate Circuit-Routing Puzzle Sim)                                         |
| **Code Location**      | `pkgs/id/apps/signal-circuit/`                                                                     |
| **Last Verified**      | `2026-12-31`                                                                                       |

## Core Concept

Shenzhen I/O / Turing Complete-inspired logic-gate circuit-routing puzzle simulator built in pure Roc. Players wire fixed input pins to fixed output pins across 8 progressive digital logic circuits using combinational and synchronous components, then execute a deterministic 3-valued signal-propagation simulation over every row of the level's truth table and optimize against gate-count and cycle-count par budgets.

## Mechanics

- **3-Valued Synchronous Signal Propagation:** Evaluates `Undriven`, `Low`, and `High` signals tick-by-tick up to 28 ticks per truth-table row, detecting combinational feedback oscillations and preventing unconnected pins from falsely matching `0`.
- **Gate & Routing Palette:** `AND`, `OR`, `XOR`, `NAND`, `NOT`, `DELAY` (1-cycle synchronous register), `WIRE`, `SPLIT` (1-to-3 fan-out), and `CROSS` (insulated orthogonal crossover), each rotatable across 4 orientations (`e`, `s`, `w`, `n`).
- **8 Progressive Levels:** Inverter, Half-Adder, 2-to-1 Mux, Parity Checker, Comparator, Majority Voter, Decoder, and Priority Encoder.
- **Par Scoring & Persistence:** Awards level clear points plus gate-par and cycle-par bonuses (1–3 stars); persists `best_score`, `best_levels_cleared`, `attempt`, and multi-attempt replay history across retries.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `text` / `true` (escape-free ASCII, `<= 78` columns)
- **Web Route / Wasm Bundle:** `/signal-circuit` / `web/signal-circuit-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `[]` (`wants = |_m| "{}"`)
- **Snapshot / Restore:** Versioned `SC1:<seed>:<count>:<tape>` command-tape replay with strict tamper/malformed rejection to `init(0)`.
- **Records & Replay Overlay:** `records` emits valid JSON containing `app_result` (`result_kind: "score"`) and `replay_overlay` (`id.replay-overlay/v1` via `pkgs/id/packages/id-replay-overlay/`).

## Code, Tests & Assets Links

- Source: [`pkgs/id/apps/signal-circuit/`](../../../pkgs/id/apps/signal-circuit/)
- Manifest: [`pkgs/id/apps/signal-circuit/app.toml`](../../../pkgs/id/apps/signal-circuit/app.toml)
- Core Logic & Tests: [`pkgs/id/apps/signal-circuit/game/Game.roc`](../../../pkgs/id/apps/signal-circuit/game/Game.roc) (28 inline `expect` tests)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
