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
- `challenge`: start (or restart) the challenge game
- `answer <number>`: answer the current challenge question
- `hint`: buy a clue for 5 points
- `next`: after winning or losing, start a harder challenge keeping the banked score
- `quit`: leave the challenge and return to the calculator (the plot is untouched)

## Challenge mode

`challenge` starts a game at level 1: reach the goal of 100 points before 3 strikes. Questions are deterministic (driven by a counter, no randomness) and cycle through evaluating `f(x)`, reading the slope of a line, reading its y-intercept, and finding its root; coefficients grow every cycle of four rounds and again at each level, so rounds escalate. A correct answer scores 20 points plus a streak bonus (5 per current streak, capped at 20) plus 5 per level above the first; a wrong answer is a strike (a life lost) and resets the streak. Either way the next round's question is posed, and a malformed `answer` costs nothing. `hint` costs 5 points (never taking the score below 0) and gives a method clue, not the answer. Reaching the goal wins; the third strike loses. `next` is then available: it keeps the banked score, raises the level, resets lives/streak/round, and sets the goal to the banked score plus 100 plus 50 per level above the first. Both views always show the challenge status (goal, score, lives, streak, round, level), the current question while playing, and a `[Challenge] [Hint] [Next]` button row; the semantic view also exposes challenge/hint/next/quit actions. Plotting, zooming, panning and clearing keep working during a game and do not disturb it.

Points where f is undefined (division by zero, overflow, a fractional exponent) are left blank, and the line breaks there.

Input, numeric, and viewport bounds enforced in `core/App.roc`:

- Expressions are capped at `160` UTF-8 bytes (`ERROR expression too long`) and numeric literals at `32` bytes.
- Intermediate values are bounded at `10^19` (`OVERFLOW`, leaving those samples undefined).
- Each window bound must satisfy `|bound| <= 10^9`, and both `xmax - xmin` and `ymax - ymin` must be at least `0.000001`.

Below the plot the app lists up to four roots in the window, found where a sample is exactly zero or by 40 bisection steps where f changes sign between neighbouring samples (a sign change across a pole, as with `1/x` at 0, is not reported as a root), plus the smallest and largest sampled values. Roots, extrema and the table are rounded to 6 decimal places.

## Records and snapshots

- `records` emits JSON with `app_id` (`"calc-graph"`), `expr`, `window` (`{ xmin, xmax, ymin, ymax }` encoded as exact `Dec` strings), and `roots` (array of up to 4 root strings rounded to 6 decimal places). Once a challenge has been played it also includes `score`, `goal`, `lives`, `streak`, `round`, `level` and `challenge_status`.
- `snapshot` emits JSON `{ steps, expr, window }` plus additive `game_*` fields (status, score, goal, lives, streak, round, level, question counter, question, hint, and the expected answer as an exact decimal string), with `Dec` bounds stored as exact decimal strings.
- `restore` decodes JSON and falls back to `init(0)` on malformed JSON; on valid JSON it clears `expr` to `""` if `expr` fails syntax compilation, resets `window` to `[-10, 10] x [-10, 10]` if bounds are invalid, preserves `steps`, sanitizes the `game_*` fields (unknown status or a playing game with no question becomes idle, lives/level/counter are capped), and sets `last_msg` to `"RESTORED"`. Legacy snapshots without `game_*` keys restore as an idle challenge with goal 100.

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 74 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/calc-graph/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-graph/stdio/build.sh
printf 'plot x^2 - 2
' | ./pkgs/id/apps/calc-graph/stdio/calc-graph-stdio
```

Build outputs (`program/calc-graph.wasm`, `web/calc-graph-web.wasm`, and `stdio/calc-graph-stdio`) are gitignored.
