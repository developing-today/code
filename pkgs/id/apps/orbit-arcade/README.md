# Gravity Gunner

An orbital shooter with no direct steering. Three rings circle a central mass, each split into 24 sectors, and everything on a ring orbits with it: ring 1 moves three sectors a beat, ring 2 two and ring 3 one. Destroy all six satellites (`o`) within 100 beats.

W burns outward and S burns inward, moving your ship (`A`) to the next ring at the same sector for one unit of fuel out of 12. Because inner rings run faster, changing rings is how you catch up with a satellite or let it come round to you. X fires a shot (`-`) that follows your ring at four sectors a beat for four beats, so it curves with the orbit. Only one shot flies at a time.

Debris (`*`) orbits the wrong way, one sector a beat. A shot clears it; meeting it costs one of three hull points. V before play picks Easy, Normal or Hard with one, two or three pieces of debris.

Each satellite earns 100 points and each piece of debris cleared earns 20; both salvage +1 fuel (tank caps at 12), so a dry tank is never a soft-lock. A win adds 200, 2 per unused beat, 10 per unit of fuel left and 50 per hull point.

On-screen buttons under the rings — `[burn out]  [burn in]  [FIRE]  [level]  [reset]` — burn, fire, change level and reset by tap/click, no keyboard needed. Your first input starts the clock. `p`/`P` toggles pause (`pause`/`resume` set it explicitly) and `help`/`?` toggles controls help. Every beat runs four fixed sub-steps, so the same seed and inputs always replay the same way; `snapshot` / `restore` use `Tape.write` / `Tape.replay` over 90 seeds, 3 levels, and a 400-input budget (beats included) with `OA1` for unpaused runs and `OA2` for paused `in_progress` runs (malformed or non-`in_progress` `OA2` saves fall back to `init(0)`). In the terminal, enter `tick` for one beat.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-arcade/app.toml` (`id = "orbit-arcade"`, `name = "Gravity Gunner"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/orbit-arcade"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-arcade-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 500)` for a 500 ms beat after the first input while `in_progress` and unpaused)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (`Game.program` exports `init`, `update`, `view`, `layout`, `records` via `Record.completion` with `kills`/`wrecks`/`hull`/`fuel`/`beats`, `wants`, `snapshot`, and `restore`; 31 `expect` checks via `roc test pkgs/id/apps/orbit-arcade/game/main.roc`)
