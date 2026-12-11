# Function plotter (`calc-graph`)

Plots y = f(x), the third app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

The plot is 40 x 10 Unicode Braille cells. Each cell holds a 2 x 4 grid of dots, so the curve is drawn on 80 x 40 dots, one sample per dot column, with dotted axes. Every value is a Roc `Dec` (18 decimal places), so the sample table, roots and extrema are exact base-10 numbers. Surfaces that cannot show Braille still get the 9-point sample table.

## Commands

The same line protocol works on every surface:

- `plot <expr>`: for example `plot x^2 - 2`, `plot 2x(x - 1)` or `plot 1/x`. Expressions use `+ - * /`, `^` with a whole exponent from 0 to 64, unary minus, parentheses, implicit multiplication before `x` or `(`, and the constants `pi` and `e`. `-x^2` means `-(x^2)` and `2^3^2` means `2^9`.
- `view <xmin> <xmax> <ymin> <ymax>`: set the window
- `zoom in`, `zoom out`: halve or double the window about its centre
- `pan left|right|up|down`: move the window by a quarter of its span
- `reset`: the window goes back to x and y from -10 to 10
- `clear`: forget the function

Points where f is undefined (division by zero, overflow, a fractional exponent) are left blank, and the line breaks there.

Below the plot the app lists up to four roots in the window, found where a sample is exactly zero or by 40 bisection steps where f changes sign between neighbouring samples (a sign change across a pole, as with `1/x` at 0, is not reported as a root), plus the smallest and largest sampled values. Roots, extrema and the table are rounded to 6 decimal places.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf 'plot x^2 - 2\n' | ./stdio/calc-graph-stdio
```

Build outputs are gitignored.
