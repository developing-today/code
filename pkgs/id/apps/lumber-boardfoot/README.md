# Lumber Board-Foot

Work out board feet and cost for lumber, and how many deck boards cover a width. Board feet are thickness × width (nominal inches) × length (feet) / 12. Deck boards run along the deck's length, spaced by board width plus gap across its width; the calculator reports the board count, total decking length, and whether the last board trims or leaves an edge gap.

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "lumber-boardfoot"`, `name = "Lumber Board-Foot"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/lumber-boardfoot"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lumber-boardfoot-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (no network or filesystem access; matches `wants = |_model| "{}"` in `core/App.roc`, covered by 43 inline `expect` tests)
- **Build & test:** `roc test apps/lumber-boardfoot/core/main.roc`, `program/build.sh` (`program/lumber-boardfoot.wasm`), `web/build.sh` (`web/lumber-boardfoot-web.wasm`), `stdio/build.sh` (`stdio/lumber-boardfoot-stdio`), and `node apps/lumber-boardfoot/test-web.mjs`

## Commands & Input Limits

Commands are single-line inputs up to **160 UTF-8 bytes** (`Commands.read(raw, 160)`) and are **case-insensitive** (canonicalized to lowercase before dispatch, so buttons, text box and terminal drive the same commands). Multi-line input, oversized input, unknown/empty commands, extra words after a stand-alone verb (e.g. `quit now`), or out-of-range arguments set `ok = false`, say why, and preserve the previous result.

