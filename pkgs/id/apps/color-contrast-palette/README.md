# Color Contrast & Palette Checker

Check the WCAG contrast of a text colour on a background, convert a colour
between hex, RGB and HSL, and build a palette from one colour. It runs on
`roc-world`, `roc-web-wasm` and `roc-stdio` with the same commands.

## Commands

| Command                    | Result                                                             |
| -------------------------- | ------------------------------------------------------------------ |
| `contrast <text> <back>`   | The ratio and the AA and AAA results for normal and large text     |
| `check <text> <back>`      | The same as `contrast`                                             |
| `convert <colour>`         | Hex, RGB, HSL, relative luminance and the better text colour       |
| `palette <colour>`         | Complement, analogous, triadic, split complement, tints and shades |
| `save`                     | Keep the last checked pair, up to 8                                |
| `forget`                   | Clear the saved pairs                                              |
| `example`, `help`, `reset` | Run the worked example, show the formats or start over             |

A colour is `#RRGGBB`, `RRGGBB`, `#RGB`, `RGB`, `rgb(r,g,b)` with channels 0
to 255, or `hsl(h,s%,l%)` (with optional `%` on `s` and `l`) with a hue of 0
to 360 (`360` wraps to `0`). Write `rgb` and `hsl` with no spaces; tokens over
40 UTF-8 bytes are rejected. Hex digits and the `rgb` and `hsl` names ignore
case.

Each command line is single-line only and capped at 160 UTF-8 bytes
(`Commands.read(raw, 160)`). Empty, multiline, overly long, or malformed
commands fail (`ok: Bool.False`) while keeping the previous result intact.
`save` requires the current mode to be `contrast`, rejects duplicate pairs, and
caps the saved list at 8 pairs (`max_saved = 8`).

## Worked example

```text
contrast #777777 #FFFFFF
#777777 on #FFFFFF: 4.48:1 (AA large only)
AA normal text, 4.5:1: fail
AA large text, 3:1: pass
AAA normal text, 7:1: fail
AAA large text, 4.5:1: fail
```

Black on white is `21.00:1 (AAA)`. Large text is 18pt, or 14pt bold.

## How it is computed

The ratio is (L1 + 0.05) / (L2 + 0.05), where L1 is the lighter relative
luminance. Each channel's linear value comes from a 256-entry table of
WCAG 2 values times 10^10, so the rest of the arithmetic is whole
numbers. The ratio is shown rounded half up to two decimals, and each
pass compares the exact ratio, so 4.48:1 never passes AA.

HSL is rounded to whole degrees and percents. Palette colours turn the
hue and keep the saturation and lightness. Tints and shades move the
lightness by 15 and 30 points. A grey has no hue, so only its tints and
shades differ.

## Snapshots

A snapshot is the list of commands that rebuilds the state, separated by
semicolons, for example
`contrast #000000 #FFFFFF;save;palette #336699`. `restore` rejects empty
strings, snapshots over 600 UTF-8 bytes, or more than 17 semicolon-separated
steps (`2 * max_saved + 1`), and falls back to `init(0)` on any invalid or
non-canonical snapshot.

## Manifest and capabilities

`app.toml` declares `id = "color-contrast-palette"`, `version = "0.1.0"`,
`program.kind = "roc-world"` (`source = "program/"`),
`interfaces.web = { mode = "adapter", route = "/color-contrast-palette" }`,
`platforms.supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`,
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/color-contrast-palette-web.wasm"`, `purity = "pure"`, and
`permissions = []`. In `core/App.roc`, `wants` returns `"{}"` (no external
capabilities).

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/color-contrast-palette/program/main.roc
bash apps/color-contrast-palette/program/build.sh   # writes program/color-contrast-palette.wasm
bash apps/color-contrast-palette/stdio/build.sh     # writes stdio/color-contrast-palette-stdio
bash apps/color-contrast-palette/web/build.sh       # writes web/color-contrast-palette-web.wasm
node apps/color-contrast-palette/test-web.mjs
```
