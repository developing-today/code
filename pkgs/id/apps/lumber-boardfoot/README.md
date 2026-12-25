# Lumber Board-Foot

Work out board feet and cost for lumber, and how many deck boards cover a width. A nominal 2×6 that is 8 feet long is 2 × 6 × 8 / 12 = 8 board feet; ten of them at $4.50 a board foot cost $360.00. A 4 m by 3 m deck of 140 mm boards with 5 mm gaps takes 21 boards, 84 m of decking, and the boards cover 3.04 m, so 40 mm comes off the last one.

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "lumber-boardfoot"`, `name = "Lumber Board-Foot"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/lumber-boardfoot"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lumber-boardfoot-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (no network or filesystem access; matches `wants = |_model| "{}"` in `core/App.roc`, covered by 41 inline `expect` tests)
- **Build & test:** `roc test apps/lumber-boardfoot/core/main.roc`, `program/build.sh` (`program/lumber-boardfoot.wasm`), `web/build.sh` (`web/lumber-boardfoot-web.wasm`), `stdio/build.sh` (`stdio/lumber-boardfoot-stdio`), and `node apps/lumber-boardfoot/test-web.mjs`

## Commands & Input Limits

Commands are single-line inputs up to **160 UTF-8 bytes** (`Commands.read(raw, 160)`) and are **case-insensitive** (canonicalized to lowercase before dispatch, so buttons, text box and terminal drive the same commands). Multi-line input, oversized input, unknown/empty commands, extra words after a stand-alone verb (e.g. `quit now`), or out-of-range arguments set `ok = false`, say why, and preserve the previous result.

