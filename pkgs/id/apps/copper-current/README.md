# Copper Current

Ride the magnetic rail through a fork and reach the bonus route. The rail
begins on SOUTH polarity; switch to NORTH before the second manual step. A
switch after the fork is too late and keeps the train on the main route.

Press P to switch polarity, then Space or Enter to advance one rail segment.
U undoes the previous action and R resets. In the browser, tap the labeled
Switch polarity and Step ahead buttons. The controls and polarity are written
out as text, so no color cue is needed.

The game advances only on an explicit step input. Its `CC1:` save records the
bounded position, polarity and route result. The same pure Roc package drives
the ID-world, browser WASM and line-oriented hosts. A fixed event tape is
checked at 30 and 144 render frames per second; rendering never advances the
rail. The authored solution switches before moving and reaches the bonus fork.

## Platforms & Capabilities

Declared in `app.toml` (`id = "copper-current"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc`:

- **Route:** `/copper-current` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/copper-current-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`)
- **Accessibility:** `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`, `colour_dependence = "none"`, `text_alternatives = "full"`
- **Build & test:** `roc test game/main.roc` (16 inline `expect` checks in `game/Game.roc`), `program/build.sh`, `web/build.sh`, `stdio/build.sh`
