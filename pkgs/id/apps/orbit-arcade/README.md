# Gravity Gunner

An orbital shooter with no direct steering. Three rings circle a central mass, each split into 24 sectors, and everything on a ring orbits with it: ring 1 moves three sectors a beat, ring 2 two and ring 3 one. Destroy all six satellites (`o`) within 100 beats.

W burns outward and S burns inward, moving your ship (`A`) to the next ring at the same sector for one unit of fuel out of 12. Because inner rings run faster, changing rings is how you catch up with a satellite or let it come round to you. X fires a shot (`-`) that follows your ring at four sectors a beat for four beats, so it curves with the orbit. Only one shot flies at a time.

Debris (`*`) orbits the wrong way, one sector a beat. A shot clears it; meeting it costs one of three hull points. V before play picks Easy, Normal or Hard with one, two or three pieces of debris.

Each satellite earns 100 points and each piece of debris cleared earns 20; both salvage +1 fuel (tank caps at 12), so a dry tank is never a soft-lock. Consecutive satellite kills build a streak paying +10/+20/+30… until debris hits the hull. A win adds 200, 2 per unused beat, 10 per unit of fuel left and 50 per hull point.

On-screen buttons under the rings — `[Burn out] [Burn in] [Fire X] [Level V] [Reset]` — burn, fire, change level and reset by tap/click, no keyboard needed. Your first input starts the clock. `p`/`pause`/`resume` toggles pause and `help`/`?` toggles controls help. Every beat runs four fixed sub-steps, so the same seed and inputs always replay the same way, and saves replay at most 400 inputs, beats included (`OA2` preserves paused state without altering the tape). In the terminal, enter `tick` for one beat.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-arcade/app.toml` (`id = "orbit-arcade"`, `name = "Gravity Gunner"`, `version = "0.1.0"`, `route = "/orbit-arcade"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-arcade-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 500)` for a 500 ms beat after the first input while `in_progress` and unpaused)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (24 `expect` checks via `roc test pkgs/id/apps/orbit-arcade/game/main.roc`)
