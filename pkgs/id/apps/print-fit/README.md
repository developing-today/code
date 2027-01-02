# Print Fit

Open [Print Fit](https://id-launchpad.developing-today.workers.dev/try/#print-fit) or use a line-based host.

Enter `print 3600 2400 10 8` for a 3600 by 2400 pixel picture on a printable area 10 inches wide and 8 inches tall. The whole photo fits at 10 by 6.67 inches. Filling the paper trims 16.67% of the width and leaves 300 pixels per inch.

Use the image width and height in whole pixels from 1 to 999999, then the printable width and height in inches from 0.01 to 9999.99. Enter dimensions after margins with the page already oriented for printing. Swap the final two numbers to compare a rotated page. This planner reads dimensions only. It never opens or uploads your image.

Both layouts preserve the original aspect ratio. Crop percentages express the total removed from the named dimension across both edges. Size and loss estimates round to hundredths. Density rounds down to whole pixels per inch. All comparisons use exact input ratios before rounding.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it — `reset` asks for a confirming second `reset` before it wipes the calculation, workspace and any game, and any other command cancels. Command words are case-insensitive (`Challenge`, `HINT`, `Print ...` all work; preset names keep their case), and every rejected command explains what was wrong. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Challenge mode

Type `challenge` for six escalating rounds of print math: fit resolution, fitted height, crop loss, fill resolution, pixels needed for a target ppi, and a hard fill resolution. The view declares a state-aware `Buttons:` row of exact commands the parser accepts — while a round is unanswered it offers three `answer <n>` buttons (so the game is playable button-only), plus `hint` while a hint is still buyable, `help` and `reset`; after answering it offers `next`. You can also answer with a whole number (`answer 360` or just `360`); fitted heights and crop losses are answered in hundredths (6.67 in = `667`, 16.67% = `1667`). Correct answers earn 100–350 points (more on later runs) plus a streak bonus; wrong answers cost 50 points and one of three lives, with a DANGER warning on the last life. `hint` gives the formula and a range and costs 30 points from the round's award (or adds 30 to the wrong-answer penalty), so it is never free at a low score. `next` advances after answering, and after game over it starts a harder run with different numbers; typing `challenge` mid-game asks for confirmation before abandoning the run for the next one, and the host seed offsets the starting run, so there is no single memorisable order. Four or more wins is a win, graded S/A/B/C/D/F. While a round is unanswered the calculator and workspace are locked and any loaded calculation is hidden, so the sample or a preset cannot leak the answer; they unlock once the round is answered, and snapshots preserve a game in progress (forged snapshots that describe unreachable scores, lives or wins are rejected).

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Platforms and build

`app.toml` (`id = "print-fit"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/print-fit`) declares all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/print-fit-web.wasm"`, `purity = "pure"`, and `permissions = []` (`core/App.roc:34-35` implements `wants = |_model| "{}"` — see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — and defines 32 inline `expect` checks).

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:20`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:20`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:27`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity (`app.toml` vs `core/App.roc`)**: conforms to
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md);
  `app.toml` declares `purity = "pure"` and `permissions = []`, matching
  `wants = |_model| "{}"` at `core/App.roc:34-35` (32 inline `expect` checks total).

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "print-fit"`, `name = "Print Fit"`, `version = "0.1.0"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/print-fit-web.wasm"`, `purity = "pure"`, `permissions = []`), `core/App.roc` (`program` at `L10-20`, `stdio_program` at `L22-27`, `wants = |_model| "{}"` at `L34-35`, `layout` at `L59-60`, `records` at `L65-66`, `snapshot` at `L351-352`, `restore` at `L373-374`, and 32 inline `expect` checks), and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts:

| Manifest Field                              | Declared Value                                     | Source / Build Verification                                                                                    | Status  |
| :------------------------------------------ | :------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"print-fit"` / `"Print Fit"` / `"0.1.0"`          | Matches `app_id = "print-fit"` (`core/App.roc:157`) and README title                                           | Aligned |
| `[app].primary_genre` / `genres`            | `"calculator"` / `["calculator", "everyday-tool"]` | Matches calculator/print-layout scope in `core/App.roc`                                                        | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                       | `program/main.roc:2,10` binds `roc-world` platform to `App.program` (`core/App.roc:20`)                        | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/print-fit"`         | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                              | Aligned |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)             | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:27`) all present | Aligned |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                              | `layout` (`core/App.roc:60`) renders semantic UI; line commands accepted across all hosts                      | Aligned |
| `[platforms].wasm_bundle`                   | `"web/print-fit-web.wasm"`                         | Matches `--output=print-fit-web.wasm` in `web/build.sh:16`                                                     | Aligned |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                    | Matches `wants = \|_model\| "{}"` (`core/App.roc:34-35`); 32 inline `expect` checks                            | Aligned |
