# ID color utilities

`Contrast.evaluate(foreground, background)` returns contrast for two opaque
8-bit sRGB colors. `ratio_hundredths` is for display; use the AA/AAA flags
rather than comparing the rounded number. The flags apply the normal and
large-text thresholds from
[WCAG 2.2](https://www.w3.org/TR/WCAG22/#distinguishable).
For example, black on white gives `2100` (21:1), and `#777777` on white
passes the AA large-text threshold only.

The integer luminance table comes from the existing
[Color Contrast & Palette Checker](../../apps/color-contrast-palette/core/App.roc).
The library does not composite transparency, decide whether text is large,
or establish accessibility of a full interface. Existing app callers are
unchanged until they explicitly migrate.

`Contrast.first_meeting(background, candidates, target)` chooses the
first preferred opaque foreground that meets the existing `AaNormal`,
`AaLarge`, `AaaNormal`, or `AaaLarge` contrast threshold. It uses the
unrounded flags, preserves palette priority, and returns `NoMatch`
rather than choosing a fallback outside the list. Supply at most 64
candidates. This checks the provided colors only, not the full UI.

`Contrast.first_meeting_all(backgrounds, candidates, target)` picks the
first preferred opaque text color that passes on every supplied
background, such as default and hover surfaces. It accepts 1–16
backgrounds and up to 64 candidates, refuses an empty background set,
and returns `NoMatch` if no single candidate qualifies. It does not
average contrast across surfaces or composite alpha.

### Choose text colors for a component with several states

If text must stay the same color over a default surface and its hover
or selected surface, put all those opaque backgrounds in
`first_meeting_all`. Pass foreground candidates in preference order
and use the same explicit threshold for each state.

For black and white backgrounds, the candidate list
`[#000000, #ffffff, #767676]` selects `#767676` for AA normal text.
Neither black nor white passes on its matching background. The same
list returns `NoMatch` for AAA normal text.

On `NoMatch`, either revise the surfaces or use independent
`first_meeting` choices if the foreground is allowed to change per
state. If the rendered surface is translucent, composite it first and
supply the resulting opaque color. Passing this calculation is not a
substitute for checking focus, legibility, and other interface states.

### Exported API and nominal types

The [package manifest](package.roc) exports [`Contrast`](Contrast.roc) and [`PaletteScale`](PaletteScale.roc) with zero external dependencies.

- **Types**: `Color` (`{ r : U8, g : U8, b : U8 }`), `Report` (`{ ratio_hundredths, aa_normal, aa_large, aaa_normal, aaa_large }`), `Target` (`AaNormal`, `AaLarge`, `AaaNormal`, `AaaLarge`), `Selection` (`NoMatch`, `Chosen(Color)`), `PaletteFailure` (`TooManyCandidates`), `SurfacePaletteFailure` (`EmptyBackgrounds`, `TooManyBackgrounds`, `TooManyCandidates`).
- **Colors & formatting**: `black` (`#000000`), `white` (`#ffffff`), `rgb(r, g, b)`, `grayscale(level)` (opaque neutral gray with `r = g = b = level`), `invert(color)` (channel-wise sRGB complement `255 - channel`), `to_hex(color)` (`"#rrggbb"`), `to_hex_upper(color)` (`"#RRGGBB"`), `from_hex(text)` (`Try(Color, [InvalidHex])`, 6-digit `#rrggbb` or `rrggbb`), `is_valid_hex(text)` (true when `from_hex` succeeds), `ratio_str(report)` (`"R.CC:1"`).
- **Luminance & WCAG checks**: `luminance_scaled(color)` (relative luminance × `10^14`), `is_light(color)`, `is_dark(color)`, `best_text_color(background)`, `evaluate(foreground, background)`, `contrast_score(foreground, background)`, `meets_aa(foreground, background, large_text)`, `meets_aaa(foreground, background, large_text)`, `meets_target(foreground, background, target)`, `meets_all(foreground, backgrounds, target)` (true when `foreground` satisfies `target` against every background), `highest_target(foreground, background)` (strongest satisfied tier in `[None, AaLarge, AaNormal, AaaNormal]`), `report_meets_target(report, target)`.
- **Palette selection (up to 64 candidates)**: `first_meeting`, `first_meeting_all` (1–16 backgrounds), `all_meeting` (returns all passing candidates in caller preference order, or `Err(TooManyCandidates)` over 64), `count_meeting` (count of passing candidates as `Try(U64, PaletteFailure)`), `highest_contrast` (ranked by `contrast_score`), `best_contrast` (ranked by `ratio_hundredths`), and `best_meeting` (highest-contrast candidate passing `target`).
- **[`PaletteScale`](PaletteScale.roc) (`Rgb` type alias `{ r : U64, g : U64, b : U64 }`)**: `rgb`, `clamp_channel`, `lerp_channel`, `mix`, `tint`, `shade`, `luma_approx`, and `ramp_step` (`Try(Rgb, [InvalidSteps, OutOfRange])`).

### Palette scales

`PaletteScale` interpolates integer sRGB channels and supports clamped
colors, tints, shades and bounded ramps. The [consumer package](tests/package.roc) includes [`Consumer`](tests/Consumer.roc) (18 `expect` assertions),
[`PaletteScale0808z`](tests/PaletteScale0808z.roc) (5 `expect` assertions), [`ColorBoundary1629z`](tests/ColorBoundary1629z.roc) (6 `expect` assertions), and [`ContrastSurface0526z`](tests/ContrastSurface0526z.roc) (4 `expect` assertions).
The contrast report rounds to hundredths. Ranking with `contrast_score`
multiplies the ratio by 100,000 and truncates the result.

## Testing

Run inline module `expect` checks (37 inline: 27 in [`Contrast.roc`](Contrast.roc) and 10 in [`PaletteScale.roc`](PaletteScale.roc)) and external consumer tests (33 across the 4 modules in [`tests/package.roc`](tests/package.roc); 70 total) from the repository root:

```sh
roc test pkgs/id/packages/id-color/package.roc
roc test pkgs/id/packages/id-color/tests/package.roc
```

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` packages are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
