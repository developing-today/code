# Daily Lexicon

A daily seeded five-letter word and trivia sprint written in pure Roc and built on two shared packages:

- `pkgs/id/packages/id-daily-lexicon/` (`Daily`) — duplicate-aware `G`/`Y`/`.` exact/present/absent grading, 32-word daily rotation, turn lifecycle (`Daily.start` / `Daily.guess`), and replay verification (`Daily.replay`).
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — simultaneous multi-attempt ghost timeline comparing past wins, failures, and abandoned runs with fixed-point playback controls, failure markers, filtering, and canonical `id.replay-overlay/v1` JSON export.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free line-mode design (`<= 78` columns, zero `0x1B` bytes) supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero permissions (`permissions = []`, `purity = "pure"`).

## Host ABI & Platform Contracts

`app.toml` declares `id = "daily-lexicon"`, `name = "Daily Lexicon"`, `version = "0.1.0"`, `primary_genre = "word"`, `genres = ["word", "daily", "replay-overlay"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/daily-lexicon"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/daily-lexicon-web.wasm"`, `purity = "pure"`, and `permissions = []`.

- **Source & WANTS contract:** `game/Game.roc` (59 inline `expect` checks) implements `wants = |_m| "{}"` at `game/Game.roc:1664` (pure; no host clock or capability requests) and delegates `layout` directly to `view`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/daily-lexicon-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Game.stdio_program`

## Features

- **Curated 96-word pool**: The first 32 entries match the daily rotation verbatim; the rest add curated trivia and duplicate-letter stress words. (Pool words are not listed here or previewed in-game: category/difficulty stay hidden until the paid `clue`, so there is no oracle to shop with.)
- **Duplicate-aware feedback**: Wraps `Daily.grade` so exact (`G`) matches reserve target occurrences before misplaced (`Y`) matches are awarded left-to-right from the residual multiset; invalid inputs never consume a turn.
- **Daily & Sprint selectors**: `day <n>` loads UTC daily puzzle `#n` verified by `Daily.replay`; `seed <n>` deterministically re-initializes the session; `sprint [n]` / `next` draws from the 96-word curated pool. Auto `next` skips already-banked words, so it never re-deals an identical practice replay while a fresh word remains in the pool.
- **Trivia clues (`clue`)**: Each word carries a category, difficulty, hidden trivia clue, and post-round fact; solving without revealing the clue earns a `+100` bonus.
- **Hard mode (`hard [on|off]`)**: Locks every revealed `G` position and enforces minimum revealed letter counts (`G` + `Y`) including duplicate requirements, earning a `+150` win bonus.
- **Quarter goal, levels & loss-ease**: A quarter is a race — 5 wins clears it (`QUARTER CLEARED`), 3 losses fails it (`QUARTER LOST`), then a fresh quarter starts, so both win and lose run to completion. Level rises every 2 wins (`+25`/level past 1, capped `+100`) and escalates `sprint`/`next`: pool level 2 draws med/hard words only, 3+ hard only (explicit `sprint <n>` still picks any index). Loss-ease counters the death spiral: each consecutive scored loss drops the sprint pool one tier (max two), and 2+ straight losses grant a mercy second undo. Every view header shows `SCORE:` (total, win-next/round points, level/pool, undos left), `GRADE:` (recent-form grade + next threshold), `GOAL:` (quarter wins/losses, cleared/failed), a state-aware `DANGER:` line (last guess / quarter point / forfeit / mercy / practice), and a verbatim state-aware `Buttons: [...] [...]` row — e.g. `Buttons: [Hint] [Hard On] [Give Up] [Next] [Stats] [Legend] [Help] [Reset]` at round start (`[Hard Off]` when hard is on, `[Undo]` replacing it once a guess is in, `[Hint]` gone once the clue is seen), `Buttons: [Next] [Replay] [Stats] [Legend] [Help] [Reset]` after a round, and replay controls in the replay view. Dead controls for the current state are omitted; every label is an exact command the parser accepts whether pressed, typed in the text box, or sent from a Quake-style terminal.
- **Undo & forfeit**: `undo` takes back the last guess (`-50` win points each, Daily state rebuilt via `Daily.replay`; a mercy second undo after 2+ straight losses); `giveup` ends the round as a loss with the answer revealed. A round counts as started once a guess is graded, the clue is seen, or an undo is spent — abandoning it via `next`/`day`/`sprint` is a forfeit (streak + quarter loss), not a free skip or clue-shop; switching an untouched round is free. Quitting (`giveup`/forfeit) pays `0`: consolation points (best row `10`/G + `5`/Y, capped `+50`) are only for a natural 6-miss loss, so quit-cycling cannot farm score.
- **Exploit guards**: Hard mode must be switched on before the first guess (no late `+150`), duplicate guesses are rejected without using a turn, and `clue` after the round ends is not charged. A word that already banked points (win/loss/giveup/forfeit revealed it) replays as **practice**: `0` pts, streak/quarter/distribution unchanged, `potential_score` `0` — explicit `day <n>`/`sprint <n>` selectors cannot farm a known word for score, streak, or consolation. Fixed-arity commands reject extra arguments (no silent `next please` forfeit), tape delimiters (`:`/`;`) are stripped during canonicalisation so live dispatch and the recorded tape cannot diverge, and at the 240-command tape cap gameplay freezes (only `reset`/`seed <n>`) instead of silently truncating the snapshot. All junk/invalid input — unknown commands, bad arity, invalid/duplicate guesses, hard-mode violations, out-of-range replay speed/filter, empty input — returns `ERROR:` feedback with **zero state change**: only the notice differs, nothing is recorded, and snapshot/records/inspect/score are byte-identical. Junk is never echoed back, so escape bytes or over-long input cannot break the escape-free `<= 78`-column view. Guess feedback reports progress % and warns at 2/1 guesses left; the notice line is shown in every inspect view.
- **Streaks & distribution (`stats`)**: Tracks games played/won/lost, current & best streak, clues used, and a 1–6 guess histogram.
- **Replay overlay (`replay`)**: Archives completed and abandoned rounds as `Overlay.Attempt` timelines (`x` = convergence `%`, `y` = exact `G` count, `state` = `<guess>:<marks>`; labels/causes carry no answer), supporting simultaneous sampling, failure markers, filters (`all`, `wins`, `fails`, `last<1..32>`), seek/step, speed (`25..1600`, validated), and looping.

