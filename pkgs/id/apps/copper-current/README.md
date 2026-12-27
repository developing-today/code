# Copper Current

Ride the magnetic rail through alternating forks. Level 1 is the original
4-segment rail with one NORTH fork; each `next` level adds two segments and
another fork, alternating NORTH, SOUTH, NORTH... Match the polarity as the
train crosses each fork — a missed fork latches the main route for the level
and costs 1 of your 2 hull. Hull never grows, so escalation is real: the
second miss in any level derails the train (lose; R retries the level),
while hitting every fork and arriving on the BONUS route is the win.
Arriving after exactly one miss is a main-route survival and still unlocks
`next`. The view states the `GOAL`, warns `FORK NEXT` and `DANGER:` (wrong
polarity at the next fork, or hull down to 1), and reports each fork hit or
miss with your streak. Score pays 100 per fork hit, 50 per level on arrival,
plus another 50 per level for a perfect bonus-route arrival.

Press P to switch polarity, then Space, Enter or X to advance one rail
segment. H asks for a hint (the exact next move), U undoes, R resets/retries
the level, N starts the next level after arrival, ? toggles help. The view
declares `Buttons: [switch] [step] [hint] [undo] [reset] [next] [help]` for
the default-controls deck; every button label is also a typed command, so
the text box and Quake-style terminal accept the same words. In the browser,
tap the labeled Switch polarity / Step ahead / Hint / Next level buttons.
The controls and polarity are written out as text, so no color cue is needed.

The game advances only on an explicit step input. Its `CC2:` save records
level, position, polarity and forks hit (hull/streak are re-derived from
forks hit on restore, and a save with two misses restores as derailed);
legacy `CC1:` saves still restore as level 1. The same pure Roc package drives the ID-world, browser WASM and
line-oriented hosts. A fixed event tape is checked at 30 and 144 render
frames per second; rendering never advances the rail.

## Platforms & Capabilities

Declared in `app.toml` (`id = "copper-current"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc`:

- **Route:** `/copper-current` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/copper-current-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`)
- **Accessibility:** `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`, `colour_dependence = "none"`, `text_alternatives = "full"`
- **Build & test:** `roc test game/main.roc` (43 inline `expect` checks in `game/Game.roc`, including full win and derail-lose playthroughs), `program/build.sh`, `web/build.sh`, `stdio/build.sh`
