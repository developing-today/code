# Morris Mill

Two players share a mill board with nine junctions (`a1`–`c3`). **A** starts. Make a straight line of three stones horizontally, vertically or diagonally. You also win if your rival has no legal slide after placement.

- Move the cursor with **WASD** (arrow keys, `^v<>`, and `up`/`down`/`left`/`right` work too; input is case-insensitive). Press **X** on a free junction to place a stone. Each side gets three.
- Once all six are down, press **X** to select one of your movable stones. Move the cursor to a linked, empty neighbor and press **X** again. The selected stone appears in lowercase in the text view. Press **Z** to cancel.
- Typed algebraic commands are supported alongside WASD+X: `place a1` (or `a1`) during placement and `move b1 b2` (or `b1 b2`) during sliding.
- Send `bot` before the first move (or after the match, for the rematch) to toggle the tactical AI opponent for **B**; the setting locks once stones are down, so nobody can hand B's move to the bot mid-match and take the seat back. The bot takes immediate wins, blocks immediate mills, and otherwise plays a two-ply minimax over mobility, the centre hub and mill threats, including forks. The match seed varies its choice among near-equal moves — never its wins or blocks — so a memorised line does not replay identically every match.
- Slides follow a single track. Diagonal moves must enter or leave the center. You cannot jump over another stone.

The view footer is a state-aware button row for the default-controls deck — for example `Buttons: s d x hint bot reset` at the start — listing verbatim only the commands that do something in exactly that state: no `next` before the finish, no `bot` once stones are down, no `z` with empty hands, no cursor direction into the edge. The bracketed labels (`[Hint]`, `[Undo]`, `[Bot]`, `[Next]`, `[Reset]`) are still accepted as aliases. Junk input — unknown words, bad junctions, wrong-phase commands — never changes the state.

## Score, hints, undo, danger, rematch, grade

The live score is per side, shown in the view and in `records` (`score_a`, `score_b`, `hints_used`, `undos_used`, `seed`, `level`, `grade`): **100** per stone, **5** per mobility link (empty linked neighbors of your stones), **60** for a mill threat (a winning move on your next turn), **500** for the win, **50** each for a draw, minus hint and undo charges.

Send `hint` to buy the scorer's best move for the side to move. The view names it, the cursor moves onto it — holding the stone to slide, when sliding — so **X** plays it. A hint costs **25** points, plus 5 per escalation level, charged to the side that asked and recorded on the history tape so the cost survives saves. One hint per turn (repeating it while it shows is free and does nothing) and at most three per side per match.

Send `undo` for a paid takeback: **25** points charged to the side whose move comes back (to **A**, both plies, against the bot), at most three undos per match. Undo never refunds: hints and undos already bought stay charged after the board rewinds.

When your rival can complete a mill (or block you out) on their next turn, the view warns `Danger: B can win next - block the mill!` for the side to move. It names the danger, not the blocking move — that is what the paid hint is for.

Send `next` after a win or draw for a rematch: a fresh board with the bot setting preserved (the bot stays on **B** and **A** moves first), the seed advanced so the bot's near-equal choices vary, and the level escalated — bot jitter shrinks (gone from level 2) and hints cost more — unless **B** won, in which case the same level is retried on the new seed. Level caps at 5. Before the match ends, `next` does nothing. Send `reset` to restart the same seed at level 0 with the bot cleared; abandoning a match earns no grade.

A finished match grades **A** from **S** to **F**: outcome points, a speed bonus for a fast win, the final board margin, minus 15 per hint or undo A bought. A fast clean win is S, a clean draw C, a close loss D, a rout F. The leaderboard score in `records` is likewise net of the winner's charges, plus a level bonus.

A win on turn 30 counts. Otherwise the match ends in a draw at that limit. Only completed placements and slides count toward it.

## Saves

New snapshots are `M5...` (hotseat) / `M6...` (bot): cursor, selection, hint and undo counts per side, whether the hint line is showing, seed, level and a checksum, then up to 30 legal turns. `restore` validates reachable state, not just shape — every move code must replay legally in sequence, charges and level must respect their caps, a showing hint must belong to the side to move in an unfinished match, and the checksum must match — so editing a hint count or level into a save is rejected. The checksum is tamper-evident, not a signature. Legacy `M1...`–`M4...` snapshots still restore with seed and level zero and their original hint allowance; they are never written again, because their header cannot carry undo charges, seed or level. `restore` also accepts `HistorySave` JSON saves from `id-midway-kit`, whose tape replays `hint A` / `undo B` charge entries (including legacy tapes with repeat hints or an early `next`). `records` emits `match` `app_result`, `RunGraph` proposals, and `id.backup/v2` manifests.

## Hosts and checks

Declares `id = "morris-mill"` (`name = "Morris Mill"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/morris-mill"`), and the eight platforms in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`), using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/morris-mill-web.wasm"`, `purity = "pure"`, and `permissions = []` (`wants = |_m| "{}"` and 32 inline `expect` tests in `game/Game.roc`).

From `pkgs/id/apps/morris-mill` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` README](../../examples/roc-stdio/README.md) ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program` (`game/Game.roc:39`); `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio_full(Game.program, "morris-mill")` from `id-midway-kit`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:637-638` (`wants = |_m| "{}"`, covered by 32 inline `expect` tests).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T02:00:41Z` (`origin/main` `d1184387a266`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                         | Verified source / contract alignment                                                                                                                                                                                                                                 |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "morris-mill"`, `name = "Morris Mill"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`                                                                                      | Matches `app_id: "morris-mill"` (`game/Game.roc:671,690,731`) and directory `pkgs/id/apps/morris-mill/`.                                                                                                                                                             |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                         | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:39`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).            |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/morris-mill"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                           |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/morris-mill-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio_full(Game.program, "morris-mill")`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 32 inline `expect` checks (`L874-1166`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                               | `wants = \|_m\| "{}"` (`game/Game.roc:637-638`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                  |