## Controls

| Command                                                          | Effect                                                                                     |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `<word>` / `guess <word>`                                        | Submit a 5-letter ASCII guess (case-insensitive; use `guess <word>` for reserved verbs)    |
| `clue` / `hint` / `[Hint]`                                       | Reveal the curated trivia clue (forfeits the `+100` no-clue bonus)                         |
| `undo` / `back` / `[Undo]`                                       | Take back last guess (`-50` win points each; mercy 2nd after 2 losses)                     |
| `giveup` / `give up` / `quit` / `[Give Up]`                      | Forfeit round: reveal answer, `+0` pts (no quit farm), streak lost                         |
| `hard [on\|off]` / `[Hard On]` / `[Hard Off]`                    | Toggle hard mode (`+150` win bonus; enforces revealed `G`/`Y` constraints)                 |
| `day <n>`                                                        | Switch to UTC daily puzzle `#n` (started/clued round = forfeit)                            |
| `seed <n>`                                                       | Deterministically re-initialize session from nonnegative integer seed                      |
| `sprint [n]` / `next` / `skip` / `[Next]`                        | Start a round from the 96-word pool (pool-level narrowed, skips banked; started = forfeit) |
| `replay` / `overlay` / `ghosts`                                  | Toggle the `id-replay-overlay` multi-attempt ghost view                                    |
| `replay play\|pause\|toggle\|next\|prev`                         | Control replay playback state and playhead                                                 |
| `replay seek <t>` / `replay step <d>`                            | Jump or step playhead tick (`0..duration`)                                                 |
| `replay speed <25..1600>` / `replay loop on\|off`                | Set playback speed (`x100`) and loop mode                                                  |
| `replay filter all\|wins\|fails\|last<n>`                        | Filter overlaid attempts                                                                   |
| `stats` / `dist` / `score` / `[Stats]`                           | Toggle streak & guess distribution histogram                                               |
| `legend` / `rules` / `[Legend]`, `help` / `menu` / `[Help]`, `?` | Toggle scoring legend or command help                                                      |
| `records`                                                        | Toggle raw JSON export (`stdio_program` and `view`)                                        |
| `reset` / `restart` / `[Reset]`                                  | Reset session for the current seed                                                         |