- `board <thickness> <width> <length> [count] [price]` — computes board feet per board, optional total board feet for `count` boards, and optional total cost at `price` per board foot (for example, `board 2 6 8` or `board 2 6 8 10 4.50`). Pass plain decimals for `price` (no leading `$` or commas).
- `deck <length> <width> <board_width_mm> <gap_mm>` — computes board count, total linear metres of decking, and edge fit for a deck (for example, `deck 4 3 140 5`).
- `example` — runs `board 2 6 8` (`8 board feet per board`); paused mid-job like the calculator, so it can neither clear nor answer a running job.
- `reset` — resets to the initial empty state (`init(0)`) with a notice saying calculator and campaign were cleared.
- `help` — displays usage guidance while keeping the current result.
- Challenge commands (`play`, `answer`, `hint`, `undo`, `next`, `quit`, `+`/`-`) are described under [Challenge Campaign](#challenge-campaign) below.

## Ranges, Formulas & Rounding

- **Board inputs:** thickness `0.01`–`24` inches (up to 2 decimals), width `0.01`–`48` inches (up to 2 decimals), length `0.01`–`100` feet (up to 2 decimals), whole-number count `1`–`10000` (defaults to `1`), and price `0.01`–`1000` per board foot (up to 2 decimals).
- **Board arithmetic:** All arithmetic uses integers (`U64`). Per-board feet round `thickness × width × length / 12` half up to the hundredth; total board feet round `thickness × width × length × count / 12` half up to the hundredth from the unrounded product; total cost multiplies that rounded total by `price` and rounds half up to the cent.
- **Deck inputs:** length and width `0.01`–`999.99` metres (up to 2 decimals), whole-millimetre board width `1`–`1000` mm, and whole-millimetre gap `0`–`100` mm.
- **Deck layout & edge outcomes:** Boards run along the deck's length. With `span = width_m × 1000` mm, the board count is `ceil(span / (board_width_mm + gap_mm))` and the actual coverage across the width is `covered = boards × board_width_mm + (boards - 1) × gap_mm`. Depending on `covered` vs `span`, the final line reports an exact fit, a trim off the last board (`covered > span`), or a remaining gap at the edge (`covered < span`, up to `gap_mm`, e.g. `deck 2.5 1.45 140 5` covers `1.445 m` and leaves a `5 mm` edge gap).

## Challenge Campaign

An 8-job arcade campaign over the same lumber math. Every job wants one exact whole-number answer — too low falls short, too high overshoots:

| Job | Prompt | Answer |
| --- | --- | --- |
| 1 | One 2x6 board, 8 feet long — board feet? | 8 (2×6×8/12) |
| 2 | One 2x8 board, 12 feet long — board feet? | 16 (2×8×12/12) |
| 3 | 10 boards, each 2x6 and 8 feet — total board feet? | 80 (10×8) |
| 4 | Those 10 boards at $4.50 per board foot — cost in dollars? | 360 (80×4.5) |
| 5 | Deck 4 m × 3 m, 140 mm boards, 5 mm gaps — how many boards? | 21 (ceil(3000/145)) |
| 6 | Deck 5 m × 4.35 m, 140 mm boards, 5 mm gaps — total metres of decking? | 150 (30 boards × 5 m) |
| 7 | 12 boards 4x6, 10 feet, at $3 per board foot — cost in dollars? | 720 (12×20 bf × $3) |
| 8 | Deck 6 m × 5.9 m, 190 mm boards, 10 mm gaps — total metres of decking? | 180 (ceil(5900/200)=30 boards × 6 m) |

- **Commands:** `play` (aliases `start`, `begin`, `again`) starts a campaign; `next` restarts after a win or loss. `answer <n>` commits an answer, a bare number (`8`) does the same mid-job, and `+`/`-` (aliases `up`/`down`, `right`/`left`, `more`/`less`, `w`/`s`, `d`/`a`) adjust a pick by 1 while `++`/`--` adjust by 10 (clamped to 1–999), which plain `answer` (aliases `guess`, `submit`, `enter`, `go` — all keeping an optional `<n>`) commits. `hint` (alias `clue`) gives up to 3 staged hints per job (the latest stays on screen), `undo` takes back **only a pick change** — answers, hints and finished campaigns stand, so it cannot refund a miss/hint or resurrect a loss — `score` reports standing, and `quit` (alias `stop`) leaves the campaign. The declared button row `Buttons: [Play] [Answer] [+] [-] [++] [--] [Hint] [Undo] [Next] [Quit] [Reset]` shows during/after a campaign and in help, exactly matching the accepted commands, and Panel actions (Play, Answer, +, -, ++, --, Hint, Undo, Next, Quit, How to use, plus example/reset) drive the same commands.
- **Scoring:** clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints used` (jobs and awards escalate each round); a miss costs 10 points (floored at 0) and one of 3 tries per job. Running out of tries costs one of 3 lives and retries the job with the exact answer revealed, but hints already bought stay spent; running out of lives ends the campaign. Clearing all 8 jobs wins (a flawless run scores 1980). Win/loss lines carry a grade (S ≥1800, A ≥1500, B ≥1100, C ≥700, else D), the goal line shows during play, and `DANGER` warnings flag the last try, the last life, or both together.
- **Calculator interplay:** the calculator is paused mid-job (`board`/`deck` fail until you answer, hint, undo, or quit), so a stale result can never answer a job. Using the calculator (or `example`) after a win or loss clears the campaign and says so, with the final score; while idle, view and records show the calculator rows exactly as before, with game rows appearing only during/after a campaign.

## Persistence

- `snapshot` emits the last accepted command string (`board ...` or `deck ...`, or `""` before any calculation). During/after a campaign it appends one `game ...` suffix record (level, score, lives, tries, pick, hints, streak, status, plus the one-step undo state), so host saves restore the whole game; legacy snapshots without the suffix restore unchanged.
- `restore` replays only strings prefixed with `board ` or `deck ` (case-insensitively, plus a valid `game ...` suffix when present), falling back to `init(0)` otherwise. Beyond the kit's field ranges, only reachable campaign states restore: a playing job has lives/tries left, a win sits at job 8, a loss has neither lives nor tries, scores cap at the flawless 1980, and a saved undo slot was taken mid-job — tampered lines (e.g. tries 0, which would underflow the award) are rejected rather than trusted. Legacy snapshots without the suffix, and legitimately reached campaign states, restore unchanged.
