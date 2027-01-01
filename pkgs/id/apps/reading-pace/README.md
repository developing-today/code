# Reading Pace

Open [Reading Pace](https://id-launchpad.developing-today.workers.dev/try/#reading-pace) or use a line-based host.

Enter `read 320 72 14 30` for a 320-page book with 72 pages finished, 14 days available and a reading speed of 30 pages per hour. Read pages 73 through 90 today. Ten days at 18 pages and four at 17 cover all 248 remaining pages.

Use 1 to 999999 pages, 0 to the book length for pages completed, 1 to 365 available days and 1 to 1000 pages per hour. All four inputs use whole numbers. Longer sessions come first. If the remaining pages outnumber the reading days, each day differs from the next by at most one page. With fewer pages than days, read one page a day and finish early. The app rounds each time estimate up to whole minutes. The overall estimate uses the original page count remaining, so separately rounded session lengths can add up to more.

Run it again with updated pages finished and available days to adjust your plan.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Challenge Mode

Enter `challenge` to start a five-round goal loop. Each round shows a goal (minimum book length, pages finished and pages left, maximum days and pages today, and a session-minute band, so leaving one page or sitting a one-minute session cannot cheese it; the seed shifts the book/today limits, so a memorised plan is not an answer key); meet it with a normal `read <pages> <done> <days> <pace>` plan. A stale pre-challenge plan is hidden until your first attempt of a round. A missed goal gives a `Danger:` warning naming the first limit broken and counts as a miss — three misses in a round lose the campaign (grade F), and `next` or `challenge` then starts a fresh run. Clearing a round scores 100 points less 20 per earlier miss and 15 per hint used that round (minimum 10), so hints are never free even at score 0. `hint` narrows the search (at most two per round) without handing over an exact plan. `next` advances after a cleared round (it will not skip an unfinished round), shows the final S/A/B/C grade after round 5 (S at 450+, A at 400+, B at 300+ of 500), and restarts once the run is won or lost. While a run is live, `challenge`, `reset`, `example` and every workspace command (`preset`, `presets`, `history`, `pin`, `compare`, `undo`/`redo`, `export`) are locked with an explanatory notice — saved plans would be an answer key — and planning again after a clear waits for `next`, so attempts and hints cannot be refunded or probed for free. Outside a run the calculator and workspace behave as before, a fresh plan or `example` after a won/lost run retires the result banner, and `reset` clears the plan while keeping presets, history and seed. Challenge progress is not stored in snapshots, which keep the existing `read ...` format and cannot forge a score.

Commands are case-insensitive (tabs separate words like spaces), so button labels and typed commands match. The view ends with a declared, state-aware button row for hosts that render controls — every advertised button is live in its state:

- Idle or finished: `Buttons: [challenge] [example] [help] [reset]`
- Playing: `Buttons: [hint] [help]` (`Buttons: [help]` once both hints are spent)
- Round cleared: `Buttons: [next] [help]`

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
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:35` returns `wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Build & test:** From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/reading-pace/core/main.roc  # 27 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/reading-pace/program/build.sh   # outputs program/reading-pace.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/reading-pace/web/build.sh       # outputs web/reading-pace-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/reading-pace/stdio/build.sh     # outputs stdio/reading-pace-stdio
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:35`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).

## Manifest Drift Audit

- **Audit Anchor:** `86ef04cf553c` (`origin/main`)
- **Manifest (`app.toml`):** `id = "reading-pace"`, `name = "Reading Pace"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres` = [`calculator`, `everyday-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/reading-pace"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/reading-pace-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (846 lines) exports `program` (`L21`) and `stdio_program` (`L28`), declares `wants = |_model| "{}"` (`L35-36`), and defines 27 inline `expect` assertions (`L499-828`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
