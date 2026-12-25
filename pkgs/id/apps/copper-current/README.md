# Copper Current

Ride the magnetic rail through alternating forks. Level 1 is the original
4-segment rail with one NORTH fork; each `next` level adds two segments and
another fork, alternating NORTH, SOUTH, NORTH... Match the polarity as the
train crosses each fork — a missed fork latches the main route for the level.
The view warns `FORK NEXT` with the polarity needed, and score pays 100 per
fork hit plus 50 per level on arrival.

Press P to switch polarity, then Space or Enter to advance one rail segment.
U undoes, R resets the level, N starts the next level after arrival. In the
browser, tap the labeled Switch polarity / Step ahead / Next level buttons.
The controls and polarity are written out as text, so no color cue is needed.

The game advances only on an explicit step input. Its `CC2:` save records
level, position, polarity and forks hit; legacy `CC1:` saves still restore
as level 1. The same pure Roc package drives the ID-world, browser WASM and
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
- **Build & test:** `roc test game/main.roc` (16 inline `expect` checks in `game/Game.roc`), `program/build.sh`, `web/build.sh`, `stdio/build.sh`
