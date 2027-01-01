# Tide Lines

Two players race to align four buoys on a 5 by 5 sea. Every placement can move your opponent's pieces.

Use **WASD** (or the arrow keys) to move the shared cursor. **X** places your buoy on an empty square and shifts the entire row one cell in the arrow direction. The end wraps around. After both players move, all arrows reverse — the display counts down to the reversal. **Z** spends your one anchor to place without shifting the row. An anchor prevents drift only for this move.

Four or more in an unbroken row, column or diagonal after the tide wins. Lines do not wrap. If the shift gives only the opposing colour a line, they win. Two simultaneous lines by different colours or a full board with no winner give a draw.

The scoreboard rates every unspoiled four-cell window (two buoys = 8, three = 30, four = 100) for each side, and the view always shows GOAL, DANGER (who threatens four), SCORE (points, series tally, hint debt, hints left) and GRADE lines. Junk or inapplicable input — an unknown word, an occupied square, a spent anchor, the wrong seat, a solo key on O's turn — is a loud `ERROR:` that changes nothing but the note; in particular it never triggers a CPU reply. The declared button row is state-aware and every label is a verbatim lowercase command token that fires in that state (for example `Buttons: s d x z f g p hint` on a fresh board; cursor keys vanish at their edge, `next` appears only at a result, `quit`/`undo` only once a move exists).

## Solo vs CPU

**F** (drift) and **G** (anchor) place for X and the CPU answers for O at once, then the cursor jumps to the next empty water so repeated presses keep playing. Solo keys only work on X's turn in an unpaired game, so mixing hotseat moves can never make the CPU play the wrong colour. The CPU takes an immediate win, blocks your immediate four, refuses moves that hand you a line, hoards its anchor unless it clearly pays, and suppresses your windows twice as hard from move 10. Its strength follows the level (starting at 2): an X win escalates it (harder suppression, cheaper anchor, fewer hints), a solo loss eases it, a draw holds it.

## Text commands

Buttons, the auto text box and the terminal share one command path. Case, spacing and brackets are ignored, and words alias the keys: `up`/`down`/`left`/`right` (or `north`/`south`/`west`/`east`, `arrowup`, …), `place`/`drift`/`enter`, `anchor`, `solo`, `solo-anchor`, `pair`, `hint`, `undo`, `quit`/`forfeit`, `next`/`rematch`, `reset`/`restart`. A cell can also be named directly (a1 top-left to e5): `c3` drifts there, `c3!` anchors, `fc3` and `gc3` are the solo forms.

`hint` names a best move for the side to move; it is capped per game (3 at level 1 down to none from level 4) and each use adds priced hint debt (capped at 9) that survives reset, quit, next and restore and docks score and grade, so resetting cannot refund it. `undo` takes back one ply (both plies against the CPU), costs grade, and cannot refund a hint or undo a forfeit. `quit` forfeits — grade F, score 0. `next` (or `reset` at a result) banks the series tally and deals the next game; every fresh board flips the starting tide and moves the cursor, so a memorised line cannot simply be replayed. A win grades S–D by priced penalty, a draw C/D, a loss or forfeit F.

## Play together

- Share one device by default. The display names the side to move.
- In a shared ID world, press **P** (or send `pair`) before any placement to reserve X. A second participant presses **P** for O. The host must provide distinct, stable positive participant IDs. Only the current seat can move or place. A third participant can watch.
- Send `next`/`rematch` after a result, or `reset`/`restart` to start over. In paired mode only a seat can reset, and only before the first move (which cancels the pairing) or after the result — the next paired game swaps the seats, so the player who had O opens as X. A live paired game cannot be reset; `quit` forfeits it. Hint and undo honour the seats too (hint on your turn, undo by the player who made the last move). A participant who disconnects during a paired game must return with the same ID to continue.

The world stores both seat IDs, the cursor and at most 25 placement codes, plus additive arcade fields (hint debt, hints, undos, level, series tally, attempt, solo/forfeit flags and the note) emitted only when non-default, so a fresh snapshot is byte-identical to the legacy form and older checkpoints restore unchanged. Restoring replays the legal placements and bounds-checks every arcade value before use. Records additionally report `score_x`, `score_o`, `anchor_x`, `anchor_o`, the cursor cell, level, attempt, hint debt, series tally, grade and score.

## Local replay

Start the game with the unsigned seed `18446744073709551615` (`18446744073709551615n` in JavaScript) for the seed-zero opening driven by participant commands. This preset requests no subscriptions and ignores host events. The game keeps this preset across resets, rematches and save restores. Seed zero itself retains the ordinary subscriptions.

Try `x`, `s`, `x` for a two-move opening. Undo and cancelling a pairing keep the preset. Only local saves include `"local_only":1`.

## Platforms and manifest

Declared in `app.toml` (`id = "tide-lines"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/tide-lines`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/tide-lines-web.wasm"`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players"]`
- The default `wants` response subscribes to `players`. Inline `expect` tests in `game/Game.roc` cover ordinary play and local replay.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tide-lines/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/stdio/build.sh
```

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)):** `program/main.roc` exposes `Game.program` (`[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)):** `web/main.roc` exposes `Game.program` (`wasm_bundle = "web/tide-lines-web.wasm"`, web adapter route `/tide-lines`).
- **`roc-stdio` target:** `stdio/main.roc` exposes `Inspect.stdio(Game.program)` (`default_surface = "text"`, `line_mode = true`).
- The manifest grants `players` for ordinary sessions. Local replay requests no capabilities.

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`01a6afa194b9`):

| Manifest Field                              | Declared Value                                           | Verified Source / Contract                                                                                                                                                                                                                                                                                                       |
| :------------------------------------------ | :------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `tide-lines` / `Tide Lines` / `0.1.0`                    | [`app.toml`](app.toml) (`primary_genre = "board"`, `genres`: `board`, `strategy`)                                                                                                                                                                                                                                                |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                 | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/tide-lines.wasm (via `build-midway.sh`)`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                                                                                                                        |
| `[interfaces.web].mode` / `route`           | `adapter` / `/tide-lines`                                | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/tide-lines-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                                                                                                                                          |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`                 | 3 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/tide-lines-stdio (via `build-midway.sh`)`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)                                                                                              |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                          | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                                                                                                                                            |
| `[platforms].purity` / `permissions`        | `impure` / `["players"]`                                 | `game/Game.roc:983-989` subscribes to `"players"` (`{"v":1,"subscribe":["players"],"requests":[]}`) in ordinary sessions and `[]` when `m.local_only` is set per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| Inline `expect` coverage                    | `54` inline `expect` checks in `game/Game.roc:1182-1465` | Verified statically against [`game/main.roc`](game/main.roc); **0 code-level drift**                                                                                                                                                                                                                                             |
