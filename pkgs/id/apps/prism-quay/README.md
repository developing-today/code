# Prism Quay

Reopen a lighthouse chain by steering the beam from **>** to the **O** lamp and lighting all four harbors. The boards introduce corners, longer routes, beams crossing through each other and tide cables. On the final board, turning a mirror rotates every mirror in its row.

Each harbor has a **fog budget** of flips (6 / 8 / 12 / 10; par is 2 / 3 / 6 / 5, 16 total). The view counts the fog down and warns `DANGER` at two flips left; spending the last flip without lighting the lamp loses the harbor to the fog. Score is 250 per lamp plus a speed bonus for finishing under 20 flips, minus 25 per hint level bought and 10 per flip past 20, so retry loops keep costing score. Finishing all four earns a rating by total flips: S at par (16, the fewest possible), A to 20, B to 28, then C.

Use **w a s d** (or `up`/`left`/`down`/`right`, `arrowup` and friends, or `north`/`west`/`south`/`east`) to move the brackets and **x** (or `flip`/`turn`/`toggle`) to turn the selected mirror. Commands are case-insensitive and ignore surrounding brackets and padding, so `[X]`, ` FLIP ` and `ArrowUp` drive the same orders as the buttons; `help` (or `?`) lists them in the view. Follow the stars; a plus marks two passes through the same tile. The next board loads when the lamp lights. Invalid moves, empty tiles and unknown commands are answered in the view instead of ignored. The declared button row — `Buttons: [w] [a] [s] [d] [x] [hint] [retry] [next] [reset]` — is the same command set in the text box and the Quake terminal.

- `hint` (or `clue`) reveals a deeper hint for the current harbor (concept, first move, full route), 25 score per new level; asking past the deepest hint is free.
- `retry` resets the current harbor and refills the fog budget, but keeps the flip count and paid hints as the penalty — and keeps the hint depth already bought, so it is never paid for twice.
- `next` starts a new campaign after a win, retries the harbor after a fog loss, and is refused mid-harbor.
- `reset` (or `restart`) starts the campaign over.

The first route is `x w w x`, one key per event. Saves encode a `v: 2` JSON object (`stage`, `x`, `y`, `bits`, `flips`, `base`, `note`, `hints`, `level`) capped at 160 UTF-8 bytes in `game/Game.roc`; legacy `v: 1` saves still restore with no hints paid and the fog attempt reconstructed from the saved orientations. The game reconstructs the beam on restore, reuses it while you move the cursor, and falls back to `init(0)` on oversized or malformed snapshots. Restore also rejects states no play can reach — a harbor entered before par through the previous lamps, orientations costing more flips (or the wrong flip parity) than the attempt claims, unpaid hint depth, or a win/fog note that disagrees with the board — so a hand-written snapshot cannot skip harbors or claim an instant win.

## Platforms and capabilities

Declared in `app.toml`:

- App & program: `id = "prism-quay"`, `name = "Prism Quay"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`
- Route: `/prism-quay` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/prism-quay-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/prism-quay/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 56 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
