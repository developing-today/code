# Morris Mill

Two players share a mill board with nine junctions (`a1`–`c3`). **A** starts. Make a straight line of three stones horizontally, vertically or diagonally. You also win if your rival has no legal slide after placement.

- Move the cursor with **WASD** (arrow keys, `^v<>`, and `up`/`down`/`left`/`right` work too; input is case-insensitive). Press **X** on a free junction to place a stone. Each side gets three.
- Once all six are down, press **X** to select one of your movable stones. Move the cursor to a linked, empty neighbor and press **X** again. The selected stone appears in lowercase in the text view. Press **Z** to cancel.
- Typed algebraic commands are supported alongside WASD+X: `place a1` (or `a1`) during placement, `move b3 a3` (or `b3 a3`) during sliding, and `undo` to revert the last move (both plies when playing the bot; undo also refunds any hints bought since, since state replays from move codes).
- Send `bot` to toggle the deterministic tactical AI opponent for **B**. The bot takes immediate wins, blocks immediate opponent mills, and favors the center hub and mobility.
- Slides follow a single track. Diagonal moves must enter or leave the center. You cannot jump over another stone.

The view footer is a button row — `[Hint] [Undo] [Bot] [Next] [Reset]` — and each label typed as-is (brackets included) runs that command.

## Score, hints, danger, rematch

The live score is per side, shown in the view and in `records` (`score_a`, `score_b`, `hints_used`): **100** per stone, **5** per mobility link (empty linked neighbors of your stones), **60** for a mill threat (a winning move on your next turn), **500** for the win, **50** each for a draw, minus **25** per hint that side has bought.

Send `hint` to buy the bot scorer's best move for the side to move. The view names it (`Hint: place b2`, `Hint: move b3 a3`), the cursor moves onto it — holding the stone to slide, when sliding — so **X** plays it. The 25 points are charged to the side that asked, recorded as a `hint A` / `hint B` entry on the history tape so the cost survives saves.

When your rival can complete a mill (or block you out) on their next turn, the view warns `Danger: B can win next - block the mill!` for the side to move.

Send `next` after a win or draw for a rematch: a fresh board with the bot setting preserved (the bot stays on **B** and **A** moves first). Before the match ends, `next` only shows a notice. Send `reset` for a fresh match with the bot cleared. All seeds use the same board.

A win on turn 30 counts. Otherwise the match ends in a draw at that limit. Only completed placements and slides count toward it.

The save holds the cursor, selection and up to 30 legal turns. Hint-free games keep the original version 1 form byte for byte (`M1...`, or `M2...` with the bot enabled) and old saves restore unchanged; once a hint is bought the prefix becomes `M3...` / `M4...` and the header also carries each side's hint count and whether the hint line is showing. `restore` also accepts `HistorySave` JSON saves from `id-midway-kit`, whose tape replays `hint A` / `hint B` and early-`next` entries without moving. `records` emits `match` `app_result`, `RunGraph` proposals, and `id.backup/v2` manifests.

At seed 0 play `xsxwdxssdxwxsaaxwddxwx` one letter at a time. **A** slides the right-hand stone up to complete the top row on turn seven.

## Hosts and checks

Supports the eight platforms declared in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/morris-mill-web.wasm"`, `purity = "pure"`, and `permissions = []`.

From `pkgs/id/apps/morris-mill` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
