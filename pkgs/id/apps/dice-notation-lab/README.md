# Dice Notation & Probability Lab

Enter dice notation and see the exact chance of every total, then make seeded rolls that repeat exactly. Every count is a whole number of outcomes, so the table is exact rather than simulated.

Commands work the same on every host:

- `4d6kh3` (or `dice 4d6kh3`) shows the range, the mean, the most likely totals and, for up to 40 totals, a row per total with its count and percentage.
- Notation is `NdS`, then optionally `khK` or `klK` to keep the K highest or lowest dice, or `dhK` or `dlK` to drop them, then optionally `+M` or `-M`. Leaving out N means one die, and case does not matter.
- `roll` rolls the dice once, `roll 10` rolls ten times and `roll 2d20+5` picks new dice and rolls them. The panel shows the last roll, which dice were kept and the total.
- `seed 42` restarts the rolls from seed 42. Picking new dice also restarts them, so the same seed and dice always give the same rolls.
- `example`, `reset` and `help`.

Limits: 1 to 20 dice with 2 to 100 sides, a modifier between -1000 and +1000, at most 10^15 outcomes (so 7d100 fits and 8d100 does not), and at most 1000000 rolls per seed. Invalid input leaves the previous result in place, and the app makes no network requests.

Worked example: 4d6kh3 rolls four six-sided dice and keeps the highest three. Of the 1296 equally likely rolls, 172 total 13, the most likely total, and the mean is 15869/1296, about 12.24. Plain 2d6 peaks at 7 with 6 of 36 rolls.

The table comes from counting, not sampling: the app places dice on faces from the best face down, and only the first K dice placed count toward the kept total, so each total's count is exact. `test-web.mjs` checks it against brute force over every roll.

## Manifest and platforms

`app.toml` declares `id = "dice-notation-lab"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/dice-notation-lab` (`mode = "adapter"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc` -> `program/dice-notation-lab.wasm`), `roc-web-wasm` (`web/main.roc` -> `web/dice-notation-lab-web.wasm`), `roc-stdio` (`stdio/main.roc` -> `stdio/dice-notation-lab-stdio`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"`)
- **Snapshots:** Semicolon-delimited canonical command strings (for example `seed 42; dice 4d6kh3; roll 2`); `restore` replays them and falls back to `init(0)` on invalid input

## Build and test

From the repository root (remote CI / Fleet runner inside `nix develop ./pkgs/id` is the supported verification path; `core/App.roc` contains 51 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/dice-notation-lab/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/stdio/build.sh
node pkgs/id/apps/dice-notation-lab/test-web.mjs
```
