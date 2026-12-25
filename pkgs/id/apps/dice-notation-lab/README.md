# Dice Notation & Probability Lab

Enter dice notation and see the exact chance of every total, then make seeded rolls that repeat exactly. Every count is a whole number of outcomes, so the table is exact rather than simulated. The lab is also a game: `challenge` plays five rounds of hitting target totals, where the exact table is how you pick your notation.

Commands work the same on every host, and the view ends with a button row (for example `Buttons: [4d6kh3] [roll] [again] [lab] [help]`) whose labels are commands you can also type:

- `4d6kh3` (or `dice 4d6kh3`) shows the range, the mean, the most likely totals and, for up to 40 totals, a row per total with its count and percentage.
- Notation is `NdS`, then optionally `khK` or `klK` to keep the K highest or lowest dice, or `dhK` or `dlK` to drop them, then optionally `+M` or `-M`. Leaving out N means one die, and case does not matter.
- `roll` rolls the dice once, `roll 10` rolls ten times and `roll 2d20+5` picks new dice and rolls them. The panel shows the last roll, which dice were kept and the total.
- `seed 42` restarts the rolls from seed 42. Picking new dice also restarts them, so the same seed and dice always give the same rolls.
- `example`, `reset` and `help`. In a challenge, `example` enters a strong notation for the current round.

## Challenge mode

`challenge` starts a five-round game (it clears the lab dice; `lab` returns to free play at any time). Each round fixes a dice pool and a target total:

| Round | Pool | Target | Suggested notation |
| --- | --- | --- | --- |
| 1 | 4d6 | 13 | `4d6kh3` |
| 2 | 3d8 | 14 | `3d8kh2` |
| 3 | 5d6 | 17 | `5d6kh4` |
| 4 | 2d20 | 15 | `2d20kh1` |
| 5 | 6d6 | 20 | `6d6kh4` |

Enter any keep/drop notation for the round's pool (no modifier — `4d6`, `4d6kh3` and `4d6kl2` are all legal in round 1, `2d20+5` is not), read its exact odds in the table, then `roll`. You get three attempts per round and may change notation between attempts, but the seeded generator runs on, so changing notation never replays the same dice. A round banks its best attempt:

- exact hit: 100 points, the round ends at once, plus 25 points per unused attempt;
- 1 away: 50 points; 2 away: 30 points; 3 away: 10 points; further: 0.

The panel shows the live score (banked plus the current round's best), attempts left and the winning mark. `next` moves on once a round is banked; after round 5 the game ends — win by banking 350 or more — and `again` restarts the challenge from the same seed. The seed is locked during a challenge, and challenge rolls are one at a time; both are refused with a warning that spends no attempt, as are notations for the wrong pool, rolling before choosing notation, and `next` before a round is banked.

Aliases: `play`, `quest`, `start` and `c` for `challenge`; `r` for `roll`; `n` for `next`; `retry` and `a` for `again`; `free` and `l` for `lab`. Snapshots only ever record the canonical names.

Worked example: with seed 42, entering the suggested notation each round hits 13 at once (150 with the bonus), misses round 2, hits 17 on the last attempt (100), misses round 4 and hits 20 at once (150), for a winning 400. Seed 2026 never hits and banks only its best attempts, 190, a loss. Both playthroughs are inline `expect` fixtures.

Limits: 1 to 20 dice with 2 to 100 sides, a modifier between -1000 and +1000, at most 10^15 outcomes (so 7d100 fits and 8d100 does not), and at most 1000000 rolls per seed. Invalid input leaves the previous result in place, and the app makes no network requests.

Worked lab example: 4d6kh3 rolls four six-sided dice and keeps the highest three. Of the 1296 equally likely rolls, 172 total 13, the most likely total, and the mean is 15869/1296, about 12.24. Plain 2d6 peaks at 7 with 6 of 36 rolls.

The table comes from counting, not sampling: the app places dice on faces from the best face down, and only the first K dice placed count toward the kept total, so each total's count is exact. `test-web.mjs` checks it against brute force over every roll.

## Manifest and platforms

`app.toml` declares `id = "dice-notation-lab"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/dice-notation-lab` (`mode = "adapter"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc` -> `program/dice-notation-lab.wasm`), `roc-web-wasm` (`web/main.roc` -> `web/dice-notation-lab-web.wasm`), `roc-stdio` (`stdio/main.roc` -> `stdio/dice-notation-lab-stdio`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"`)
- **Snapshots:** Semicolon-delimited canonical command strings. A plain lab session keeps the compact form it always had (for example `seed 42; dice 4d6kh3; roll 2`), and old snapshots restore exactly as before. Once a challenge begins, the snapshot is its canonical history (for example `seed 42; challenge; dice 4d6kh3; roll; next; ...`), with aliases and notation spellings normalized (`play`, `4D6KH3` and `r` save as `challenge`, `dice 4d6kh3` and `roll`); lab commands after leaving a challenge keep appending to that history. `restore` replays the parts and falls back to `init(0)` on invalid input

## Build and test

From the repository root (remote CI / Fleet runner inside `nix develop ./pkgs/id` is the supported verification path; `core/App.roc` contains 87 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/dice-notation-lab/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/stdio/build.sh
node pkgs/id/apps/dice-notation-lab/test-web.mjs
```
