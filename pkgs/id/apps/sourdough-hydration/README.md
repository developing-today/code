# Sourdough & Baking Hydration Calculator

[Open Sourdough Hydration](https://id-launchpad.developing-today.workers.dev/try/#sourdough-hydration) or enter `dough 500 350 100 100 1000`. The filed worked example - 500 g flour, 350 g water and 100 g starter at 100% hydration - gives 75.0% total hydration, counting the starter in both the flour and water totals ((350 + 100) / (500 + 100)). Scaling that formula to a 1,000 g dough lists 526 g flour, 368 g water and 105 g starter (each rounded to the nearest gram; the rounded parts can sum a gram either side of the target).

Enter flour, water and starter in whole grams (flour 1-99999, water and starter 0-99999), the starter hydration as a whole percent (1-300), and the target total dough in grams (1-999999). Salt and other dry additions are not part of this calculator.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. In [`app.toml`](app.toml) (`id = "sourdough-hydration"`, `name = "Sourdough Hydration"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/sourdough-hydration"`), the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `core/App.roc:86-87` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) and 49 inline `expect` checks in `core/App.roc`) runs across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) on the `semantic` default surface (`line_mode = true`, `wasm_bundle = "web/sourdough-hydration-web.wasm"`).

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Build and test

From the repository root with the pinned ID toolchain:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/sourdough-hydration/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sourdough-hydration/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sourdough-hydration/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sourdough-hydration/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sourdough-hydration/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/sourdough-hydration/core/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app sourdough-hydration
```

Or from `pkgs/id/apps/sourdough-hydration` on a Fleet runner:

```sh
nix develop ../../ --command roc check core/main.roc
nix develop ../../ --command roc check program/main.roc
nix develop ../../ --command roc check web/main.roc
nix develop ../../ --command roc check stdio/main.roc
nix develop ../../ --command roc test core/main.roc
python3 ../../scripts/roc_app_census.py --check --app sourdough-hydration
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts:

| Field                                       | Declared value                                                                                                                       | Verified source                                                                                                               |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `sourdough-hydration` / `Sourdough Hydration` / `0.1.0`                                                                              | `app.toml:2-4`, `core/App.roc:81-82` (`app_id`, `title`)                                                                      |
| `[app].description`                         | Baker's-percentage and hydration calculator: flour, water and starter math, dough scaling by total weight and preferment conversion. | `app.toml:5`                                                                                                                  |
| `[app].primary_genre` / `genres`            | `calculator` / `["calculator", "everyday-tool"]`                                                                                     | `app.toml:6-7`                                                                                                                |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                             | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`sourdough-hydration.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/sourdough-hydration`                                                                                                   | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                              |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                            | `app.toml:18` (8 platforms)                                                                                                   |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                                  | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc), [`stdio/build.sh`](stdio/build.sh) (`sourdough-hydration-stdio`)        |
| `[platforms].wasm_bundle`                   | `web/sourdough-hydration-web.wasm`                                                                                                   | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=sourdough-hydration-web.wasm`)                                       |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                        | `app.toml:22-23`, `wants =                                                                                                    | _model | "{}"`at`core/App.roc:86-87` (`49`inline`expect` checks) |

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program` at `core/App.roc:11-21`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`; [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program` at `core/App.roc:11-21`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports; [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)) at route `/sourdough-hydration` (`web/sourdough-hydration-web.wasm`).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program` at `core/App.roc:23-32`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Capabilities & purity**: [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "pure"` and `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:86-87` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Arcade pass (2026-12-24, lane TX)

Added an arcade-quarter challenge mode that leaves the calculator, workspace, and legacy snapshots untouched while inactive. Type `challenge` to start 5 escalating rounds: each round gives flour grams, starter grams, and a target total hydration percent, and you enter the water with `answer <grams>`. It reuses the calculator's own convention that the starter counts in both totals. Answers within 5 g score +100, exact answers earn a +50 bonus; a wrong answer costs one of 3 lives and says whether you were too high or too low, with a DANGER warning at 1 life. Clearing all 5 rounds shows a win banner and a grade; running out of lives shows a game-over banner with a grade too. `hint` costs 25 points once per round (a hinted round earns no exact bonus) and reveals the total flour basis and what water + starter should total. After a win or loss, `next` banks your score and starts a harder set with the flour scaled up by 100 g per set (monotonic, capped at +500 g). Challenge commands are intercepted before workspace handling, so they never create history entries or disturb presets/undo. Snapshots encode challenge state only while a challenge is active (a `ch1 ...` suffix, after the dough command when one is present); inactive snapshots are byte-identical to the legacy format.

Second pass (2026-12-24, lane WF): commands are case-insensitive, and extra arguments, unknown words and empty input refuse with feedback instead of silently restarting or clearing the view. Pressing `challenge` mid-round or after a win/lose no longer discards the round or the unbanked score (use `next` to bank). `reset` during a challenge restarts the same set keeping banked score, dough and workspace; idle `reset` is still the legacy full clear. The calculator and `example` are paused mid-round so they cannot solve the round, and work again once the set ends. Forged or corrupt `ch1` snapshot segments (unreachable round/lives/score combinations, extra segments, an invalid dough part) no longer restore; every snapshot the game itself writes still round-trips, and legacy dough-only snapshots are byte-identical. Arcade view lines fit 78 columns.

Hardening pass (2026-12-25, lane YQ): the static capitalised button row is now a state-aware `Buttons:` row whose labels are exact typed commands that work in the current state (for example `Buttons: [hint] [help] [reset]` mid-round, `Buttons: [next] [example] [help] [reset]` after a win/lose), alongside a `GOAL:` line and the existing `DANGER:` line. Grades now span S-F and every grade is reachable (a win scores 375-750, a loss can score 0). The seed picks a challenge variant (`seed % 4`, seed 0 is the legacy table; other variants shift the target percent), and `reset` restarts the set on the next variant so memorised answers cannot be farmed, while preserving banked score, dough, workspace and hint debt. A hint you cannot pay for goes on debt instead of being free or unavailable: debt is capped at 75, the next points pay it first, and it survives `reset` and `next`. While a round is live the oracle is locked: help is masked (full help quotes the worked example), calculator/workspace lines are hidden, and workspace views (`history`, `presets`, `compare`, `export`, `pin`, `undo`/`redo`, `preset load`) refuse until the set ends, though `preset save`/`del` still work. Junk arguments to calculator/workspace commands (such as `undo extra` or `export junk`) refuse with a notice and change nothing, mode included. Snapshot validation now also bounds banked score to what earlier sets could have earned, requires score/banked multiples of 25, and checks variant/debt reachability; variant and debt append additively to `ch1` snapshots (or a `seed1` segment while idle) only when nonzero, so legacy snapshots stay byte-identical.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (scheduled daily at `41 8 * * *` UTC + `workflow_dispatch`)
- Roc app/game CI workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (scheduled daily at `17 7 * * *` UTC + `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
