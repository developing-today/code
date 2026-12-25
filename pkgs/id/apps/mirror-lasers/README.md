# Mirror Lasers

Twelve 5×5 puzzles introduce mirrors, splitters and two or three crystals.
Every stage starts with at least one unlit crystal. Light all of them in
as few rotations as you can. A splitter passes light straight through and
sends a second ray to its left or right.

Tap a mirror or splitter, or use the arrows and Enter. Hint highlights one
turn on a shortest path from the current board. Use Previous, Restart and
Next to move through the stages. Text clients accept `rotate:<cell>` with
a row-major cell index from 0 to 24, `previous`, `reset` and `next`.

The seed chooses the initial stage. Each stage starts from a known light
path with selected optics turned away. The guest traces branches in fixed
order and bounds loops using visited cells and directions.

`snapshot()` stores the version, seed, tick, and complete tile grid as canonical
JSON. Restore validates the grid and recomputes beams, so replay and save/restore
do not depend on wall-clock state or host randomness.

## Build and test

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mirror-lasers/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-lasers/stdio/build.sh
```

All rules and records live in `game/Game.roc`; the world, web, and stdio files
are thin adapters over the same deterministic program.

## Platforms & Capabilities

Declared in `app.toml` and `game/Game.roc`:

- **Identity & genres:** `id = "mirror-lasers"`, `name = "Mirror Lasers"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/mirror-lasers"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/mirror-lasers-web.wasm`
- **Capabilities & tests:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` and 15 inline `expect` checks in `game/Game.roc`)
