# Function plotter (`calc-graph`)

Plots y = f(x), the third app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

The plot is 40 x 10 Unicode Braille cells. Each cell holds a 2 x 4 grid of dots, so the curve is drawn on 80 x 40 dots, one sample per dot column, with dotted axes. Every value is a Roc `Dec` (18 decimal places), so the sample table, roots and extrema are exact base-10 numbers. Surfaces that cannot show Braille still get the 9-point sample table.

## Manifest and capabilities

`app.toml` declares `[app]` (`id = "calc-graph"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/calc-graph"`), and `[platforms]` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-graph-web.wasm"`, `purity = "pure"`, and `permissions = []`). `core/App.roc` implements `wants` as `"{}"` (no host subscriptions or capability requests).

## Commands and limits

The same line protocol works on every surface:

- `plot <expr>`: for example `plot x^2 + 1`, `plot 2x(x - 1)` or `plot 1/x`. Expressions use `+ - * /`, `^` with a whole exponent from 0 to 64, unary minus, parentheses, implicit multiplication before `x` or `(`, and the constants `pi` and `e`. `-x^2` means `-(x^2)` and `2^3^2` means `2^9`.
- `view <xmin> <xmax> <ymin> <ymax>`: set the window
- `zoom in`, `zoom out`: halve or double the window about its centre
- `pan left|right|up|down`: move the window by a quarter of its span
- `reset`: the window goes back to x and y from -10 to 10
- `clear`: forget the function

Points where f is undefined (division by zero, overflow, a fractional exponent) are left blank, and the line breaks there.

Input, numeric, and viewport bounds enforced in `core/App.roc`:

- Expressions are capped at `160` UTF-8 bytes (`ERROR expression too long`) and numeric literals at `32` bytes.
- Intermediate values are bounded at `10^19` (`OVERFLOW`, leaving those samples undefined).
- Each window bound must satisfy `|bound| <= 10^9`, and both `xmax - xmin` and `ymax - ymin` must be at least `0.000001`.

Below the plot the app lists up to four roots in the window, found where a sample is exactly zero or by 40 bisection steps where f changes sign between neighbouring samples (a sign change across a pole, as with `1/x` at 0, is not reported as a root), plus the smallest and largest sampled values. Roots, extrema and the table are rounded to 6 decimal places.

## Records and snapshots

- `records` emits JSON with `app_id` (`"calc-graph"`), `expr`, `window` (`{ xmin, xmax, ymin, ymax }` encoded as exact `Dec` strings), `roots` (array of up to 4 root strings rounded to 6 decimal places), and additive challenge fields (`challenge_round`, `challenge_score`, `challenge_lives`, `challenge_hints`, `challenge_losses`, `challenge_grade`, `challenge_seed`).
- `snapshot` emits JSON `{ steps, expr, window, game, seed, game_check }` with `Dec` bounds stored as exact decimal strings. `game_check` is a tamper-evident checksum over `game` and `expr` (not a secret).
- `restore` decodes JSON and falls back to `init(0)` on malformed JSON; on valid JSON it clears `expr` to `""` if `expr` fails syntax compilation, resets `window` to `[-10, 10] x [-10, 10]` if bounds are invalid, preserves `steps`, and sets `last_msg` to `"RESTORED"`. Legacy snapshots without `game`/`seed`/`game_check` still restore (calculator-only, seed 0), and legacy 4-field `game` values are accepted and a first attempt still encodes in the legacy 5-field form (a sixth `losses` field appears only after a loss); games with non-canonical fields or outside reachable round/score/lives/state/hint/loss ranges for the seed's starting round, inconsistent states, or with a mismatched `game_check` are dropped to calculator-only instead of softlocking.

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 93 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/calc-graph/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/calc-graph/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/calc-graph/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/calc-graph/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/calc-graph/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/calc-graph/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app calc-graph
printf 'plot x^2 + 1
' | ./pkgs/id/apps/calc-graph/stdio/calc-graph-stdio
```

Build outputs (`program/calc-graph.wasm`, `web/calc-graph-web.wasm`, and `stdio/calc-graph-stdio`) are gitignored.

## Challenge mode

`challenge` starts a scored root-target round; the init seed picks the starting round and target variant (seed 0 is the legacy first cycle; each later 5-round cycle shifts the root targets, and higher seeds rotate the variant). Plot freely, then `check` submits the plot, judged in fixed default and wide windows so panning/zooming cannot hide or invent roots and factored or spaced forms count, while degenerate forms such as `(x)` for a cubic or `x/x` for a reciprocal do not. A wrong check costs a life and reports your current roots (the last life is flagged `DANGER`); checking with nothing plotted is refused without costing a life. Up to two hints per round (method first, exact plot second) each add a 25-point debt taken from the win payout, so hints are never free at score 0; hint debt and a 25-point loss penalty survive `restart`/`next` after a loss, so deliberately losing cannot refund a hint or farm a grade. Winning banks 100 + 25 per remaining life + 25 per target variant minus debt (floor 25) and earns a grade (S/A/B/C relative to the round's starting lives, capped at C after a loss, F for a loss). `next` escalates after a win (harder targets, 2 lives from round 6, 1 life from round 11) or retries after a loss with debt kept; `restart` retries a lost round with score kept and is refused mid-round, and `challenge` never wipes an open or finished round. The views declare a state-aware verbatim `Buttons:` row for the default-controls deck (`[challenge] [help]` before a round, `[check] [hint] [help]` while playing, `[next] [help]` after a win, `[restart] [next] [help]` after a loss); the buttons, text box and Quake terminal send the same commands, case-insensitively with aliases such as `submit`, `clue` and `retry`. Challenge state is in records and snapshots (legacy snapshots restore calculator-only).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, `core/App.roc:87-97`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, `core/App.roc:87-97`, bundle `web/calc-graph-web.wasm`) targeting the Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, `core/App.roc:99-108`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`core/App.roc`](core/App.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `app.toml:22-23` declares `purity = "pure"` and `permissions = []`.
  - `wants` (`core/App.roc:1178-1179`) returns `"{}"` unconditionally (`wants = |_model| "{}"`) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`976c95182324`) on `2026-12-30T20:59:28Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "calc-graph"`, `name = "Function plotter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/calc-graph"`, `wasm_bundle = "web/calc-graph-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`core/App.roc`](core/App.roc) exports `program` (`core/App.roc:97`) and `stdio_program` (`core/App.roc:104`), implements `wants = |_model| "{}"` (`core/App.roc:1178-1179`), and contains `93` inline `expect` assertions (`core/App.roc:1299-1558`); zero code-level manifest drift observed.
