# ID color utilities

`Contrast.evaluate(foreground, background)` returns a `Report` (`ratio_hundredths`, `aa_normal`, `aa_large`, `aaa_normal`, `aaa_large`) for two opaque 8-bit sRGB `Color` values (`{ r : U8, g : U8, b : U8 }`). `ratio_hundredths` is for display; use the AA/AAA flags rather than comparing the rounded number. The flags apply the normal and large-text thresholds from [WCAG 2.2](https://www.w3.org/TR/WCAG22/#distinguishable). For example, black on white gives `2100` (21:1), and `#777777` on white passes the AA large-text threshold only.

The integer luminance table comes from the existing
[Color Contrast & Palette Checker](../../apps/color-contrast-palette/core/App.roc).
The library does not composite transparency, decide whether text is large,
or establish accessibility of a full interface. Existing app callers are
unchanged until they explicitly migrate.

`Contrast.first_meeting(background, candidates, target)` chooses the first preferred opaque foreground that meets the existing `AaNormal`, `AaLarge`, `AaaNormal`, or `AaaLarge` contrast threshold. It uses the unrounded flags, preserves palette priority, and returns `NoMatch` rather than choosing a fallback outside the list. Supply at most 64 candidates (more returns `Err(TooManyCandidates)`). This checks the provided colors only, not the full UI.

## Additional `Contrast` helpers

| Function | Signature | Role |
| --- | --- | --- |
| `luminance_scaled` | `Color -> U64` | Relative luminance scaled by $10^{14}$ using the rounded sRGB table. |
| `is_light` | `Color -> Bool` | True when black text achieves higher contrast against the color than white text. |
| `best_text_color` | `Color -> Color` | Pick black or white foreground text for maximum contrast on a background. |
| `meets_aa` | `Color, Color, Bool -> Bool` | WCAG AA predicate (3:1 when `large` is true, 4.5:1 for normal text). |
| `meets_aaa` | `Color, Color, Bool -> Bool` | WCAG AAA predicate (4.5:1 when `large` is true, 7:1 for normal text). |
| `ratio_str` | `Report -> Str` | Format a report's rounded contrast ratio as `"R.CC:1"` (e.g. `"4.48:1"`). |
| `to_hex` | `Color -> Str` | Format an opaque sRGB color as lowercase `"#rrggbb"`. |
| `from_hex` | `Str -> Try(Color, [InvalidHex])` | Parse a 6-digit hex color (`"#rrggbb"` or `"rrggbb"`, case-insensitive). |
