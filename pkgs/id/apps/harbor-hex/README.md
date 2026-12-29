# Harbor Hex

A pure route model for an original two-seat hex-channel connection game on a radius-two axial hex board (19 cells). `X` links the west and east docks; `O` links the north and south docks. See `RULES.md` for the full rules.

Each tile is a fork channel: a `q` tile joins its `q` and `r` faces, an `r` tile joins `r` and `s`, and an `s` tile joins `s` and `q`. Adjacent tiles connect only where both open the shared face, and a dock counts only through a face opening on the matching shore (`q` faces west/east for `X`, `r` faces north/south for `O`), so routes can turn corners and detour around blocks. The view's "Route needs" count is exact — the fewest empty cells on any shore-to-shore path, or `blocked` when no path exists.

## Manifest Summary (`app.toml`)

- **App ID / Metadata**: `harbor-hex` (`name = "Harbor Hex"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/harbor-hex"`
- **Supported Platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Wasm Bundle**: `web/harbor-hex-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure connection-game model implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (29 inline `expect` tests in `game/Game.roc`).
- `program/main.roc` (`program/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-world` wasm32 entry point exporting `Game.program` (`program/harbor-hex.wasm`).
- `stdio/main.roc` (`stdio/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-stdio` native `x64musl` CLI entry point supporting `records` / `state` inspection and `reset` (`stdio/harbor-hex-stdio`).
- `web/main.roc` (`web/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-web-wasm` entry point.

From the repository root, run the inline `expect` suite (29 checks in `game/Game.roc`) and build each platform target via:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/harbor-hex/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/harbor-hex/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/harbor-hex/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/harbor-hex/stdio/build.sh
```

## Commands & Persistence

- **Move input**: `<cell> <axis>` where `<cell>` is `1`..`19` and `<axis>` is `q`, `r`, or `s` (for example, `10 q`). Commands are case-insensitive and extra spacing is collapsed; the recorded move canonicalises to lowercase. Junk input is a loud `ERROR:` note and changes nothing else — board, turn, counters, and debt are untouched (including in a restored CPU-turn state, where only `[Solo]` lets the CPU play). Hotseat two-player is the default.
- **Solo / CPU**: `solo` (aliases `cpu`, `cpu on`, `[Solo]`) makes the CPU play `O`: after each successful `X` move it replies inside the same update, and toggling solo on `O`'s turn moves at once. `hotseat` (aliases `cpu off`, `[Hotseat]`) hands `O` back to a human.
- **Hint**: `hint` (aliases `h`, `[Hint]`) names a best move for the side to move. It is capped per game by level — 3 at level 1, 2 at level 2, 1 at level 3, none from level 4 — and each use adds 1 priced hint debt (capped at 9) that survives reset, quit, next, and restore, docking score and grade, so resetting cannot refund a hint. It never touches the board or turn.
- **Undo**: `undo` (aliases `u`, `takeback`, `[Undo]`) takes back the last ply in hotseat, or both plies against the CPU, reopening a finished game (never a forfeit). Mode, banked series, level, starter, spent hints, and debt are kept; each undo lowers the grade.
- **Quit**: `quit` (aliases `[Quit]`, `forfeit`, `resign`) forfeits — in solo the human forfeits to the CPU, in hotseat the side to move forfeits. The result stands (grade `F`, score 0, no undo) and is banked by `next` or `reset`.
- **Next / rematch**: `next` (aliases `rematch`, `n`, `[Next]`) after a result banks it into the series tally and deals the next game in the same mode. A win escalates the level (fewer hints, loser starts; in solo the CPU opens after an `X` win), a solo loss eases it (level down, `X` starts), a draw holds the level. Mid-game it is an `ERROR:`.
- **Reset**: `reset` (`[Reset]`) deals a fresh board keeping the mode, banked series tally, level, starter, and hint debt; a finished result is banked first, so reset cannot erase a loss or forfeit.
- **Score / grade**: the view always shows `SCORE:` (win base plus level bonus, minus full hint debt, undos, and length; projected while live, 0 for a forfeit) and `GRADE:` (projected while live; `S`/`A`/`B`/`C` at a result, `C` for a draw, `F` for a forfeit).
- **View**: status and mode, a `GOAL:` line, board, live `Route needs:` with level/starter and hints left, `SCORE:` and `GRADE:` lines, a `DANGER:` line when the opponent is one move from completing its route, the last note, and the declared state-aware button row `Buttons: [...]` — `[Next]` only at a result, `[Quit]` only while live, `[Undo]` only when a takeback exists, `[Hint]` only while hints remain and a human is to move, `[Solo]`/`[Hotseat]` by mode (in a restored CPU-turn state `[Solo]` lets the CPU play) — so the host default-controls deck, text box, and terminal drive the same commands, each label working exactly as typed.
- **Records JSON**: `{"app_id":"harbor-hex","moves":<ply_count>,"turn":"<turn>","result":"<result>","mode":"<solo|hotseat>","cpu":<bool>,"wins_x":<live series>,"wins_o":<live series>,"draws":<live series>,"route_x":<needs or -1 blocked>,"route_o":<needs or -1 blocked>,"danger":<bool>,"round":<level>,"starter":"<X|O>","hints_used":<n>,"hints_left":<n>,"undos":<n>,"grade":"<S|A|B|C|F or empty>","hint_debt":<n>,"forfeited":<bool>,"score":<n>}` — original fields first, the rest additive. Live series counts include the current game's result; it is banked permanently by `next` (or `reset` at a result).
- **Snapshot format**: `HH3;<cpu 0|1>;<wins_x>;<wins_o>;<draws>;<round>;<starter>;<hints_used>;<undos>;<note or ->;<move1>;...` (max 256 UTF-8 bytes), or `HH4;...;<hints_used>;<undos>;<hint_debt>;<forfeit 0|1>;<note>;<move>;...` when debt or a forfeit must be carried — a fresh/debt-free snapshot stays byte-identical `HH3`. Verified on `restore` by replaying moves and comparing canonical `snapshot` output; header tallies/level are capped, debt is capped at 9 and at least the hints spent, a forfeit flag is only accepted on a live replayed position with its winner derived (never stored), and the note must be one the game itself generates, so forged snapshots restart instead of minting a series, free hints, or a fake forfeit. Legacy `HH2;<cpu>;<wins_x>;<wins_o>;<draws>;<note>;<move>;...` and `HH1;<move1>;...` snapshots still restore as level 1 with `X` starting, and an `HH3` with spent hints migrates them into debt.

## Host ABI & Platform Contracts

This app targets the `id` host ABI contracts and exposes three thin platform wrappers over `game/Game.roc`:

- **Platform ABI Specs**:
  - [`roc-world` ABI](../../examples/roc-world/ABI.md) — `program/main.roc` binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) exporting `Game.program` (`game/Game.roc:69-79`; `[program] kind = "roc-world"`, `source = "program/"`, built to `program/harbor-hex.wasm`).
  - [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) — `web/main.roc` binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) exporting `Game.program` (`game/Game.roc:69-79`), built to `web/harbor-hex-web.wasm` and served via web adapter route `/harbor-hex`.
  - [**`roc-stdio`**](../../examples/roc-stdio/README.md) — `stdio/main.roc` binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exporting `Inspect.stdio_resettable(Game.program)` (built to `stdio/harbor-hex-stdio`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & Surface Contract (`app.toml`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  - `default_surface = "text"`, `line_mode = true`
  - `purity = "pure"`, `permissions = []` (`app.toml:22-23`)
- **Host Effect Subscriptions (`wants`)**: `game/Game.roc:639-640` defines `wants = |_model| "{}"` (wired into `Game.program` at `game/Game.roc:69-79`), declaring no host subscriptions or outbound requests per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol), matching `app.toml:22-23` (`purity = "pure"`, `permissions = []`) with zero runtime ABI drift.
