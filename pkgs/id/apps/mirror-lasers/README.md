# Mirror Lasers

A deterministic optics puzzle on a 5×5 grid. Use `rotate:<cell>` with a
row-major cell index (0–24) to rotate a mirror or splitter. The seed selects a
repeatable starting orientation. The beam is traced in fixed grid order; a
visited `(cell, direction)` pair ends a loop, and a fixed state budget bounds
each trace. The initial seed-zero board lights the lower crystal; rotating cell
2 routes the main beam to the upper crystal as well.

`snapshot()` stores the version, seed, tick, and complete tile grid as canonical
JSON. Restore validates the grid and recomputes beams, so replay and save/restore
do not depend on wall-clock state or host randomness.

## Build and test

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mirror-lasers/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/stdio/build.sh
```

All rules and records live in `game/Game.roc`; the world, web, and stdio files
are thin adapters over the same deterministic program.

## Platforms & Capabilities

Declared in `app.toml` and `game/Game.roc`:

- **Route:** `/mirror-lasers`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/mirror-lasers-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`)
