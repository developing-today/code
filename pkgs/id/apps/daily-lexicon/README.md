# Daily Lexicon

A daily seeded five-letter word and trivia sprint written in pure Roc and built on two shared packages:

- `pkgs/id/packages/id-daily-lexicon/` (`Daily`) — duplicate-aware `G`/`Y`/`.` exact/present/absent grading, 32-word daily rotation (`Daily.solution(day)`), turn lifecycle (`Daily.start` / `Daily.guess`), and replay verification (`Daily.replay`).
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — simultaneous multi-attempt ghost timeline comparing past wins, failures, and abandoned runs with fixed-point playback controls, failure markers, filtering, and canonical `id.replay-overlay/v1` JSON export.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free line-mode design (`<= 78` columns, zero `0x1B` bytes) supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero permissions (`permissions = []`, `purity = "pure"`).

## Manifest & Capabilities

`app.toml` declares app ID `daily-lexicon` (`name = "Daily Lexicon"`, `version = "0.1.0"`, `primary_genre = "word"`, `genres = ["word", "daily", "replay-overlay"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/daily-lexicon` (`mode = "adapter"`, `wasm_bundle = "web/daily-lexicon-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` envelope `{"v":1,"subscribe":[],"requests":[]}`.

## Features

- **Curated 96-word pool**: Indices `0..31` match `Daily.solution(0..31)` verbatim; indices `32..95` add curated trivia and duplicate-letter stress words (`cacao`, `cocoa`, `civic`, `eerie`, `fluff`, `kayak`, `level`, `llama`, `mimic`, `radar`, `rotor`, etc.).
- **Duplicate-aware feedback**: Wraps `Daily.grade` so exact (`G`) matches reserve target occurrences before misplaced (`Y`) matches are awarded left-to-right from the residual multiset; invalid inputs never consume a turn.
- **Daily & Sprint selectors**: the seeded daily and random `sprint` / `next` (96-word curated pool, index not shown) are scored; picked `day <n>` (UTC daily puzzle `#n`, verified by `Daily.replay`) and `sprint <n>` rounds are unscored practice. `seed <n>` deterministically re-initializes the session.
- **Trivia clues (`clue`)**: Each word carries a category, difficulty, hidden trivia clue, and post-round fact; solving without revealing the clue earns a `+100` bonus.
- **Guesses**: must be in the word list (96 answers + ~740 common guesses); non-words and repeats are rejected without using a turn.
- **Practice rounds**: picked `day <n>`/`sprint <n>` rounds are unscored, and a word that already banked points (win/loss/giveup/forfeit revealed it) also replays as practice — wins, losses, `giveup`, and abandoning them touch no score, streak, games/distribution/clue stats, level/quarter progress, or consolation (`potential_score` `0`). The header shows `PRACTICE unscored` and `records.practice` is `true`.
- **Hard mode (`hard [on|off]`)**: locks once guessing starts (undoing the first guess does not reopen it). Locks every revealed `G` position and enforces minimum revealed letter counts (`G` + `Y`) including duplicate requirements, earning a `+150` win bonus.
- **Quarter goal & levels**: Win 5 scored rounds to clear a quarter (`QUARTER CLEARED`, then chase the next). Level rises every 2 scored wins (`+25`/level past 1, capped `+100`) and escalates `sprint`/`next`: Level 2 draws med/hard words only, Level 3+ hard only (explicit `sprint <n>` still picks any index). Every view header shows `GOAL` progress, level, live win-next potential points, undos left, session grade, a state-aware `DANGER:` line (last guess / forfeit / streak at risk / practice), and a verbatim state-aware `Buttons: [...] [...]` row — e.g. `Buttons: [Hint] [Hard] [Give Up] [Next] [Stats] [Help] [Reset]` at round start, `[Undo]` replacing `[Hard]` once a guess is in, `Buttons: [Next] [Replay] [Stats] [Help] [Reset]` after a round, and replay controls in the replay view. Dead controls for the current state are omitted; every label is an exact command the parser accepts whether pressed, typed in the text box, or sent from a terminal.
- **Undo & forfeit**: `undo` takes back the last guess once per round (`-50` win points in scored rounds, Daily state rebuilt via `Daily.replay`); `giveup` ends the round as a loss with the answer revealed. Abandoning a started scored round via `next`/`day`/`sprint` is likewise a forfeit (streak lost), not a free skip; switching before any guess is free, and abandoning a practice round costs nothing. Scored losses/forfeits bank consolation points (best row `10`/G + `5`/Y, capped `+50`).
- **Exploit guards**: Hard mode must be switched on before the first guess (no late `+150`), non-word and duplicate guesses are rejected without using a turn, picked day/sprint rounds are unscored practice, abandoned/incomplete overlay attempts hide the answer and its day/sprint index, and `clue` after the round ends is not charged. A word that already banked points (win/loss/giveup/forfeit revealed it) replays as **practice**: `0` pts, streak/quarter/distribution unchanged, `potential_score` `0` — explicit `day <n>`/`sprint <n>` selectors cannot farm a known word for score, streak, or consolation. Fixed-arity commands reject extra arguments with a usage notice (no silent `next please` forfeit), tape delimiters (`:`/`;`) are stripped during canonicalisation so live dispatch and the recorded tape cannot diverge, and at the 240-command tape cap gameplay freezes with a notice (only `reset`/`seed <n>`) instead of silently truncating the snapshot. Guess feedback reports progress % and warns at 2/1 guesses left; the notice line is shown in every inspect view.
- **Streaks & distribution (`stats`)**: Tracks games played/won/lost, current & best streak, clues used, and a 1–6 guess histogram.
- **Replay overlay (`replay`)**: Archives completed and abandoned rounds as `Overlay.Attempt` timelines (`x` = convergence `%`, `y` = exact `G` count, `state` = `<word>:<marks>`), supporting simultaneous sampling, failure markers, filters (`all`, `wins`, `fails`, `last<n>`), seek/step, speed (`25..1600`), and looping.

## Controls

| Command                                           | Effect                                                                                  |
| ------------------------------------------------- | --------------------------------------------------------------------------------------- |
| `<word>` / `guess <word>`                         | Submit a word-list guess (case-insensitive; `guess <word>` for reserved verbs)         |
| `clue` / `hint` / `[Hint]`                        | Reveal the curated trivia clue (forfeits the `+100` no-clue bonus)                      |
| `undo` / `back` / `[Undo]`                        | Take back last guess (1 per round, `-50` scored win points)                            |
| `giveup` / `give up` / `quit` / `[Give Up]`       | Forfeit round: reveal answer (scored: consolation points, streak lost)                 |
| `hard [on\|off]`                                  | Hard mode (`+150`; enforces `G`/`Y` constraints; locks once guessing starts)           |
| `day <n>`                                         | Practice UTC daily puzzle `#n` (unscored)                                                |
| `seed <n>`                                        | Deterministically re-initialize session from nonnegative integer seed                   |
| `sprint` / `next` / `skip` / `[Next]`             | Scored sprint from the 96-word pool (level-narrowed; started scored round = forfeit)    |
| `sprint <n>`                                      | Practice sprint `#n` (unscored, any index)                                              |
| `replay` / `overlay` / `ghosts`                   | Toggle the `id-replay-overlay` multi-attempt ghost view                                 |
| `replay play\|pause\|toggle\|next\|prev`          | Control replay playback state and playhead                                              |
| `replay seek <t>` / `replay step <d>`             | Jump or step playhead tick (`0..duration`)                                              |
| `replay speed <25..1600>` / `replay loop on\|off` | Set playback speed (`x100`) and loop mode                                               |
| `replay filter all\|wins\|fails\|last<n>`         | Filter overlaid attempts                                                                |
| `stats` / `dist` / `score` / `[Stats]`            | Toggle streak & guess distribution histogram                                            |
| `legend` / `rules`, `help` / `menu` / `[Help]`, `?` | Toggle scoring legend or command help                                                 |
| `records`                                         | Toggle raw JSON export (`stdio_program` and `view`)                                     |
| `reset` / `restart` / `[Reset]`                   | Reset session for the current seed                                                      |

Plain aliases and `[Button]` labels canonicalise to tape tokens (`hint`→`clue`, `give up`/`quit`/`forfeit`/`surrender`→`giveup`, `back`/`takeback`→`undo`, `skip`/`continue`/`play`→`next`, `restart`→`reset`, `score(s)`→`stats`, `rules`→`legend`, `menu`→`help`, `hardmode`→`hard`) before dispatch/recording, so host button decks, text input, and snapshot tapes all share one vocabulary. Reserved 5-letter verbs can still be guessed via `guess <word>`.

## Scoring

- **Base**: `(7 - guesses) * 100` (`600` for 1/6 down to `100` for 6/6)
- **Hard mode**: `+150`
- **No clue**: `+100`
- **Streak**: `+25` per streak step beyond 1 (capped at `+125`)
- **Level**: `+25` per level past 1 (capped at `+100`; level up every 2 wins)
- **Undo**: `-50` if the round's undo was used
- **Loss/forfeit consolation**: best row `10` per G + `5` per Y, capped at `+50`
- **Live potential**: header/`records.potential_score` shows points banked if the next guess wins (`0` in practice rounds)
- **Practice**: picked `day <n>`/`sprint <n>` rounds score `0` and do not move streak, stats, level, or quarter progress
- **Live potential**: header/`records.potential_score` shows points banked if the next guess wins (`0` for practice words)
- **Grade**: `S`/`A`/`B`/`C`/`D`/`F` by average banked points per scored game (`>=650/500/350/200/100`), `-` before any scored game; shown in the header and `records.grade`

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
- `round_score`, `score`, `level`, `goal_progress`, `quarters_cleared`, `potential_score`, `practice`, `grade`, `undos_used`, `daily_verified`, `guesses`, `distribution`, `overlay_attempts`
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `DL1:<seed>:<count>:<tape>` where `<tape>` is semicolon-separated canonical commands (aliases/`[Button]` labels are canonicalised before recording). `restore` strictly validates the `DL1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays every command from `init(seed)`, and verifies the replayed snapshot equals the raw tape or its canonicalised form — so legacy tapes holding an alias spelling (e.g. `hint`, `give up`) still restore. Any malformed or tampered input falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/daily-lexicon/game/main.roc
roc check pkgs/id/apps/daily-lexicon/program/main.roc
roc check pkgs/id/apps/daily-lexicon/web/main.roc
roc check pkgs/id/apps/daily-lexicon/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app daily-lexicon
```
