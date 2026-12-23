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
