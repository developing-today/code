# Morris Mill

Two players share a mill board with nine junctions. **A** starts. Make a straight line of three stones horizontally, vertically or diagonally. You also win if your rival has no legal slide after placement.

- Move the cursor with **WASD**. Press **X** on a free junction to place a stone. Each side gets three.
- Once all six are down, press **X** to select one of your movable stones. Move the cursor to a linked, empty neighbor and press **X** again. The selected stone appears in lowercase in the text view. Press **Z** to cancel.
- Slides follow a single track. Diagonal moves must enter or leave the center. You cannot jump over another stone.

A win on turn 30 counts. Otherwise the match ends in a draw at that limit. Only completed placements and slides count toward it.

Both players use the same controls. There are no reserved seats or clock. Send `reset` for a fresh match. All seeds use the same board. The version 1 save holds the cursor, selection and up to 30 legal turns.

At seed 0 play `xsxwdxssdxwxsaaxwddxwx` one letter at a time. **A** slides the right-hand stone up to complete the top row on turn seven.

## Hosts and checks

Supports the eight platforms declared in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/morris-mill-web.wasm"`, `purity = "pure"`, and `permissions = []`.

From `pkgs/id/apps/morris-mill` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
