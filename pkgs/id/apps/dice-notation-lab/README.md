# Dice Notation & Probability Lab

Enter dice notation and see the exact chance of every total, then make seeded rolls that repeat exactly. Every count is a whole number of outcomes, so the table is exact rather than simulated. The lab is also a game: `challenge` plays five rounds of hitting target totals, where the exact table is how you pick your notation.

Commands work the same on every host, and the view ends with a state-aware button row (for example `Buttons: [4d6] [hint] [again] [lab] [help]` at the start of a challenge, then `Buttons: [roll] [4d6] [hint] [again] [lab] [help]` once notation is chosen) whose labels are commands you can also type. Case and brackets do not matter: `[CHALLENGE]`, `Challenge` and `challenge` are the same command, and only the canonical name is ever saved. Unknown or malformed commands are refused with a loud `ERROR:` message saying what was wrong, and change nothing (no attempt spent, generator unmoved, debt/tier untouched).

- `4d6kh3` (or `dice 4d6kh3`) shows the range, the mean, the most likely totals and, for up to 40 totals, a row per total with its count and percentage.
- Notation is `NdS`, then optionally `khK` or `klK` to keep the K highest or lowest dice, or `dhK` or `dlK` to drop them, then optionally `+M` or `-M`. Leaving out N means one die, and case does not matter.
- `roll` rolls the dice once, `roll 10` rolls ten times and `roll 2d20+5` picks new dice and rolls them. The panel shows the last roll, which dice were kept and the total.
- `seed 42` restarts the rolls from seed 42. Picking new dice also restarts them, so the same seed and dice always give the same rolls.
- `example`, `reset` and `help`. In a challenge, `example` enters the round's plain pool notation. `hint` is the one oracle: it names the keep/drop notation with the highest expected points for the target, but it is capped at two per run, costs 30 debt each (deducted from the net score and grade), and never picks the dice for you. `reset` preserves the setup: in a challenge it is a rematch with a fresh roll sequence (quitting a started run via `again`/`reset`/`lab` adds 25 debt), in the lab it keeps the dice and seed and clears the rolls. Debt survives `again`/`reset`/`lab`/seed changes and snapshot restore, and is settled only when a run finishes.

## Challenge mode

`challenge` starts a five-round game (it clears the lab dice; `lab` returns to free play at any time). Each round fixes a dice pool and a target total:

| Round | Pool | Target |
| ----- | ---- | ------ |
| 1     | 4d6  | 13     |
| 2     | 3d8  | 14     |
| 3     | 5d6  | 17     |
| 4     | 2d20 | 15     |
| 5     | 6d6  | 20     |

Enter any keep/drop notation for the round's pool (no modifier — `4d6`, `4d6kh3` and `4d6kl2` are all legal in round 1, `2d20+5` is not), read its exact odds in the table, then `roll`. You get three attempts per round and may change notation between attempts, but the seeded generator runs on, so changing notation never replays the same dice. A round banks its best attempt:

- exact hit: 100 points, the round ends at once, plus 25 points per unused attempt;
- 1 away: 50 points; 2 away: 30 points; 3 away: 10 points; further: 0.

The panel opens with `GOAL:`, `DANGER:`, `SCORE:` (live net: banked plus round best minus debt) and `GRADE:` (projected, S-F) lines. `next` moves on once a round is banked. The challenge ends after round 5 — or earlier, the moment even perfect remaining rounds (150 each) cannot reach the mark net of debt. Tier 1 is the original game: grade S at 600+, A at 500+, B at 425+, C at 350+ (the win), D at 250+, otherwise F. Winning raises the tier for the next run (+25 on the mark and every grade band, capped at tier 7 / 500); losing lowers it (−25, floored at tier 0 / 325), whether you leave via `again` or `lab`. `again` (or `rematch`, or `reset`) restarts the challenge, but each run in a history shifts the generator, so a rematch never replays memorised dice; the challenge generator also starts from a shifted seed, so rolling the same dice in the lab first cannot preview the challenge sequence. The seed is locked during a challenge, and challenge rolls are one at a time; both are refused with a warning that spends no attempt, as are notations for the wrong pool, rolling before choosing notation, and `next` before a round is banked.

Aliases: `play`, `quest`, `start` and `c` for `challenge`; `r` for `roll`; `n` for `next`; `retry`, `rematch` and `a` for `again`; `free` and `l` for `lab`; `restart` for `reset`. Snapshots only ever record the canonical names.

Limits: 1 to 20 dice with 2 to 100 sides, a modifier between -1000 and +1000, at most 10^15 outcomes (so 7d100 fits and 8d100 does not), and at most 1000000 rolls per seed. Invalid input leaves the previous result in place, and the app makes no network requests.

Worked lab example: 4d6kh3 rolls four six-sided dice and keeps the highest three. Of the 1296 equally likely rolls, 172 total 13, the most likely total, and the mean is 15869/1296, about 12.24. Plain 2d6 peaks at 7 with 6 of 36 rolls.

The table comes from counting, not sampling: the app places dice on faces from the best face down, and only the first K dice placed count toward the kept total, so each total's count is exact. `test-web.mjs` checks it against brute force over every roll.

## Manifest and platforms

[`app.toml`](app.toml) declares `id = "dice-notation-lab"`, `name = "Dice Notation & Probability Lab"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "calculator"]`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/dice-notation-lab` (`mode = "adapter"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc` -> `program/dice-notation-lab.wasm`), `roc-web-wasm` (`web/main.roc` -> `web/dice-notation-lab-web.wasm`), `roc-stdio` (`stdio/main.roc` -> `stdio/dice-notation-lab-stdio`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc:35-36` implements `wants = |_model| "{}"`)
- **Snapshots:** Semicolon-delimited canonical command strings. A plain lab session keeps the compact form it always had (for example `seed 42; dice 4d6kh3; roll 2`), and old lab snapshots restore exactly as before (an old challenge history replays the same commands, but its rolls now come from the shifted challenge generator). Once a challenge begins, the snapshot is its canonical history (for example `seed 42; challenge; dice 4d6kh3; roll; next; ...`), with aliases and notation spellings normalized (`play`, `4D6KH3` and `r` save as `challenge`, `dice 4d6kh3` and `roll`); lab commands after leaving a challenge keep appending to that history. A plain lab/first-run snapshot is byte-identical to the legacy form; once debt, tier or run count carry state, an additive `; check N` token seals the history, so deleting a `hint`/`again` part or altering the token makes `restore` fall back to `init(0)` instead of forging a cleaner state (legacy snapshots without the token still replay as before). `restore` replays the parts and falls back to `init(0)` on invalid input; a snapshot carries no score field, so replaying one cannot forge a result

## Build and test

From the repository root (remote CI / Fleet runner inside `nix develop ./pkgs/id` is the supported verification path; `core/App.roc` contains 139 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/dice-notation-lab/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/dice-notation-lab/stdio/build.sh
node pkgs/id/apps/dice-notation-lab/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app dice-notation-lab
```

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:21`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:21`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:28`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` protocol ([`core/App.roc`](core/App.roc), lines `35-36`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
