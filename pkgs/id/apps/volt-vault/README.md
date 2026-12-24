# Volt Vault

Cross three towers in 100 turns. The prism (*) opens each exit (H). Grab the optional spark (+) for a bonus. Three lives cover the entire run. A fall into ~ or contact with the sentry (!) costs one life and restarts the current room, including its pickups.

Move with A and D. W jumps one step in your last direction. Steer for three more turns to land. Jump just before a gap and keep moving to clear up to three spaces. S holds your column for a turn even in the air. Press X once per room to disable the sentry for the current turn and your next two moves. It still moves while disabled. It sweeps through its current and next heights each turn. Its height above the floor is shown in the status line.

Press V before play for Easy, Normal or Hard. The sentry patrols heights one through four on Easy, one through three on Normal, and one and two on Hard. A ground crossing on Hard requires the pulse.

A cleared tower earns 150, plus 50 if you collected its spark. The final exit awards another 100, ten per life and one per unused turn. A canonical replay stores the starting seed, selected difficulty and at most 100 accepted turns.

Your first move starts the clock (`time.tick` via `wants`: 600 ms on Easy, 420 ms on Normal, and 300 ms on Hard while `in_progress`). While airborne, you keep moving in the facing direction. On the ground you wait, but the sentry keeps moving. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat, or `reset` to restart from the current seed.

## Platforms, build, and test

Per `app.toml` (`id = "volt-vault"`, `name = "Volt Vault"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/volt-vault"`), this app declares `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/volt-vault-web.wasm"`, and targets `roc-world`, `roc-web-wasm`, and `roc-stdio` from the shared `game/Game.roc` package:

```sh
roc test game/main.roc        # 31 in-source expect checks in game/Game.roc
bash program/build.sh         # builds the roc-world module via scripts/build-midway.sh
bash web/build.sh             # builds web/volt-vault-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds the roc-stdio binary via scripts/build-midway.sh
```
