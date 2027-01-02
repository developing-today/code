# Bulls and Cows

A deduction and code-breaking game with difficulty tiers, optional repeat-digit codes, a pure deduction ledger, limited positional hints, par/efficiency scoring, multi-round streak tracking, hotseat play, deterministic seeded daily challenges, last-guess danger warnings, conceding, and tier-climbing after a win.

Each guess is scored with **bulls** (right digit, right position, marked `X`) and **cows** (right digit, wrong position, marked `o`). Scoring is multiset-accurate, so repeated digits are counted accurately when `allow-repeats` is enabled.

## Difficulty Tiers

| Tier      | Digits | Max Guesses     | Par             | Hints | Base Score (unique / repeats) |
| --------- | ------ | --------------- | --------------- | ----- | ----------------------------- |
| `classic` | 4      | 9 (+1 repeats)  | 6 (+1 repeats)  | 2     | 1000 / 1200                   |
| `hard`    | 5      | 11 (+1 repeats) | 8 (+1 repeats)  | 3     | 1500 / 1750                   |
| `master`  | 6      | 13 (+1 repeats) | 10 (+1 repeats) | 4     | 2200 / 2500                   |

## Play & Commands

Commands are case-insensitive and invalid input is rejected without consuming a turn or mutating state:

- `<digits>` (or `guess <digits>`) — Submit a guess matching the active code length and repeat policy (for example, `1234` in Classic). Spaces and hyphens inside a typed code are canonicalised away, so `35 72`, `35-72`, and `3572` are the same guess (likewise for `set`).
- `hint` — Reveal one unrevealed digit at its exact position (prefers positions not yet matched as a bull in previous guesses). Costs `150` pts and is limited by the tier's hint budget.
- `undo` — Take the last guess back, at `-75` pts on a win. The status line always quotes the win-next potential, so the cost of undoing (or hinting) is visible before you pay it.
- `concede` (or `give up`, `surrender`) — Give up the round: the code is revealed and it counts as a loss (streak reset, round played) even with no guesses made, so peeking then conceding cannot preserve a streak. `next` afterwards does not count it twice, and `reset` afterwards is an unscored replay of the revealed code. Hotseat/replay concedes are unscored.
- `climb` (or `level up`, `harder`) — After a win, escalate one rung — `classic` → `hard` → `master` → `master` with repeat digits (the top rung) — dealing a fresh code at the harder tier with your streak (and its growing bonus) intact. Refused mid-round, after a loss, and at the top rung; the win screen names the next rung.
- `next` (or `new`) — Deal a fresh round while preserving session stats (`streak`, `best_streak`, `rounds_won`, `rounds_played`, `total_score`). Forfeiting an in-progress round that already has guesses resets the active streak — the same forfeit applies to `mode`, `daily`, `repeats`, and `set` switches mid-round, and mode/repeats switches deal a fresh secret so switching back cannot reuse a known code.
- `reset` — Restart the current round with the same secret (seeded, daily, or hotseat). Resetting after a round has finished marks it `[REPLAY]` so replaying a revealed code cannot farm streak or score.
- `set <code>` — Hotseat mode: let another player choose a valid secret for the current mode and repeat policy. Custom rounds are unscored (no score, streak, or rounds-won credit), since the setter knows the code.
- `mode classic|hard|master` (or `classic`, `hard`, `master`) — Switch difficulty tier and start a fresh round.
- `repeats on|off` / `allow-repeats on|off` (or bare `repeats` / `allow-repeats` to toggle) — Toggle repeated digits in codes and guesses.
- `daily [YYYY-MM-DD|YYYYMMDD]` — Start the deterministic daily challenge for the given date (or a seed-derived date when omitted) using the active mode and repeat setting.

## Deduction Ledger & Privacy

- After each guess, the board displays a tabular history (`#`, `Guess`, `Bulls`, `Cows`, `Marks`) and a pure **deduction ledger** tracking confirmed (`+`), possible (`?`), and eliminated (`X`) digits with counts that always sum to 10.
- The status line warns as the endgame closes in: past par it quotes the `-90` pts per extra guess, at two guesses left it warns explicitly, and the final guess is flagged `!! LAST GUESS !!` (naming the streak at stake when there is one).
- The ledger derives solely from your guesses, their bull/cow scores, and explicitly requested `hint` positions — it never peeks at unrevealed secret digits.
- Unrevealed secret digits never appear in `view`, `layout`, or `records` while a round is in progress. The full code is revealed only when the round ends.

