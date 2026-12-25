# Orbit Sweep

Collect eight stars (*) before the 36th beat ends. Each A or D press steers one lane, W holds position, and B asks the pilot to choose one move toward the next star. The bottom row is your ship. The row immediately above it lands after your next move. Stars arrive every third beat and the flight computer shows eight beats ahead.

Debris (!) takes one of your three hull segments and breaks a catch streak. Spend a pulse with X to hold steady and cancel debris on the incoming row and the one after it. You have two pulses. V before flight sets Easy with one debris lane per beat, Normal with two, or Hard with an extra drone that targets your previous position immediately before each star. The initial sweep direction and radius vary with the seed.

Score 100 for each star plus five for every earlier star in the unbroken streak. Winning awards 100, one point per beat left, 20 per intact hull segment and ten per unused pulse. Reset replays the seed on Normal. Replays store at most 36 resolved moves, including those the pilot chose.

After your first move, stars and debris keep falling. Leave the controls alone to stay in your lane. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/orbit-sweep/app.toml` (`id = "orbit-sweep"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/orbit-sweep"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/orbit-sweep-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` uses `RocCap.beat_subscription` at 720 ms Easy / 540 ms Normal / 420 ms Hard while `m.turns > 0 and m.phase == "in_progress"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (33 `expect` checks via `roc test pkgs/id/apps/orbit-sweep/game/main.roc`)
