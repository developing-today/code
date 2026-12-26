# Moon Wheel

Finish six spins above six play chips. Use A and D to cycle bets. W and S change the numbers within a dozen, straight, split or street. Z cycles the stake from 1 to 3 chips (capped by your stack), and X spins for the stake shown. You can repeat the same bet. Busting to zero ends the run early.

The view declares bracket button rows — `[a] Bet-  [d] Bet+  [w] Pick+  [s] Pick-  [z] Stake  [x] Spin  [help] Help`, plus one button per bet type (`[red]` … `[street]`) and `[stake1]`/`[stake2]`/`[stake3]` — and every token in brackets is a command you can also type. Text aliases work too: `left`/`right`, `up`/`down`, `stake`, `spin`, bet names such as `black` or `straight`, and `help` (or `?`). Rejected input — an unknown word, W/S on a bet with no numbers to pick, a stake above your stack — shows a notice instead of failing silently, and never spends chips.

The view always shows the goal and a hint: how much net you still need, whether the final spin can reach the goal at the current stake, and a DANGER warning when you are all-in or the current bet cannot reach the goal even on a hit.

| Bet          | Coverage                            | Net gain on a hit |
| ------------ | ----------------------------------- | ----------------- |
| Red or Black | 18 pockets of one colour            | 1                 |
| Odd or Even  | 18 nonzero numbers                  | 1                 |
| Low or High  | 1–18 or 19–36                       | 1                 |
| Dozen        | 1–12, 13–24 or 25–36                | 2                 |
| Straight     | A single number from 0 to 36        | 35                |
| Split        | Vertical neighbours such as 1 and 4 | 17                |
| Street       | One row such as 1–3                 | 11                |

The wheel has 37 pockets. Only a straight on zero wins on green. Horizontal splits, corners and simultaneous bets are outside this edition.

When a run ends — won, drawn at exactly the goal, lost, or bust — `next` (aliases `rematch`, `again`, `continue`) starts a rematch on a fresh wheel sequence with the goal raised by one chip per level: level 1 finishes above 6, level 2 above 7, and so on up to level 9. `reset` (aliases `restart`, `replay`) replays the same seed at the same level.

Seed zero route `dxxxaxxax` selects Black three times, Red twice and Street 1–3 once. It ends with 22 chips. On the same seed, `zzxx` (Red at stake 3) busts in two spins and `dxxxxxx` (Black at stake 1) draws at 6.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Snapshots from before levels existed still restore; newer states append a short level/notice suffix to the same snapshot core.

## Platforms and Build

Declared in `app.toml`:

- **App:** `id = "moon-wheel"`, `name = "Moon Wheel"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program:** `[program] kind = "roc-world"`, `source = "program/"`
- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `[interfaces.web] mode = "adapter"`, `route = "/moon-wheel"`, `wasm_bundle = "web/moon-wheel-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_m| "{}"` and 45 inline `expect` tests in `game/Game.roc`)

Build and check from `pkgs/id/apps/moon-wheel/`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
