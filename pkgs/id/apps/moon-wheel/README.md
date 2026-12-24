# Moon Wheel

Finish six spins above six play chips. Use A and D to cycle bets. W and S change the numbers within a dozen, straight, split or street. X spends one chip to spin. You can repeat the same bet.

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

Seed zero route `dxxxaxxax` selects Black three times, Red twice and Street 1–3 once. It ends with 22 chips.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Use `reset` to replay it.

## Platforms and Build

Declared in `app.toml`:

- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `route = "/moon-wheel"`, `wasm_bundle = "web/moon-wheel-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_m| "{}"` and 14 inline `expect` tests in `game/Game.roc`)

Build and check from `pkgs/id/apps/moon-wheel/`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
