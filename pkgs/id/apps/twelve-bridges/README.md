# Twelve Bridges

A crossing duel. Play hotseat (both players share one screen) or press **C** / type `cpu` for solo play against the CPU, which plays B and replies inside your keypress.

Nine islands sit in a three by three grid, joined by twelve bridges painted red (`r`), gold (`g`) or teal (`t`). Player A starts top left and player B bottom right.

- Each turn the mover draws a colour card from a shared, seeded deck of twelve.
- The mover must cross a bridge of the drawn colour when one leads from their island. With none, any bridge will do.
- Nobody may cross onto the rival's island.
- The crossed bridge burns behind the mover.

Before each draw the mover is checked. A player with no bridge left to cross is trapped and loses at once, before the next card is drawn. Every crossing burns a bridge, so a game lasts at most twelve crossings.

A/D or arrow keys (or the `[<]` `[>]` buttons) pick among the bridges that may be crossed, shown in brackets, and X / `[Cross X]` crosses it. Crossing the drawn colour scores 100, a wild crossing 50, and trapping your rival adds a 300 win bonus; the live score is in the view and records. After a win, **N** / `[Next N]` deals the next seed and `reset` replays this one. Saves use `TB2` (seed, cursor, CPU flag, one letter per crossed bridge; legacy `TB1` hotseat saves still restore) and restore replays and checks every crossing.

## Manifest, capabilities, and protocol

Declared in `app.toml` (`id = "twelve-bridges"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`) and implemented in `game/Game.roc` (28 inline `expect` checks):

- **Web route:** `/twelve-bridges` (`[interfaces.web]` `mode = "adapter"`, `wasm_bundle = "web/twelve-bridges-web.wasm"`).
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`).
- **Purity & capabilities:** `purity = "pure"`, `permissions = []`; `wants` always returns `{"v":1,"subscribe":[],"requests":[]}`.
- **Additional commands:** `reset` restarts the current seed; host events (`pid == 0`) are ignored. In `stdio` mode (`stdio/main.roc`), entering `records` prints the JSON records snapshot until the next input.
- **Records & snapshots:** `records` emits `turns`, `draws`, `bridges`, and `app_result` (`app_id: "twelve-bridges"`, `result_kind: "match"`, `players: ["A", "B"]`, `outcome`, `summary`). Snapshots use the `TB2<seed+10><cursor><cpu><tape>` format (one bridge letter `a`–`l` per crossing; legacy `TB1` accepted) and fall back to `init(0)` on any illegal or tampered tape.

## Build and test

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
