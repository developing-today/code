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
- **Daily & Sprint selectors**: `day <n>` loads UTC daily puzzle `#n` verified by `Daily.replay`; `seed <n>` deterministically re-initializes the session; `sprint [n]` / `next` cycles through the 96-word curated pool.
- **Trivia clues (`clue`)**: Each word carries a category, difficulty, hidden trivia clue, and post-round fact; solving without revealing the clue earns a `+100` bonus.
- **Hard mode (`hard [on|off]`)**: Locks every revealed `G` position and enforces minimum revealed letter counts (`G` + `Y`) including duplicate requirements, earning a `+150` win bonus.
- **Streaks & distribution (`stats`)**: Tracks games played/won/lost, current & best streak, clues used, and a 1–6 guess histogram.
- **Replay overlay (`replay`)**: Archives completed and abandoned rounds as `Overlay.Attempt` timelines (`x` = convergence `%`, `y` = exact `G` count, `state` = `<word>:<marks>`), supporting simultaneous sampling, failure markers, filters (`all`, `wins`, `fails`, `last<n>`), seek/step, speed (`25..1600`), and looping.

## Controls

| Command                                           | Effect                                                                                  |
| ------------------------------------------------- | --------------------------------------------------------------------------------------- |
| `<word>` / `guess <word>`                         | Submit a 5-letter ASCII guess (case-insensitive; use `guess <word>` for reserved verbs) |
| `clue` / `hint`                                   | Reveal the curated trivia clue (forfeits the `+100` no-clue bonus)                      |
| `hard [on\|off]`                                  | Toggle hard mode (`+150` win bonus; enforces revealed `G`/`Y` constraints)              |
| `day <n>`                                         | Switch to UTC daily puzzle `#n` (`Daily.solution(n)`)                                   |
| `seed <n>`                                        | Deterministically re-initialize session from nonnegative integer seed                   |
| `sprint [n]` / `next`                             | Start a round from the 96-word curated pool                                             |
| `replay` / `overlay` / `ghosts`                   | Toggle the `id-replay-overlay` multi-attempt ghost view                                 |
| `replay play\|pause\|toggle\|next\|prev`          | Control replay playback state and playhead                                              |
| `replay seek <t>` / `replay step <d>`             | Jump or step playhead tick (`0..duration`)                                              |
| `replay speed <25..1600>` / `replay loop on\|off` | Set playback speed (`x100`) and loop mode                                               |
| `replay filter all\|wins\|fails\|last<n>`         | Filter overlaid attempts                                                                |
| `stats` / `dist`                                  | Toggle streak & guess distribution histogram                                            |
| `legend` / `help` / `?`                           | Toggle scoring legend or command help                                                   |
| `records`                                         | Toggle raw JSON export (`stdio_program` and `view`)                                     |
| `reset`                                           | Reset session for the current seed                                                      |

## Scoring

- **Base**: `(7 - guesses) * 100` (`600` for 1/6 down to `100` for 6/6)
- **Hard mode**: `+150`
- **No clue**: `+100`
- **Streak**: `+25` per streak step beyond 1 (capped at `+125`)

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
- `round_score`, `score`, `daily_verified`, `guesses`, `distribution`, `overlay_attempts`
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `DL1:<seed>:<count>:<tape>` where `<tape>` is semicolon-separated normalized commands. `restore` strictly validates the `DL1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays every command from `init(seed)`, and verifies `snapshot(replayed) == raw`. Any malformed or tampered input falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/daily-lexicon/game/main.roc
roc check pkgs/id/apps/daily-lexicon/program/main.roc
roc check pkgs/id/apps/daily-lexicon/web/main.roc
roc check pkgs/id/apps/daily-lexicon/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app daily-lexicon
```
