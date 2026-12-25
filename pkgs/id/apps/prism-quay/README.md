# Prism Quay

Reopen a lighthouse chain by steering the beam from **>** to **O**. The four harbors introduce corners, longer routes, beams crossing through each other and tide cables. On the final board, turning a mirror rotates every mirror in its row.

Use **w a s d** to move the brackets and **x** to turn the selected mirror. Follow the stars. A plus marks two passes through the same tile. The next board loads when the lamp lights. Try to finish all four in 16 flips. There is no time limit.

The first route is `x w w x`, one key per event. Use `reset` to start the campaign over. Saves encode a `v: 1` JSON object (`stage`, `x`, `y`, `bits`, `flips`) capped at 96 UTF-8 bytes in `game/Game.roc`; the game reconstructs the beam on restore, reuses it while you move the cursor, and falls back to `init(0)` on oversized or malformed snapshots.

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
roc test game/main.roc        # 14 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
