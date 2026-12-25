# Morris Mill

Two players share a mill board with nine junctions (`a1`–`c3`). **A** starts. Make a straight line of three stones horizontally, vertically or diagonally. You also win if your rival has no legal slide after placement.

- Move the cursor with **WASD**. Press **X** on a free junction to place a stone. Each side gets three.
- Once all six are down, press **X** to select one of your movable stones. Move the cursor to a linked, empty neighbor and press **X** again. The selected stone appears in lowercase in the text view. Press **Z** to cancel.
- Typed algebraic commands are supported alongside WASD+X: `place a1` (or `a1`) during placement, `move b3 a3` (or `b3 a3`) during sliding, and `undo` to revert the last move (both plies when playing the bot).
- Send `bot` to toggle the deterministic tactical AI opponent for **B**. The bot takes immediate wins, blocks immediate opponent mills, and favors the center hub and mobility.
- Slides follow a single track. Diagonal moves must enter or leave the center. You cannot jump over another stone.

A win on turn 30 counts. Otherwise the match ends in a draw at that limit. Only completed placements and slides count toward it.

Send `reset` for a fresh match. All seeds use the same board. The version 1 save (`M1...`, or `M2...` with the bot enabled) holds the cursor, selection and up to 30 legal turns; `restore` also accepts `HistorySave` JSON saves from `id-midway-kit`. `records` emits `match` `app_result`, `RunGraph` proposals, and `id.backup/v2` manifests.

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
