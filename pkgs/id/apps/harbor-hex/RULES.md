# Harbor Hex: first playable rules slice

This file fixes the board rules for the first game in code#23601. The game is a two-seat connection game on a radius-two hex board (19 cells). X owns the west and east docks; O owns the north and south docks. Each cell is a neutral hex with a fork channel joining two adjacent edge faces: `q` joins the q and r faces, `r` joins r and s, and `s` joins s and q, so routes can turn and detour instead of only running straight.

On a turn, the active player chooses one neutral hex and turns its channel to one of the three forks. That move claims the hex for the player. A claimed hex cannot be turned again. Two neighboring hexes connect only when both channel ends meet across their shared edge. A player's route must stay on that player's claimed hexes and connect both of that player's docks. The first route wins; if every hex is claimed without a route, the game is a draw.

The first implementation slice should make the board geometry and route oracle a pure function of the saved model. Inputs name an axial coordinate and a fork (`q`, `r`, or `s`); invalid coordinates, occupied cells, invalid forks, and moves after a result leave the model unchanged. A successful move increments the ply count exactly once. Replaying the same move sequence from the initial state must produce the same model and result.

## Test oracle

The oracle is the graph implied by the rules above: a hex contributes its two fork faces; adjacent cells are joined iff both open the shared face, and a dock connects only through a face opening on its shore; a win exists iff a graph component contains a matching pair of owned docks. Tests should compare the game result with an independent breadth-first search over that graph, including a path that touches only one dock, a path that touches both, a mismatched shared edge, an opponent-owned interruption, an invalid move, and a full-board draw.

The Roc core remains pure (`purity = "pure"`, `permissions = []` in [`app.toml`](app.toml)) and is shared across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`). Seat assignment, stale-turn rejection, versioned snapshots, records, manual step controls, touch layout, and compiled-host checks are required before the Harbor Hex box in code#23601 is checked.

## Manifest, Host ABI & Capability Contract

Verified against [`app.toml`](app.toml):

- **Identity & surface:** `id = "harbor-hex"` (`Harbor Hex`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/harbor-hex"`), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/harbor-hex-web.wasm"`.
- **Purity & capabilities:** `purity = "pure"` and `permissions = []`, matching a capability-free `wants` contract (`"{}"`) governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Host ABI targets:** Binds [Plaza ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), [`roc-web-wasm` ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`), and the native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/README.md) platform.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`)
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
