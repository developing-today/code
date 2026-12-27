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
| `challenge [<seed>]`       | Start the arcade challenge (below)                                 |
| `answer <n>` or `<n>`      | Answer by choice number (the word itself also works)               |
| `hint` / `next` / `undo`   | Paid hint / skip or harder run / take back one move                |
| `restart` / `quit`, `off`  | Retry the seed / leave the challenge                               |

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

`core/App.roc` contains 97 `expect` checks.

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 (rounds 1-3) pick the better text colour (`1=black`, `2=white`),
level 2 (rounds 4-6) judge AA normal text at 4.5:1 (`1=yes`, `2=no`),
level 3 (rounds 7-9) name the rating (`1=aaa`, `2=aa`, `3=aa-large`,
`4=fails`). Answer with `answer <n>`, a bare number, or the word itself
(`guess` is an alias); an out-of-range number is rejected without losing
a life. You have 3 lives; a wrong answer loses one and resets the
streak, and at 1 life the view shows a `DANGER` warning.

Scoring is exact: a correct answer pays `50 + 50 x level + streak bonus
+ 10 x tier`, where the streak bonus is `10 x current streak` capped at
50 and tier is 0 on the first run. The goal is `600 + 150 x tier`, with
tier capped at 5 for both goal and bonus, so a perfect first run scores
1650 against a goal of 600. `hint` costs 25 points once per round
(floored at 0). The end-of-run grade is S at 200% of goal, A at 150%,
B at 125%, C at 100% (a win), D at 50%, otherwise F.

`next` skips a round; after the end it banks the run score and starts a
harder run (next seed, tier + 1, higher goal, finer colour channels:
51-steps, then 17, 5, then any channel value, so ratios land nearer the
thresholds). `restart` retries the same seed at the same tier without
banking, `undo` takes back the last answer, hint or skip within a run
(including the move that ended it), and `quit`/`off` returns to the
exact idle state. The HUD shows score/goal, streak, level, round, lives,
bank and run, and the view declares a `[Challenge] [Hint] [Next] [Help]`
button row for the default-controls deck, auto text box and Quake
terminal.

With no challenge running the snapshot is exactly the legacy form and
idle view/records are unchanged; legacy snapshots restore with the
challenge off. A challenge snapshot prefixes its numeric state
(`challenge-state seed round score lives streak gmode hinted bank tier
has_undo undo_gmode undo_round undo_score undo_lives undo_streak
undo_hinted`) ahead of the same legacy text, and the earlier 7-field
challenge snapshot form still restores with bank/tier/undo off.
