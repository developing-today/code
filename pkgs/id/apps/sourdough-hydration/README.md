# Sourdough & Baking Hydration Calculator

[Open Sourdough Hydration](https://id-launchpad.developing-today.workers.dev/try/#sourdough-hydration) or enter `dough 500 350 100 100 1000`. The filed worked example - 500 g flour, 350 g water and 100 g starter at 100% hydration - gives 75.0% total hydration, counting the starter in both the flour and water totals ((350 + 100) / (500 + 100)). Scaling that formula to a 1,000 g dough lists 526 g flour, 368 g water and 105 g starter (each rounded to the nearest gram; the rounded parts can sum a gram either side of the target).

Enter flour, water and starter in whole grams (flour 1-99999, water and starter 0-99999), the starter hydration as a whole percent (1-300), and the target total dough in grams (1-999999). Salt and other dry additions are not part of this calculator.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. In `app.toml` (`id = "sourdough-hydration"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/sourdough-hydration"`), the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 41 inline `expect` checks in `core/App.roc`) runs across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) on the `semantic` default surface (`line_mode = true`, `wasm_bundle = "web/sourdough-hydration-web.wasm"`).

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Build and test

From `pkgs/id/apps/sourdough-hydration` inside the pinned ID build environment on a Fleet runner:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Arcade pass (2026-12-24, lane TX)

Added an arcade-quarter challenge mode that leaves the calculator, workspace, and legacy snapshots untouched while inactive. Type `challenge` to start 5 escalating rounds: each round gives flour grams, starter grams, and a target total hydration percent, and you enter the water with `answer <grams>`. It reuses the calculator's own convention that the starter counts in both totals, so the water is `pct% of (flour + starter) - starter` (set 1 answers: 280, 350, 460, 282, 580 g). Answers within 5 g score +100, exact answers earn a +50 bonus; a wrong answer costs one of 3 lives and says whether you were too high or too low, with a DANGER warning at 1 life. Clearing all 5 rounds shows a win banner and a grade (S/A/B/C); running out of lives shows a game-over banner. `hint` costs 25 points (once per round, and only once you have 25 points to spend; a hinted round earns no exact bonus) and reveals the total flour basis and what water + starter should total. After a win or loss, `next` banks your score and starts a harder set with the flour scaled up by 100 g per set (monotonic, capped at +500 g). The view always shows a goal line and a `[Challenge] [Hint] [Next] [Example] [Help] [Reset]` button row. Challenge commands are intercepted before workspace handling, so they never create history entries or disturb presets/undo, and workspace commands mid-challenge preserve the challenge state. Snapshots encode challenge state only while a challenge is active (a `ch1 ...` suffix, after the dough command when one is present); inactive snapshots are byte-identical to the legacy format.

Second pass (2026-12-24, lane WF): commands are case-insensitive so the capitalised button labels work verbatim, and extra arguments, unknown words and empty input refuse with feedback instead of silently restarting or clearing the view. Pressing `challenge` mid-round or after a win/lose no longer discards the round or the unbanked score (use `next` to bank). `reset` during a challenge restarts the same set keeping banked score, dough and workspace; idle `reset` is still the legacy full clear. The calculator and `example` are paused mid-round so they cannot solve the round (the example dough is round 2's exact answer), and work again once the set ends. Forged or corrupt `ch1` snapshot segments (unreachable round/lives/score combinations, extra segments, an invalid dough part) no longer restore; every snapshot the game itself writes still round-trips, and legacy dough-only snapshots are byte-identical. Arcade view lines fit 78 columns.
