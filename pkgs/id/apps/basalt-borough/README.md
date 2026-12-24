# Basalt Borough

Lead an expedition through twelve districts and endless seeded caverns. Mine basalt, build stairs, and light beacons on a route to the deep chamber.

## Manifest Summary (`app.toml`)

- **App ID**: `basalt-borough` (`0.2.0`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/basalt-borough"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface**: `text` (`line_mode = true`)
- **Wasm Bundle**: `web/basalt-borough-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`; 37 inline `expect` checks)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure 12-district (+ endless seeded mode past Stage 12) expedition puzzle core implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (`v2` anti-tamper snapshots with legacy `v1` restore support, `id.run/v1`, `RunGraph`, and `SimSnapshot`).
- `program/main.roc` (`program/build.sh`): Thin `roc-world` entry point exporting `Game.program`.
- `stdio/main.roc` (`stdio/build.sh`): Thin `roc-stdio` line-mode entry point.
- `web/main.roc` (`web/build.sh`): Thin `roc-web-wasm` entry point.

## Commands

- **Core game commands** (`game/Game.roc`): `left`, `right`, `up`, `down`, `mine`, `light`, `stair`, `step`, `descend`, `retry`, `undo`, `endless`
- **Stdio wrapper commands** (`stdio/main.roc`): `records` / `state`, `snapshot`, `reset`, `quit` / `exit`

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
# Run the 37 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
