# Reading Pace

Open [Reading Pace](https://id-launchpad.developing-today.workers.dev/try/#reading-pace) or use a line-based host.

Enter `read 320 72 14 30` for a 320-page book with 72 pages finished, 14 days available and a reading speed of 30 pages per hour. Read pages 73 through 90 today. Ten days at 18 pages and four at 17 cover all 248 remaining pages.

Use 1 to 999999 pages, 0 to the book length for pages completed, 1 to 365 available days and 1 to 1000 pages per hour. All four inputs use whole numbers. Longer sessions come first. If the remaining pages outnumber the reading days, each day differs from the next by at most one page. With fewer pages than days, read one page a day and finish early. The app rounds each time estimate up to whole minutes. The overall estimate uses the original page count remaining, so separately rounded session lengths can add up to more.

Run it again with updated pages finished and available days to adjust your plan.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Challenge Mode

Enter `challenge` to start a five-round goal loop. Each round shows a goal (minimum book length and pages finished, plus maximum days, pages today, and session minutes); meet it with a normal `read <pages> <done> <days> <pace>` plan. A missed goal gives a `Danger:` warning naming the first limit broken and counts as an attempt. Clearing a round scores up to 100 points (less 10 per earlier attempt in that round, minimum 50); the live score is shown above the plan. `hint` shows a known-good plan for the current round for 10 points. `next` advances after a cleared round (it will not skip an unfinished round), shows the final S/A/B/C grade after round 5 (S at 450+, A at 400+, B at 300+ of 500), and restarts the challenge once finished. `challenge` restarts at round 1 at any time, and `reset` clears everything. Challenge progress is not stored in snapshots, which keep the existing `read ...` format.

The view ends with a button row for hosts that render declared controls:

`[Challenge] [Hint] [Next] [Help] [Reset]`

Text input (`read ...` and all workspace commands) works as before alongside the buttons.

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
roc test core/main.roc  # 16 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/reading-pace.wasm
bash web/build.sh       # outputs web/reading-pace-web.wasm
bash stdio/build.sh     # outputs stdio/reading-pace-stdio
```
