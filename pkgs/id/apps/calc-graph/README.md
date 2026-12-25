# Function plotter (`calc-graph`)

Plots y = f(x), the third app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

The plot is 40 x 10 Unicode Braille cells. Each cell holds a 2 x 4 grid of dots, so the curve is drawn on 80 x 40 dots, one sample per dot column, with dotted axes. Every value is a Roc `Dec` (18 decimal places), so the sample table, roots and extrema are exact base-10 numbers. Surfaces that cannot show Braille still get the 9-point sample table.

## Manifest and capabilities

`app.toml` declares `[app]` (`id = "calc-graph"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/calc-graph"`), and `[platforms]` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-graph-web.wasm"`, `purity = "pure"`, and `permissions = []`). `core/App.roc` implements `wants` as `"{}"` (no host subscriptions or capability requests).

## Commands and limits

The same line protocol works on every surface:

- `plot <expr>`: for example `plot x^2 - 2`, `plot 2x(x - 1)` or `plot 1/x`. Expressions use `+ - * /`, `^` with a whole exponent from 0 to 64, unary minus, parentheses, implicit multiplication before `x` or `(`, and the constants `pi` and `e`. `-x^2` means `-(x^2)` and `2^3^2` means `2^9`.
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

- `records` emits JSON with `app_id` (`"calc-graph"`), `expr`, `window` (`{ xmin, xmax, ymin, ymax }` encoded as exact `Dec` strings), and `roots` (array of up to 4 root strings rounded to 6 decimal places).
- `snapshot` emits JSON `{ steps, expr, window }` with `Dec` bounds stored as exact decimal strings.
- `restore` decodes JSON and falls back to `init(0)` on malformed JSON; on valid JSON it clears `expr` to `""` if `expr` fails syntax compilation, resets `window` to `[-10, 10] x [-10, 10]` if bounds are invalid, preserves `steps`, and sets `last_msg` to `"RESTORED"`.

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 68 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/calc-graph/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/stdio/build.sh
printf 'plot x^2 - 2
' | ./pkgs/id/apps/calc-graph/stdio/calc-graph-stdio
```

Build outputs (`program/calc-graph.wasm`, `web/calc-graph-web.wasm`, and `stdio/calc-graph-stdio`) are gitignored.

## Challenge mode

`challenge` starts a scored root-target round (plot a quadratic with roots exactly -2 and 2, then other root, reciprocal and cubic rounds). Plot freely, then `check` submits the plot: a wrong check costs one of 3 lives, `hint` costs 25 points, winning banks 100 + 25 per remaining life, and `next` escalates after a win or retries after a loss. The view declares `[Challenge] [Check] [Hint] [Next] [Help]` buttons for the default-controls deck, auto text box and Quake terminal; challenge state is in records and snapshots (legacy snapshots restore calculator-only).