- `board <thickness> <width> <length> [count] [price]` — computes board feet per board, optional total board feet for `count` boards, and optional total cost at `price` per board foot (for example, `board 2 4 9` or `board 2 4 9 10 4.50`). Pass plain decimals for `price` (no leading `$` or commas).
- `deck <length> <width> <board_width_mm> <gap_mm>` — computes board count, total linear metres of decking, and edge fit for a deck (for example, `deck 5 2.9 140 5`).
- `example` — runs a calculator example whose numbers match no challenge job; paused mid-job like the calculator, so it can neither clear nor answer a running job. Extra words after `example`, `help`, or `reset` are refused and change nothing.
- `reset` — clears the calculator and any campaign with a notice, but keeps the seeded job set (the setup).
- `help` — displays usage guidance while keeping the current result.
- Challenge commands (`play`, `answer`, `hint`, `undo`, `next`, `quit`, `+`/`-`) are described under [Challenge Campaign](#challenge-campaign) below.

## Ranges, Formulas & Rounding

- **Board inputs:** thickness `0.01`–`24` inches (up to 2 decimals), width `0.01`–`48` inches (up to 2 decimals), length `0.01`–`100` feet (up to 2 decimals), whole-number count `1`–`10000` (defaults to `1`), and price `0.01`–`1000` per board foot (up to 2 decimals).
- **Board arithmetic:** All arithmetic uses integers (`U64`). Per-board feet round `thickness × width × length / 12` half up to the hundredth; total board feet round `thickness × width × length × count / 12` half up to the hundredth from the unrounded product; total cost multiplies that rounded total by `price` and rounds half up to the cent.
- **Deck inputs:** length and width `0.01`–`999.99` metres (up to 2 decimals), whole-millimetre board width `1`–`1000` mm, and whole-millimetre gap `0`–`100` mm.
- **Deck layout & edge outcomes:** Boards run along the deck's length. With `span = width_m × 1000` mm, the board count is `ceil(span / (board_width_mm + gap_mm))` and the actual coverage across the width is `covered = boards × board_width_mm + (boards - 1) × gap_mm`. Depending on `covered` vs `span`, the final line reports an exact fit, a trim off the last board (`covered > span`), or a remaining gap at the edge (`covered < span`, up to `gap_mm`, e.g. `deck 2.5 1.45 140 5` covers `1.445 m` and leaves a `5 mm` edge gap).

## Challenge Campaign

An 8-job arcade campaign over the same lumber math. Every job wants one exact whole-number answer — too low falls short, too high overshoots. The seed picks one of 4 job sets whose dimensions (and answers) grow with the set, so a memorized or pre-calculated run does not replay; restarting with `next`, quitting, or clearing a finished campaign with the calculator advances to the next set. Job kinds escalate: single-board board feet, a multi-board total, a priced order, deck board counts, total decking length, and a larger priced order.

- **Commands:** `play` (aliases `start`, `begin`, `again`) starts a campaign; `next` restarts after a win or loss on the next job set. `answer <n>` commits an answer, a bare number does the same mid-job, and `+`/`-` (aliases `up`/`down`, `right`/`left`, `more`/`less`, `w`/`s`, `d`/`a`) adjust a pick by 1 while `++`/`--` adjust by 10 (clamped to 1–999), which plain `answer` (aliases `guess`, `submit`, `enter`, `go` — all keeping an optional `<n>`) commits. `hint` (alias `clue`) gives up to 3 staged hints per job (the latest stays on screen), `undo` takes back **only a pick change** — answers, hints and finished campaigns stand, so it cannot refund a miss/hint or resurrect a loss — `score` reports standing, and `quit` (alias `stop`) leaves the campaign and retires its job set. The declared button row is state-aware and verbatim — idle `Buttons: [Play] [Example] [Help] [Reset]`, playing `Buttons: [Answer] [+] [-] [++] [--] [Hint] [Undo] [Quit] [Reset]`, finished `Buttons: [Next] [Quit] [Example] [Help] [Reset]` — every label works typed exactly, and Panel actions (example, play, answer, +, -, ++, --, hint, undo, next, quit, help, plus the kit's reset) drive the same commands as the text box and terminal. Every rejection explains itself and changes no state.
- **Scoring:** clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints used` (jobs and awards escalate each round); each hint is debt against the award even at score 0. A miss costs 10 points (floored at 0) and one of 3 tries per job. Running out of tries costs one of 3 lives and retries the job **without revealing the exact answer**, and hints already bought stay spent; running out of lives ends the campaign. Clearing all 8 jobs wins (a flawless run scores 1980). Win/loss lines carry a grade (S ≥1800, A ≥1500, B ≥1100, C ≥700, else D), the goal line shows during play, and `DANGER` warnings flag the last try, the last life, or both together.
- **Calculator interplay:** the calculator and `example` are paused mid-job (`board`/`deck` fail until you answer, hint, undo, or quit), so neither can act as an answer oracle; the worked examples in help/README match no job. Using the calculator (or `example`) after a win or loss clears the campaign, advances the job set, and says so with the final score; while idle, view and records show the calculator rows exactly as before, with game rows appearing only during/after a campaign.

## Persistence

- `snapshot` emits the last accepted command string (`board ...` or `deck ...`, or `""` before any calculation). During/after a campaign it appends one `game ...` suffix record (level, score, lives, tries, pick, hints, streak, status, plus the one-step undo state), so host saves restore the whole game. Job set 1 snapshots are byte-identical to the legacy format; other sets append one additive `variant <n>` record (0–3, or a bare `variant <n>` when idle with no calculation).
- `restore` replays only strings prefixed with `board ` or `deck ` (case-insensitively, plus valid `game ...`/`variant <n>` suffixes when present), falling back to `init(0)` otherwise. Beyond the kit's field ranges, only reachable campaign states restore: a playing score cannot exceed the flawless prefix before its job, a win at job 8 is bounded by its tries/hints/streak, a loss has neither lives nor tries and has paid at least nine miss penalties from that prefix, and a saved undo slot was taken mid-job under the same cap — tampered lines (e.g. job 1 with score 100, or tries 0, which would underflow the award) are rejected rather than trusted. A flawless-looking win is the bound: it is a reachable state, so it cannot be told from a genuine save. Legacy snapshots without either suffix, and legitimately reached campaign states, restore unchanged.
