# Prism Quay

Reopen a lighthouse chain by steering the beam from **>** to the **O** lamp and lighting all four harbors. The boards introduce corners, longer routes, beams crossing through each other and tide cables. On the final board, turning a mirror rotates every mirror in its row.

Each harbor has a **fog budget** of flips (6 / 8 / 12 / 10; par is 2 / 3 / 6 / 5, 16 total). The view counts the fog down and warns `DANGER` at two flips left; spending the last flip without lighting the lamp loses the harbor to the fog. Score is 250 per lamp plus a speed bonus for finishing under 20 flips, minus 25 per hint level bought. Finishing all four earns a rating (S/A/B/C by total flips).

Use **w a s d** (or `up`/`left`/`down`/`right`) to move the brackets and **x** (or `flip`) to turn the selected mirror. Follow the stars; a plus marks two passes through the same tile. The next board loads when the lamp lights. Invalid moves, empty tiles and unknown commands are answered in the view instead of ignored. The declared button row — `Buttons: [w] [a] [s] [d] [x] [hint] [retry] [next] [reset]` — is the same command set in the text box and the Quake terminal.

- `hint` reveals a deeper hint for the current harbor (concept, first move, full route), 25 score per new level.
- `retry` resets the current harbor and refills the fog budget, but keeps the flip count and paid hints as the penalty.
- `next` starts a new campaign after a win, retries the harbor after a fog loss, and is refused mid-harbor.
- `reset` (or `restart`) starts the campaign over.

The first route is `x w w x`, one key per event. Saves encode a `v: 2` JSON object (`stage`, `x`, `y`, `bits`, `flips`, `base`, `note`, `hints`, `level`) capped at 160 UTF-8 bytes in `game/Game.roc`; legacy `v: 1` saves still restore with a refilled fog budget and no hints paid. The game reconstructs the beam on restore, reuses it while you move the cursor, and falls back to `init(0)` on oversized or malformed snapshots.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/prism-quay` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/prism-quay-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/prism-quay/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 36 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
