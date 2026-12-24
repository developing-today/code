# Pebble Sow

Two players share twelve pebbles in six pools. **A** starts on the bottom row and banks on the right. **B** sows along the top toward the left bank. Collect the most pebbles in your bank.

Use **A** and **D** to move left and right on your own row. Press **X** on a nonempty pool. The cursor keeps its column as play changes sides.

Pick up the entire pool and drop one pebble into each successive pool, moving right along the bottom and left along the top. Include your bank, skip your rival's bank and keep going around if needed.

- End in your own bank to play again.
- End in a previously empty pool on your own side to capture the pebbles directly opposite plus the last pebble you dropped. If the opposite pool is empty, there is no capture.
- If either row empties, sweep the remaining pebbles into their own side's bank. This takes priority over an extra turn. The same sweep happens after 48 sows. Equal totals draw.

Both players share the controls without seat reservations or a clock. Send `reset` to play again. Every seed starts with the same distribution. Version `P1` saves in `game/Game.roc` are even-length ASCII strings from 4 to 100 UTF-8 bytes storing the current column and up to 48 sowing choices (malformed or non-canonical snapshots fall back to `init(0)`).

At seed 0 play `xaxdxdxaxxdx` one letter at a time. **A** finishes with a seven-pebble capture and wins 9 to 3 after the sweep.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/pebble-sow` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/pebble-sow-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/pebble-sow/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 11 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
