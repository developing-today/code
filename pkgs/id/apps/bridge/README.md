# Bridge (bridge)

Bridge uses a deterministic 52-card deal for four seats. The seed and hand number determine the same shuffled deck on every platform. Before dummy is exposed, a seat sees its own hand and only counts for the others; public records contain no unplayed card faces. Played cards and the public deck commitment are recorded.

Commands: `as n|e|s|w|spectator`, `bid <1C..7NT|pass|double|redouble>`, `play <card>`, `new <seed>`, `help`, and `quit`.

The acceptance test uses a permutation oracle: all 52 cards occur exactly once, each hand contains 13, and neighboring seat projections do not reveal one another's hand. The auction rotates from the dealer (north on the first hand), rejects out-of-turn and non-increasing bids, enforces opposing-partnership doubles and same-partnership redoubles, and closes after three passes following a contract or four opening passes. Auction calls are public in the view/record and survive snapshot restore.

After a contract closes, the opening leader is left of declarer (the first bidder in the final strain from declarer's partnership). Legal card plays enforce turn order and follow-suit when possible; declarer plays dummy's cards after the opening lead. Dummy's hand stays hidden until that lead, then is visible to every viewer. Trick winners follow trump/no-trump rules and lead the next trick; records publish played cards and per-seat trick counts, and snapshots replay legal plays. After all 52 cards have been played, the public view and record reveal the shuffled deck and report whether it matches the deal-time SHA-256 commitment. Contract scoring remains a future slice.

## Platforms & Contract

- **Supported platforms (`app.toml`):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface:** `mode = "adapter"`, `route = "/bridge"`, `wasm_bundle = "web/bridge-web.wasm"`
- **Surface & I/O:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_m| "{}"` in `core/App.roc`)

## Hosts and Checks

Run these commands in the pinned ID build environment on a Fleet runner from this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
