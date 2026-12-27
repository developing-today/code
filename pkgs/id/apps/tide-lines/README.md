# Tide Lines

Two players race to align four buoys on a 5 by 5 sea. Every placement can move your opponent's pieces.

Use **WASD** (or the arrow keys) to move the shared cursor. **X** places your buoy on an empty square and shifts the entire row one cell in the arrow direction. The end wraps around. After both players move, all arrows reverse — the display counts down to the reversal. **Z** spends your one anchor to place without shifting the row. An anchor prevents drift only for this move.

Four or more in an unbroken row, column or diagonal after the tide wins. Lines do not wrap. If the shift gives only the opposing colour a line, they win. Two simultaneous lines by different colours or a full board with no winner give a draw.

The scoreboard rates every unspoiled four-cell window (two buoys = 8, three = 30, four = 100) for each side, warns when a side threatens four, and names the last move. It also explains itself when a press would do nothing — cursor on an occupied square, anchor already spent, waiting for the second seat — instead of failing silently. The declared button row is `Buttons: [w] [a] [s] [d] [x] [z] [f] [g] [p] [reset]`.

## Solo vs CPU

**F** (drift) and **G** (anchor) place for X and the CPU answers for O at once, then the cursor jumps to the next empty water so repeated presses keep playing. Solo keys only work on X's turn in an unpaired game, so mixing hotseat moves can never make the CPU play the wrong colour. The CPU takes an immediate win, blocks your immediate four, refuses moves that hand you a line, hoards its anchor unless it clearly pays, and suppresses your windows twice as hard from move 10. One winning line to try: `gc3 fc2 fe2 fb4 fa5 fc4 fe5`.

## Text commands

Buttons, the auto text box and the terminal share one command path. Case and spacing are ignored, and words alias the keys: `up`/`down`/`left`/`right` (or `north`/`south`/`west`/`east`, `arrowup`, …), `place`/`drift`/`enter`, `anchor`, `solo`, `solo-anchor`, `pair`, `restart`/`rematch`. A cell can also be named directly (a1 top-left to e5): `c3` drifts there, `c3!` anchors, `fc3` and `gc3` are the solo forms.

## Play together

- Share one device by default. The display names the side to move.
- In a shared ID world, press **P** (or send `pair`) before any placement to reserve X. A second participant presses **P** for O. The host must provide distinct, stable positive participant IDs. Only the current seat can move or place. A third participant can watch.
- Send `reset` (or `restart`/`rematch`) to start over. In paired mode only a seat can reset, and only before the first move (which cancels the pairing) or after the result — resetting a finished paired game is a rematch with the seats swapped, so the player who had O opens as X. A participant who disconnects during a paired game must return with the same ID to continue.

The world stores both seat IDs, the cursor and at most 25 placement codes. Restoring a checkpoint replays the legal placements; score, threats and feedback are all derived from that state, so older checkpoints restore unchanged. Records additionally report `score_x`, `score_o`, `anchor_x`, `anchor_o` and the cursor cell. The hotseat sequence `xsxwddxsxwxsxwddx` wins for X across the top row.

## Platforms and manifest

Declared in `app.toml` (`id = "tide-lines"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/tide-lines`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/tide-lines-web.wasm"`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players"]`
- **Host capability subscription (`wants`) & tests:** `game/Game.roc` unconditionally emits `{"v":1,"subscribe":["players"],"requests":[]}` and defines 35 inline `expect` checks, including solo win and loss lines played to completion through the text-command path.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tide-lines/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/stdio/build.sh
```
