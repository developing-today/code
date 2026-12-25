# Reef Rush

Steer a school of 48 fish with a lure (`+`) around a shrinking reef (`#`) and into four kelp beds, one after another. The bed to fill is marked `:` and fed beds `=`. A bed is fed when half the school is inside it at the end of a swim. Feed all four beds before you run out of swims.

WASD moves the lure one square. C surges: twenty ticks at double lure pull for two swims of budget - for dragging a scattered school across the arena. X swims: ten simulation ticks in which every fish is pulled one unit toward the lure, on top of its schooling and reef-avoidance steering, at a top speed of 6. Each board square is 50 by 100 units of the 1000 by 1000 wrapping arena and shows how many fish are in it (`*` for ten or more). V before play picks Easy (72 swims), Normal (56) or Hard (44). After a win or loss, press R or tap **Retry** to start again with the same seed and difficulty. Retry does nothing while a run is in progress.

Each fed bed scores 100, and a win adds 10 per swim left. The school, the bed order and every tick come from the seed, so the same inputs always replay the same way. Saves replay at most 400 inputs.

## Simulation core

`game/Game.roc` also holds the deterministic, integer-state simulation core for schooling agents around a shrinking reef: seeded initialization, explicit manual stepping (`step`, `replay`), a deterministic state checksum (`state_hash`, shown in the result record), and a neighborhood-steering oracle. Sampled steering results for selected agents in a seeded 4096-agent state are compared against an independent all-pairs neighborhood scan. The game's lure steering wraps that core without changing `step`.

Adapters (`app.toml` declares all 8 platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, at route `/reef-rush`, with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, and 23 inline `expect` tests in `game/Game.roc`): `program/` (`roc-world`), `web/` (`roc-web-wasm`, `web/reef-rush-web.wasm`), and `stdio/` (`roc-stdio` line play).
