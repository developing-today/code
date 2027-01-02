# Quarry Four

Drop a stone into the marked column. Gravity places it on the lowest free square. Four in a row horizontally, vertically or diagonally wins immediately. A full board without a line is a draw.

Each stone scores one point. A win replaces that total with 100 plus the number of unused squares. Easy varies its choice with the seed and turn. Normal extends lines and favors central columns. Hard looks for rival wins and avoids giving an opponent a winning square above its stone.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, H moves the cursor to the hinted drop (the best-rated move at Hard strength, without playing it), Z undoes the last move -- including a winning one -- B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. N plays the pending computer move, and after a win or draw starts the next match with the following seed. Enter `reset` to restart with the original seed. Restart and next both keep the chosen humans and level. Every command also accepts its capital and a word alias (`left`/`right`, `play`/`drop`/`confirm`/`enter`, `auto`, `cpu`/`advance`, `humans`/`players`, `level`/`difficulty`, `hint`, `undo`/`back`, `next`, `restart`), all folded to one canonical command before dispatch.

The view shows the live score for all four seats with the move count and squares left, a button row for the current state, and a warning when a rival can win on the next drop (or a note when the seat to play has a winning drop). Records carry the same live score per seat plus `moves_left`, `outcome`, `leader` (`p1`-`p4` or `tie`), `hint_column` (1-based, 0 when no human hint applies) and `threat`.

The pure Roc world (`id = "quarry-four"`, `name = "Quarry Four"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, 10 inline `expect` tests in `game/Game.roc`) targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/quarry-four"`, and `wasm_bundle = "web/quarry-four-web.wasm"`. The snapshot format is unchanged by the hint/undo/next commands: snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/quarry-four/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/quarry-four/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/quarry-four/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/quarry-four/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`,
  `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports
  `web_error_ptr` / `web_error_len`) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `app.toml` declares `purity = "pure"` and
  `permissions = []`, matching `game/Game.roc:302-303` (`wants = |_m| "{}"`,
  checked at `game/Game.roc:395` and wired into `Game.program` at `game/Game.roc:30`) per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  — no host capability requests or runtime subscriptions.
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "pure"`, `permissions = []`, matching `wants = |_m| "{}"` at `game/Game.roc:303` and 10 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Manifest (`app.toml`) Audit

Line-by-line audit of `app.toml` against `game/Game.roc`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` at `54eb23d203afb11c34ea711ae79a85d5a04699fc` (`2027-01-01T06:10:07Z`): **zero drift**.

| Manifest Field                              | Declared Value                                                                                                        | Source Verification                                                                           | Status |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------ |
| `[app].id` / `name` / `version`             | `"quarry-four"` / `"Quarry Four"` / `"0.1.0"`                                                                         | `game/Game.roc:312` emits `"app_id":"quarry-four"`                                            | Match  |
| `[app].primary_genre` / `genres`            | `"board"` / `["board", "strategy"]`                                                                                   | Matches four-in-a-row gravity strategy board gameplay in `game/Game.roc`                      | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                          | `program/main.roc:10` binds `Game.program` (`game/Game.roc:20`, `L30`)                        | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/quarry-four"`                                                                                        | `web/main.roc:10` binds `Game.program`; route matches `app.id`                                | Match  |
| `[platforms].supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                                     | Text-first board and line commands in `game/Game.roc` (481 lines, 10 `expect` tests)          | Match  |
| `[platforms].wasm_bundle`                   | `"web/quarry-four-web.wasm"`                                                                                          | `web/build.sh:9` invokes `build-midway.sh` emitting `web/quarry-four-web.wasm`                | Match  |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                                       | `game/Game.roc:302-303` `wants` returns `"{}"` (no host capabilities requested)               | Match  |
