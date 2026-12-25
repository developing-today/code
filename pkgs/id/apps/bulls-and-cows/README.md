# Bulls and Cows

A deduction and code-breaking game with difficulty tiers, optional repeat-digit codes, a pure deduction ledger, limited positional hints, par/efficiency scoring, multi-round streak tracking, hotseat play, and deterministic seeded daily challenges.

Each guess is scored with **bulls** (right digit, right position, marked `X`) and **cows** (right digit, wrong position, marked `o`). Scoring is multiset-accurate, so repeated digits are counted accurately when `allow-repeats` is enabled.

## Difficulty Tiers

| Tier      | Digits | Max Guesses     | Par             | Hints | Base Score (unique / repeats) |
| --------- | ------ | --------------- | --------------- | ----- | ----------------------------- |
| `classic` | 4      | 9 (+1 repeats) | 6 (+1 repeats)  | 2     | 1000 / 1200                   |
| `hard`    | 5      | 11 (+1 repeats) | 8 (+1 repeats)  | 3     | 1500 / 1750                   |
| `master`  | 6      | 13 (+1 repeats) | 10 (+1 repeats) | 4     | 2200 / 2500                   |

## Play & Commands

Commands are case-insensitive and invalid input is rejected without consuming a turn or mutating state:

- `<digits>` — Submit a guess matching the active code length and repeat policy (for example, `1234` in Classic).
- `hint` — Reveal one unrevealed digit at its exact position (prefers positions not yet matched as a bull in previous guesses). Costs `150` pts and is limited by the tier's hint budget.
- `next` (or `new`) — Deal a fresh round while preserving session stats (`streak`, `best_streak`, `rounds_won`, `rounds_played`, `total_score`). Forfeiting an in-progress round that already has guesses resets the active streak — the same forfeit applies to `mode`, `daily`, `repeats`, and `set` switches mid-round, and mode/repeats switches deal a fresh secret so switching back cannot reuse a known code.
- `reset` — Restart the current round with the same secret (seeded, daily, or hotseat). Resetting after a round has finished marks it `[REPLAY]` so replaying a revealed code cannot farm streak or score.
- `set <code>` — Hotseat mode: let another player choose a valid secret for the current mode and repeat policy. Custom rounds are unscored (no score, streak, or rounds-won credit), since the setter knows the code.
- `mode classic|hard|master` (or `classic`, `hard`, `master`) — Switch difficulty tier and start a fresh round.
- `repeats on|off` / `allow-repeats on|off` (or bare `repeats` / `allow-repeats` to toggle) — Toggle repeated digits in codes and guesses.
- `daily [YYYY-MM-DD|YYYYMMDD]` — Start the deterministic daily challenge for the given date (or a seed-derived date when omitted) using the active mode and repeat setting.

## Deduction Ledger & Privacy

- After each guess, the board displays a tabular history (`#`, `Guess`, `Bulls`, `Cows`, `Marks`) and a pure **deduction ledger** tracking confirmed (`+`), possible (`?`), and eliminated (`X`) digits with counts that always sum to 10.
- The ledger derives solely from your guesses, their bull/cow scores, and explicitly requested `hint` positions — it never peeks at unrevealed secret digits.
- Unrevealed secret digits never appear in `view`, `layout`, or `records` while a round is in progress. The full code is revealed only when the round ends.

## Scoring & Ratings

Winning a non-replay, non-custom round earns:

- Tier base score (higher when repeat digits are enabled)
- `+120` pts per guess under par, or `-90` pts per guess over par
- `-150` pts per hint used
- Streak bonus: `+75` pts per consecutive win after the first (capped at `+375`)
- Minimum win score floor: `100` pts

Ratings: `MIRACLE` (1 guess), `MASTERMIND` (2+ under par), `ON PAR`, `SOLID` (within 2 over par), `CLUTCH` (3+ over par).

## Seeds & Snapshots

- Classic seed `0` deals `3572` via the stream `(61 * rng + 1723) mod 10000` over the shrinking digit pool `0–9` (exact compatibility with the original game).
- Snapshots use the validated `B2|...` format covering mode, repeat policy, seed, round number, daily date, secret, guesses, hints, and session stats. Legacy `B1s...` / `B1c...` snapshots continue to restore cleanly; malformed or tampered snapshots fall back to `init(0)`.

## Platforms and build

`app.toml` declares `id = "bulls-and-cows"` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/bulls-and-cows"`) and supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/bulls-and-cows-web.wasm"`. `game/Game.roc` emits `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and contains 44 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
