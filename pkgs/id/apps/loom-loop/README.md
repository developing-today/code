# Loom Loop

Loom Loop is a three-crossing puzzle over four strands. Each crossing names a
different pair of strands, so no pair crosses twice. The authored solution is
A/B over, A/C under, B/C over. The pure Roc game package is shared by the ID
world, browser WASM and line-oriented host.

Use A/Left and D/Right to select a crossing, then Enter/Space to cycle it from
open to over to under and back to open. On a touch screen, tap one of the first
three crossing rows. U undoes one weave; R resets the level.
Text labels identify each strand pair and OVER/UNDER state without relying on
color. The versioned save is `LL1:<three crossing marks>`; invalid saves reset
to the authored level. Results are emitted as JSON by `records`.

The level's legal solution is the Roc golden sequence in `game/Game.roc`.
`tap:0`, `tap:1`, and `tap:2` are stable pointer/touch event names for the three
crossing controls.
