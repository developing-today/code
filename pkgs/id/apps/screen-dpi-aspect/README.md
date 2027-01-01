# Screen DPI and Aspect Ratio

Enter `screen 1280 720 15.60 50` for a 15.60-inch display at 50% resolution scale. This gives 94.1 PPI, a 16:9 aspect ratio, a 13.60 × 7.65 inch display, and an equivalent 640 × 360 scaled grid (47.1 PPI on the same panel). The example is deliberately not any challenge round's setup. Use the visible panel diagonal, not the outside bezel.

Width and height are whole pixels from 1 to 16384; diagonal is 0.01 to 1000.00 inches; the optional scale defaults to 100 and accepts whole percentages from 1 to 400. Scaled dimensions round to the nearest pixel, with a minimum of one. Density and physical dimensions are rounded only at display precision using integer comparisons. Non-square pixels and bezel dimensions are not modeled.

Use `example` to fill the sample, `help` for commands or `reset` to clear.

Saves store the last valid measurement, and invalid input retains it. The web, terminal and world adapters use the same pure state and never read or upload anything.

## Challenge mode

Type `challenge` (or press `[Challenge]`; commands are case-insensitive and work identically from the buttons, text box, and Quake terminal) for six exact-answer rounds computed by the calculator's own density/dimension/scale maths: PPI ×10, scaled width, physical size in hundredths of an inch, and scaled PPI ×10. The seed rotates the round order, and every attempt after the first (and every banked set past the first) shifts the panel parameters, so a memorised answer tape stops working; attempt 0 and banked set 1 keep the original questions. Answer with `answer N` (or a bare number); only the exact value counts. Each round allows 3 tries, scoring 100/60/30 by try plus a streak bonus of 10 per prior consecutive win; a wrong answer costs a try and the streak, with WARNING feedback, a DANGER line on the last try, and a DANGER line once the goal is unreachable. `hint` gives a method-only clue (no near-exact numbers) for 15 points, once per round, and only when the points are in hand — it is never free, cannot be refunded by undo, and caps the grade at B. `next` advances after a round is decided (it cannot skip a live round, is an ERROR when idle, and `challenge` cannot restart a live set to erase losses). Reaching the 400-point goal after six rounds is a WIN (otherwise a LOSE), graded S/A/B/C/D/F against the goal; a perfect run scores 750. Pressing `next` after a WIN banks the score into a harder set of six rounds (goal 1100, hints −30, streak carried over — win escalates); after a LOSE it eases into a fresh set at the base goal with shifted questions instead of banking a losing score into an unreachable goal. `challenge` after the finish replays with shifted questions. Abandoning a live set with `quit` or `reset` is a forfeit: 25 debt plus any hint costs re-billed, capped at 300, repaid out of future winnings before the score rises; debt and attempt survive quit, reset and restore, and reset never clears the seed/attempt/debt lineage (a pristine idle reset is still the empty snapshot). Invalid, mistimed, unknown, extra-word, empty, multiline and over-long input is an `ERROR` and never costs a try, point or round or changes any state.

The view always shows SCORE, GOAL, DANGER and GRADE lines plus a state-aware `Buttons:` row declaring only actions valid right now (for example `Buttons: [Challenge] [Example] [Help] [Reset]` when idle, `Buttons: [Hint] [Quit] [Help] [Reset]` only when a hint is actually affordable and unused, `Buttons: [Next] [Quit] [Help] [Reset]` between rounds, `Buttons: [Next] [Challenge] [Example] [Help] [Reset]` after the finish); every declared label typed verbatim, brackets included, works. During a live set — between rounds included, so the next round cannot be pre-answered — the calculator and workspace are locked and any earlier calculation is masked, so the tool cannot answer its own rounds; they unlock again after the finish. Challenge state is stored in snapshots under a `ch4` header (adding debt, attempt and a tamper-evident checksum) wrapping the unchanged legacy/`ws1` snapshot, so older saves — plain legacy, `ws1`, and `ch1`/`ch2`/`ch3` challenge saves — still restore (as debt-free attempt 0); forged `ch4` snapshots fail the checksum and unreachable states are rejected. Idle debt-free seed-0 snapshots are byte-identical to before.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `screen 1280 720 15.60 50`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Platforms and build

Declared in [`app.toml`](app.toml) (`id = "screen-dpi-aspect"`, `name = "Screen DPI and Aspect Ratio"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/screen-dpi-aspect"`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`
- **Surface**: `default_surface = "semantic"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 52 inline `expect` checks in `core/App.roc`

From the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/screen-dpi-aspect/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/screen-dpi-aspect/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/screen-dpi-aspect/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/screen-dpi-aspect/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/screen-dpi-aspect/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/screen-dpi-aspect/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/screen-dpi-aspect/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/screen-dpi-aspect/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/screen-dpi-aspect/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app screen-dpi-aspect
```

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **World platform (`program/main.roc`)**: exports `App.program` (`core/App.roc:23`, via `Panel.keep_status`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "semantic"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: exports `App.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) for `roc-web-wasm` (`route = "/screen-dpi-aspect"`, `mode = "adapter"`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: exports `App.stdio_program` (`core/App.roc:30`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) for `roc-stdio` line-mode terminals ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md); `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same semantic surface).
- **Capabilities & purity**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:37-38` (`wants = |_model| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol); no host capability requests).

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID Roc Game CI Workflow](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) covering Roc game builds and checks.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) covering `pkgs/id` checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T05:54:57Z` / `2026-12-30T23:54:57-06:00` (base commit `03fa390debce7ca11d6a660c574bac910611105c`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "screen-dpi-aspect"`, `name = "Screen DPI and Aspect Ratio"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/screen-dpi-aspect"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 1,423 lines; 52 inline `expect` checks at `L956-1418`):** `title = "Screen DPI and Aspect Ratio"` and `app_id = "screen-dpi-aspect"` (`L196-197`), `wants = |_model| "{}"` (`L37-38`, asserted at `L977`), `web/build.sh` emits `screen-dpi-aspect-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
