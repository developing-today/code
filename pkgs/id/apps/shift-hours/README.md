# Shift Hours

Open [Shift Hours](https://id-launchpad.developing-today.workers.dev/try/#shift-hours) or enter `shift 22:30 06:15 30 4` in a line-based host. Each of these four overnight shifts includes a 30-minute unpaid break. The result is 7 hours 15 minutes per shift and 29 hours total.

Use 24-hour start and end times in HH:MM form. An earlier end falls on the next day. Equal times are ambiguous and the app refuses them. Breaks are whole minutes from 0 to 1439 and must be shorter than the shift. Enter 1 to 31 identical shifts.

The calculation uses whole wall-clock minutes. It sums those minutes before rounding each displayed decimal to the nearest hundredth of an hour. Clocks changing, pay rules and overtime are outside its scope.

Declared in `app.toml` (`id = "shift-hours"`, `name = "Shift Hours"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/shift-hours`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shift-hours-web.wasm"`, `purity = "pure"`, `permissions = []`), all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) use the same Roc logic (`wants = |_model| "{}"` at `core/App.roc:37`, 39 inline `expect` tests in `core/App.roc`; checked-in build scripts `program/build.sh`, `web/build.sh`, and `stdio/build.sh`). `example` loads the overnight example. `reset` clears it. A snapshot is the last valid command in normalized form, plus a `game ...` suffix while a challenge campaign is running or finished; legacy snapshots restore unchanged. The app uses no network services or device clock.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Challenge

`play` (or `challenge`) starts an 8-job arcade campaign built from the calculator's own maths: paid minutes per shift, total paid minutes, total decimal hundredths (asked as hours ×100, rounded), and shifts needed to reach a paid-minutes goal, escalating through overnight shifts. Answers are exact integers only — too low or too high both miss.

- `answer <n>`, a bare number, or `+` / `-` to set your pick then `answer` to commit it.
- Scoring: each job awards 50 + 25×job + 25×unused tries + 10×streak − 15×hints; a miss costs 10 points. A perfect run scores 1980.
- 3 tries per job, 3 lives per campaign: running out of tries costs a life and retries the job; running out of lives ends the campaign. Clearing all 8 jobs wins. `DANGER` warnings flag the last try and the last life.
- `hint` gives up to 3 staged hints per job (each −15 off that job's award), `undo` takes back one game move, `next` starts a fresh campaign after a win or retries after a loss, and `quit` leaves the game. The button row `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` (and the Panel actions) drive the same commands.
- The calculator and workspace are paused mid-job; using the calculator after a win or loss clears the campaign. `undo` is the game's one-move undo only while a campaign move exists — otherwise it is the workspace undo. Campaign state rides in the snapshot's `game ...` suffix, so host saves restore mid-game and legacy snapshots stay byte-identical.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "shift-hours"`, `name = "Shift Hours"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/shift-hours"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shift-hours-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:37` declares `wants = |_model| "{}"`; 39 inline `expect` checks in `core/App.roc`)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/shift-hours/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shift-hours/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shift-hours/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/shift-hours/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shift-hours/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shift-hours/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shift-hours/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app shift-hours
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:12-22`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:12-22`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:24-33`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) lines 36–37
  implement `wants = |_model| "{}"` (no host subscriptions or requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml).

## Manifest Drift Audit

- **Audit Anchor:** `83413049c149` (`origin/main`)
- **Manifest (`app.toml`):** `id = "shift-hours"`, `name = "Shift Hours"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres` = [`calculator`, `everyday-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/shift-hours"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shift-hours-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (988 lines) exports `program` (`Panel.keep_status` at `L22`) and `stdio_program` (`L29`), defines `wants = |_model| "{}"` (`L36-37`), and contains 39 inline `expect` assertions (`L762-988`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