Plain aliases and `[Button]` labels canonicalise to tape tokens (`hint`→`clue`, `give up`/`quit`/`forfeit`/`surrender`→`giveup`, `back`/`takeback`→`undo`, `skip`/`continue`/`play`→`next`, `restart`→`reset`, `score(s)`→`stats`, `rules`→`legend`, `menu`→`help`, `hardmode`→`hard`) before dispatch/recording, so host button decks, text input, and snapshot tapes all share one vocabulary. Reserved 5-letter verbs can still be guessed via `guess <word>`.

## Scoring

- **Base**: `(7 - guesses) * 100` (`600` for 1/6 down to `100` for 6/6)
- **Hard mode**: `+150`
- **No clue**: `+100`
- **Streak**: `+25` per streak step beyond 1 (capped at `+125`)
- **Level**: `+25` per level past 1 (capped at `+100`; level up every 2 wins)
- **Undo**: `-50` per undo used in the round
- **Natural-loss consolation**: best row `10` per G + `5` per Y, capped at `+50` (quitting pays `0`)
- **Live potential**: header/`records.potential_score` shows points banked if the next guess wins (`0` for practice words)
- **Grade**: `S`/`A`/`B`/`C`/`D`/`F` by average of the **last 5 scored rounds** (`>=650/500/350/200/100`), `-` before any scored game — recent form, so an early losing run never locks `S` away; shown on the `GRADE:` header line (with the next threshold) and in `records.grade`/`grade_avg`/`recent_scores`

## Export & Save Schemas

### `records` JSON

Single compact JSON object containing:

- `app_id`: `"daily-lexicon"`
- `seed`, `day`, `mode`, `round`, `hard_mode`, `clue_revealed`
- `attempts`: guess count in the current round
- `won`: boolean for the current round
- `status`: `"playing" | "won" | "lost"`
- `answer`: `null` while playing, revealed string once won/lost
- `streak`, `max_streak`, `games_played`, `games_won`, `games_lost`, `clues_used`
- `round_score`, `score`, `level`, `pool_level`, `goal_progress` (quarter wins), `quarter_losses`, `quarters_cleared`, `quarters_failed`, `loss_streak`, `recent_scores`, `grade_avg`, `potential_score`, `practice`, `grade`, `undos_used`, `daily_verified`, `guesses`, `distribution`, `overlay_attempts` (new fields are additive)
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `DL1:<seed>:<count>:<tape>` where `<tape>` is semicolon-separated canonical commands (aliases/`[Button]` labels are canonicalised before recording; junk/`ERROR` input is never recorded). The format is unchanged, so legacy tapes still restore: `restore` strictly validates the `DL1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays every entry from `init(seed)`, and accepts an entry only if it records its canonical form (legacy alias spellings like `hint` / `give up` included) or is a legacy recorded junk/error entry that is now an `ERROR` zero-change no-op. A tape holding `reset`/`seed`/`tick` — never recorded by any build — is forged and rejected whole, as is any other malformed input, falling back cleanly to `init(0)`. (The tape is a replay log, not a signed save: anyone can hand-write a tape of winning commands, so it proves reproducibility, not authorship.)

## Verification

From the repository root (remote CI is the supported verification path; `roc test` runs the 59 inline `expect` tests in `game/Game.roc`):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/daily-lexicon/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/daily-lexicon/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/daily-lexicon/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/daily-lexicon/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/daily-lexicon/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/daily-lexicon/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/daily-lexicon/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app daily-lexicon
```

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