## Scoring & Ratings

Winning a non-replay, non-custom round earns:

- Tier base score (higher when repeat digits are enabled)
- `+120` pts per guess under par, or `-90` pts per guess over par
- `-150` pts per hint used, `-75` pts per undo
- Streak bonus: `+75` pts per consecutive win after the first (capped at `+375`)
- Minimum win score floor: `100` pts

Ratings: `MIRACLE` (1 guess), `MASTERMIND` (2+ under par), `ON PAR`, `SOLID` (within 2 over par), `CLUTCH` (3+ over par). The session also carries a grade from scored rounds (`S` needs 3+ rounds at 90%+ wins; then `A`/`B`/`C`/`D`/`F` at 75/60/40/20%), shown on the win/loss screen and in `records` (with `conceded` and `guesses_left`).

## Seeds & Snapshots

- Classic seed `0` deals `3572` via the stream `(61 * rng + 1723) mod 10000` over the shrinking digit pool `0–9` (exact compatibility with the original game).
- Snapshots use the validated `B2|...` format covering mode, repeat policy, seed, round number, daily date, secret, guesses, hints, session stats, undos, and the conceded flag. Earlier 17-field (pre-undo) and 18-field (pre-concede) `B2` snapshots and legacy `B1s...` / `B1c...` snapshots continue to restore cleanly, each canonical-checked exactly; malformed or tampered snapshots (including a forged conceded win) fall back to `init(0)`.

## Platforms and build

`app.toml` declares `id = "bulls-and-cows"` (`name = "Bulls and Cows"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/bulls-and-cows"`) and supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/bulls-and-cows-web.wasm"`. `game/Game.roc:744` emits `wants = |_m| "{}"` and `game/Game.roc` contains 59 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`app.toml` declares `id = "bulls-and-cows"` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/bulls-and-cows"`) and supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/bulls-and-cows-web.wasm"`. `game/Game.roc` emits `wants = |_m| "{}"` and contains 59 inline `expect` tests.

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:72`) targeting the Wasm32
  8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/bulls-and-cows-web.wasm`) targeting the Web Wasm
  ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native
  `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:744` returns `"{}"` (no live host
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in `app.toml` under the host capability contract in
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (59 inline `expect` checks in `game/Game.roc`).

## Manifest (`app.toml`) Audit

Line-by-line audit of `app.toml` against `game/Game.roc`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` at `54eb23d203afb11c34ea711ae79a85d5a04699fc` (`2027-01-01T06:10:07Z`): **zero drift**.

| Manifest Field                              | Declared Value                                                                                                        | Source Verification                                                                                                                              | Status |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------ |
| `[app].id` / `name` / `version`             | `"bulls-and-cows"` / `"Bulls and Cows"` / `"0.1.0"`                                                                   | `game/Game.roc:917` emits `"app_id":"bulls-and-cows"`                                                                                            | Match  |
| `[app].primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "logic"]`                                                                                    | Matches code-breaking puzzle gameplay in `game/Game.roc`                                                                                         | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                          | `program/main.roc:10` binds `Game.program` (`game/Game.roc:62`, `L72`)                                                                           | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/bulls-and-cows"`                                                                                     | `web/main.roc:10` binds `Game.program`; route matches `app.id`                                                                                   | Match  |
| `[platforms].supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`); `Game.stdio_program` at `game/Game.roc:74`, `L79` | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                                     | Text-first board and line commands in `game/Game.roc` (1,402 lines, 59 `expect` tests)                                                           | Match  |
| `[platforms].wasm_bundle`                   | `"web/bulls-and-cows-web.wasm"`                                                                                       | `web/build.sh:9` invokes `build-midway.sh` emitting `web/bulls-and-cows-web.wasm`                                                                | Match  |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                                       | `game/Game.roc:743-744` `wants` returns `"{}"` (no host capabilities requested)                                                                  | Match  |
