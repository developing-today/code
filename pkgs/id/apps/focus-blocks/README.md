# Focus Blocks

Open [Focus Blocks](https://id-launchpad.developing-today.workers.dev/try/#focus-blocks) or use a line-based host.

Enter `focus 09:00 25 5 4` to start at 9 AM and work four 25-minute blocks. With a five-minute break between blocks, you finish at 10:55. The last block ends the schedule. The app lists each start and stop, the total work minutes and the total rest minutes.

Use a 24-hour HH:MM start, 1 to 180 whole work minutes, 0 to 120 whole rest minutes and 1 to 12 blocks. Set rest to zero for back-to-back sessions. For an overnight plan, `focus 23:50 10 5 2` ends at 00:15 the following day. Day offsets count from the starting date. The app does no clock adjustment for daylight saving changes and sets no alarms.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "focus-blocks"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/focus-blocks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/focus-blocks-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/focus-blocks/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 13 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/focus-blocks.wasm
bash web/build.sh       # outputs web/focus-blocks-web.wasm
bash stdio/build.sh     # outputs stdio/focus-blocks-stdio
```
