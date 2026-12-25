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

A colour is `#RRGGBB`, `#RGB`, `rgb(r,g,b)` with channels 0 to 255, or
`hsl(h,s%,l%)` with a hue of 0 to 360. Write rgb and hsl with no spaces.
Hex digits and the rgb and hsl names ignore case.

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
`contrast #000000 #FFFFFF;save;palette #336699`. Restore replays it and
accepts only that canonical form.

## Manifest and platforms

`app.toml` declares `id = "color-contrast-palette"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/color-contrast-palette`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/color-contrast-palette-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:56` returns `wants = |_model| "{}"`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/color-contrast-palette/core/main.roc
bash apps/color-contrast-palette/program/build.sh
bash apps/color-contrast-palette/web/build.sh
bash apps/color-contrast-palette/stdio/build.sh
node apps/color-contrast-palette/test-web.mjs
```

`core/App.roc` contains 35 `expect` checks.

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 pick the better text colour (`answer black` / `answer white`), level 2 judge AA normal text at 4.5:1 (`answer yes` / `answer no`), level 3 name the rating (`answer aaa`, `aa`, `aa-large` or `fails`).
Correct answers pay 50 + 50 per level plus a streak bonus; the goal is
600 points with 3 lives. `hint` costs 25 points once per round, `next`
skips a round (after the end it starts the next seed), `restart` retries
the seed, and `guess` is an alias for `answer`. The view declares a
`[Challenge] [Hint] [Next] [Help]` button row for the default-controls
deck, auto text box and Quake terminal. With no challenge running the
snapshot is exactly the legacy form; a challenge snapshot prefixes its
numeric state (`challenge-state …`) ahead of the same legacy text, and
legacy snapshots restore unchanged.
