# Reading Pace

Open [Reading Pace](https://id-launchpad.developing-today.workers.dev/try/#reading-pace) or use a line-based host.

Enter `read 320 72 14 30` for a 320-page book with 72 pages finished, 14 days available and a reading speed of 30 pages per hour. Read pages 73 through 90 today. Ten days at 18 pages and four at 17 cover all 248 remaining pages.

Use 1 to 999999 pages, 0 to the book length for pages completed, 1 to 365 available days and 1 to 1000 pages per hour. All four inputs use whole numbers. Longer sessions come first. If the remaining pages outnumber the reading days, each day differs from the next by at most one page. With fewer pages than days, read one page a day and finish early. The app rounds each time estimate up to whole minutes. The overall estimate uses the original page count remaining, so separately rounded session lengths can add up to more.

Run it again with updated pages finished and available days to adjust your plan.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms & build

Declared in `app.toml` (`id = "reading-pace"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/reading-pace"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/reading-pace-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/reading-pace/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 13 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/reading-pace.wasm
bash web/build.sh       # outputs web/reading-pace-web.wasm
bash stdio/build.sh     # outputs stdio/reading-pace-stdio
```
