# Quiet March

Two caravans race for one bridge with sealed plans, for two players at one screen. A road of seven cells runs between them, and cell `3` is the bridge.

Each round both caravans seal a plan of two destination cells and a bid from their purse, which starts at 10. Caravan A types its plan first, and the view hides it until caravan B has sealed theirs. Then both plans resolve at once:

- A caravan whose plan touches the bridge claims it. When both do, the higher bid wins it, and an equal bid leaves it empty.
- Every bid is spent, won or lost, so the purse shrinks through the game.
- Holding the bridge scores a point. The first caravan to 3 points wins. After 7 rounds the higher score wins, or the game is drawn.

Type a plan as three numbers, two cells from `0` to `6` and a bid, such as `2 3 4`. Plans with a cell off the road or a bid above the purse are refused, and `reset` starts again. Snapshots replay the sealed plans, so a half-sealed round restores too.

The game runs on `roc-world`, in the browser (`roc-web-wasm`) and in the terminal (`roc-stdio`, where `records` prints the state). Run the rules oracles and the browser check with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/quiet-march/game/main.roc
node pkgs/id/apps/quiet-march/test-web.mjs   # after bash pkgs/id/apps/quiet-march/web/build.sh
```

Manifest metadata (`app.toml`): `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/quiet-march/app.toml` (`id = "quiet-march"`, `version = "0.1.0"`, `route = "/quiet-march"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/quiet-march-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants = |_m| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (10 `expect` checks via `roc test pkgs/id/apps/quiet-march/game/main.roc`)
