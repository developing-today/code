# Quiet March

Two caravans race for one bridge with sealed plans, for two players at one screen — or solo against a CPU caravan. A road of seven cells runs between them, and cell `3` is the bridge.

**Goal:** first to 3 bridges wins. After 7 rounds the higher score wins, or the game is drawn.

Each round both caravans seal a plan of two destination cells and a bid from their purse, which starts at 10. Caravan A types its plan first, and the view hides it until caravan B has sealed theirs. Then both plans resolve at once:

- A caravan whose plan touches the bridge claims it. When both do, the higher bid wins it, and an equal bid leaves it empty — beat the rival bid, do not match it.
- Every bid is spent, won or lost, so the purse shrinks through the game.
- **Forage:** each distinct non-bridge cell in your plan that the rival did not also visit refunds 1 coin (never above your starting purse). So `3 3` is a pure bridge grab, while `2 3` hedges with forage, and `0 6 0` is a coin-saving bluff.
- Arcade points are 100 per bridge + 10 per forage + 5 per coin left, and a finished march is graded S/A/B/C on margin and purse left.

## Controls

The view declares the button row, and every label parses verbatim as a command — bracketed or not, in any case — through the same path as typed text:

```
Buttons: [Safe] [Bold] [Bluff] [All-in] [Cpu] [Hint] [Help] [Retry] [Next]
```

- `[Safe]` / `safe` — bridge + forage cell, bid 1. `[Bold]` / `bold` — bid 3. `[Bluff]` / `bluff` — `0 6 0`, saves coins. `[All-in]` / `all-in` / `all in` / `allin` — whole purse.
- A typed plan is three numbers, two cells from `0` to `6` and a bid, such as `2 3 4` (commas and a leading `plan`/`seal` also parse). Plans with a cell off the road or a bid above the purse are refused with an explanation, never silently.
- `[Cpu]` / `cpu` / `solo` before the first plan makes caravan B a deterministic CPU rival (escalating bids, match-point surges, save/bluff rounds while ahead); `versus` / `2p` switches back to two players. Mode locks once the march starts.
- `[Hint]` / `hint` suggests a plan for the caravan to seal (it never reveals A's sealed plan). `[Help]` / `help` toggles the rules in the view.
- `[Retry]` / `retry` / `reset` restarts the same level, keeping cpu/versus mode. `[Next]` / `next` after a finished march starts the next level: the CPU purse grows by 2 and its bids grow by 1 per level, and wins are tallied.
- Match point, the final round, and a nearly empty purse are called out as danger notices in the view.

Snapshots (`QM1:` versus, `QM2:` cpu) replay the sealed plans and control tokens, so a half-sealed round, help/hint state, and level progression all restore exactly; legacy snapshots still restore.

The game runs on `roc-world`, in the browser (`roc-web-wasm`) and in the terminal (`roc-stdio`, where `records` prints the state). Run the rules oracles and the browser check with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/quiet-march/game/main.roc
node pkgs/id/apps/quiet-march/test-web.mjs   # after bash pkgs/id/apps/quiet-march/web/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/quiet-march/app.toml` (`id = "quiet-march"`, `name = "Quiet March"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at `route = "/quiet-march"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/quiet-march-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants = |_m| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (17 `expect` checks via `roc test pkgs/id/apps/quiet-march/game/main.roc`)
