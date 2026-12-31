# Recipe Scaler

Making a recipe for six when the original serves four? Enter each ingredient with its original quantity.

```text
scale 4 6 1.5 cups flour
scale 4 6 2 eggs
servings 4 8
remove cups flour
```

The first two commands show 2.25 cups flour and 3 eggs. The third resizes everything for eight, and the last removes the flour. Reuse a label to correct its quantity. Labels are case-sensitive and include the unit. Each change to serving counts applies to the whole list.

Use whole serving counts from 1 to 1000, up to 32 ingredients, a positive decimal quantity from 0.001 to 999999.999 (up to three decimal places), and a label up to 60 UTF-8 bytes. Commands must be single-line inputs of at most 160 UTF-8 bytes. Units stay exactly as entered. Approximate amounts round to the nearest thousandth, ties up. Derived quantities never replace your originals.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (starting with `servings `) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Banquet Rush challenge mode

Type `challenge` to start Banquet Rush, an arcade scaling game that leaves your recipe untouched underneath. Each round shows an ingredient amount for a base serving count and asks for the amount at a new serving count — early rounds use tidy halves, later rounds use awkward multipliers, and deep runs widen the serving and amount ranges further. Answer with `answer <value>` (or just a bare number while a run is on screen), or tap one of the four `Answer <value>` choices in the `Buttons:` row — the whole run can be won or lost button-only, but a wrong menu pick burns an extra try, so eliminating choices by tapping costs lives. Answers within 2% count (1% from run 3, 0.5% from run 7, with a small absolute floor that never reaches the nearest decoy). You get 3 tries per round and 3 lives per run (2 tries from run 4, 2 lives from run 6): running out of tries costs a life and repeats the order. Clear all 8 rounds to win (9, then 10 on later runs); the view shows the GOAL, score/lives/streak/tries, pace grade against the best possible score so far, and DANGER warnings on your last life or try. Correct answers score points (more for later rounds, streaks, and first-try answers), and the final grade is S/A/B/C/D/F — S needs a near-perfect run, sloppy or debt-eaten wins slide down the scale, and a lost run is an F. `hint` shows a coarse (one-decimal) multiplier and a range once per round for 30 points, rising by 15 per run to a 90-point cap — it is refused until you have earned the cost, so it is never free. The calculator and workspace commands pause during a run (they would reveal the exact answer) and resume when the run ends or you `quit challenge`. `challenge` cannot restart a run already in play; quitting (or resetting) mid-run and replaying the same run level re-deals with a fresh seed but adds 30 points of quit debt (capped at 120, surviving quit/reset/restore, paid from the next run's earnings before points bank), so seed-shopping for easy orders costs grade. `next` unlocks only after a win or loss (never by quitting mid-run, and closing a finished run with `quit` keeps it): a win starts a harder run on a fresh seed, a loss eases one level (floor run 1, cap run 999); `challenge` after a finished run retries the same level. Commands are case-insensitive, so the on-screen `Buttons: [...]` row (which only ever shows commands valid in the current state, answer choices included), the text box, and the terminal all drive the same game; aliases include `play`, `guess`, `clue`, `harder`, and `exit`. Extra words after `reset`, `help`, or `example` are an error and change nothing. Rounds are deterministic for a given seed, and challenge state snapshots as one additive `game1` line ahead of the unchanged calculator snapshot (quit debt rides as one trailing word, present only when owed, so debt-free snapshots are byte-identical to the first pass), so legacy snapshots still restore exactly; forged `game1` lines describing impossible states (extra lives for the run, a free hint, debt above the cap, a closed-mid-run line claiming the run finished, a score outside the exact bounds the cleared rounds could earn) are rejected.

## Hosts and checks

Use `help` for command syntax, `example` to try a sample on an empty recipe, and `reset` to start over. From `app.toml` (`id = "recipe-scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `core/App.roc` (35 inline `expect` checks):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and bundle**: `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web]` `mode = "adapter"`, `route = "/recipe-scaler"`, `wasm_bundle = "web/recipe-scaler-web.wasm"`
- **Capabilities**: `purity = "pure"`, `permissions = []`, `wants = "{}"`
- **Snapshots**: a host can save the plain-text snapshot string; legacy `servings ` snapshots are capped at 4096 UTF-8 bytes on `restore`.

Run these commands from the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/recipe-scaler/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/recipe-scaler/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/recipe-scaler/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/recipe-scaler/stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `nix develop ./pkgs/id --command node pkgs/id/examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.

## Host ABI & Platform Contracts

`recipe-scaler` targets three Roc platform bindings sharing `core/App.roc` (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `route = "/recipe-scaler"`, `wasm_bundle = "web/recipe-scaler-web.wasm"`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`):

- **Server / multi-surface host (`program/main.roc` -> `App.program`, `core/App.roc:21`)**: implements the `roc-world` host ABI documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) for `roc-world`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
- **Browser WebAssembly (`web/main.roc` -> `App.program`)**: implements the `roc-web-wasm` browser ABI documented in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`mode = "adapter"`).
- **Line-oriented stdio (`stdio/main.roc` -> `App.stdio_program`, `core/App.roc:28`)**: exposes the [`roc-stdio`](../../examples/roc-stdio/README.md) interface backed by the same `core/App.roc` state machine.
- **Host subscriptions & capability requests**: `core/App.roc:35-36` defines `wants = |_model| "{}"` (no host subscriptions or outbound requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), matching `purity = "pure"` and `permissions = []` in `app.toml`.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).

## Manifest Drift Audit

- **Audit Anchor:** `83413049c149` (`origin/main`)
- **Manifest (`app.toml`):** `id = "recipe-scaler"`, `name = "Recipe Scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres` = [`calculator`, `everyday-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/recipe-scaler"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/recipe-scaler-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (1692 lines) exports `program` (`Panel.keep_status` at `L21`) and `stdio_program` (`L28`), defines `wants = |_model| "{}"` (`L35-36`), and contains 35 inline `expect` assertions (`L1249-1675`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
