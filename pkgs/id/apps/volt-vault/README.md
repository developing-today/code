# Volt Vault

Cross three towers in 100 turns. The prism (*) opens each exit: a locked exit shows as `h` and turns into `H` once you hold the prism, and reaching it early tells you to go back for the prism. Grab the optional spark (+) for a bonus. Three lives cover the entire run. A fall into ~ or contact with the sentry (!) costs one life and restarts the current room, including its pickups. Running out of turns is a separate loss from running out of lives, and the end screen says which one happened, on which tower, with your banked points.

Move with A and D. W jumps one step in your last direction. Steer for three more turns to land. Jump just before a gap and keep moving to clear up to three spaces. S holds your column for a turn even in the air. Press X once per room to disable the sentry for the current turn and your next two moves; pressed in mid-air it is a pulse jump instead — the arc restarts and the sentry still stuns, so one charge can rescue a bad jump, skip a gap, or buy a safe sentry crossing, but not all three. The sentry still moves while disabled (shown as `o`). It sweeps through its current and next heights each turn, and the status line shows both (`Sentry 2->3`), along with whether you hold the prism and spark and your current combo.

Press V before play for Easy, Normal or Hard; the skill locks once you move, and the declared button row in the view stops offering it. The sentry patrols heights one through four on Easy, one through three on Normal, and one and two on Hard. A ground crossing on Hard requires the pulse, though a well-timed jump apex passes over it on any skill.

Scoring rewards clean, bold runs. Pickups pay a growing combo (25, 50, 75, ... for consecutive pickups without dying; death resets it). A cleared tower earns 150, 200, then 250 as the towers rise, plus 50 if you collected its spark and 25 more if you finish with the pulse unspent — safety now or points later. The final exit awards another 100, ten per life and one per unused turn. A canonical replay stores the starting seed, selected difficulty and at most 100 accepted turns; only canonical keys (a/d/w/s/x) are ever stored.

Your first move starts the clock (`time.tick` via `wants`: 600 ms on Easy, 420 ms on Normal, and 300 ms on Hard while `in_progress`, beating 60 ms faster on each successive tower). While airborne, you keep moving in the facing direction. On the ground you wait, but the sentry keeps moving. Use Pause to stop the clock or Step to advance a beat. Death causes and pickup notices stay on screen while you wait, so an idle beat does not erase them.

Controls are declared in the view as a button row for the default-controls deck (`Buttons: [A Left] [D Right] [W Jump] [S Wait] [X Pulse] [V Skill] [R Restart]`, shrinking to just `[R Restart]` when the game ends). The text box and the Quake-style terminal take the same commands by name — `left`, `right`, `jump`/`up`/`space`, `wait`/`down`, `pulse`/`fire`, `skill`/`difficulty`, `restart`/`reset` — and shifted single keys (`A`, `D`, `W`, `S`, `X`, `V`, `R`) work too; every spelling lands on the same canonical key, so snapshots are unaffected. In the terminal, enter `tick` for one idle beat, or `reset` to restart from the current seed at the chosen difficulty.

## Platforms, build, and test

Per `app.toml` (`id = "volt-vault"`, `name = "Volt Vault"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/volt-vault"`), this app declares `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/volt-vault-web.wasm"`, and targets `roc-world`, `roc-web-wasm`, and `roc-stdio` from the shared `game/Game.roc` package:

```sh
roc test game/main.roc        # 63 in-source expect checks in game/Game.roc
bash program/build.sh         # builds the roc-world module via scripts/build-midway.sh
bash web/build.sh             # builds web/volt-vault-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds the roc-stdio binary via scripts/build-midway.sh
```
