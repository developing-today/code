# Lumber Board-Foot

Work out board feet and cost for lumber, and how many deck boards cover a width. A nominal 2×6 that is 8 feet long is 2 × 6 × 8 / 12 = 8 board feet; ten of them at $4.50 a board foot cost $360.00. A 4 m by 3 m deck of 140 mm boards with 5 mm gaps takes 21 boards, 84 m of decking, and the boards cover 3.04 m, so 40 mm comes off the last one.

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "lumber-boardfoot"`, `name = "Lumber Board-Foot"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/lumber-boardfoot"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lumber-boardfoot-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (no network or filesystem access; matches `wants = |_model| "{}"` in `core/App.roc`, covered by 35 inline `expect` tests)
- **Build & test:** `roc test apps/lumber-boardfoot/core/main.roc`, `program/build.sh` (`program/lumber-boardfoot.wasm`), `web/build.sh` (`web/lumber-boardfoot-web.wasm`), `stdio/build.sh` (`stdio/lumber-boardfoot-stdio`), and `node apps/lumber-boardfoot/test-web.mjs`

## Commands & Input Limits

Commands are single-line inputs up to **160 UTF-8 bytes** (`Commands.read(raw, 160)`). Multi-line input, oversized input, or out-of-range arguments set `ok = false` and preserve the previous result.

- `board <thickness> <width> <length> [count] [price]` — computes board feet per board, optional total board feet for `count` boards, and optional total cost at `price` per board foot (for example, `board 2 6 8` or `board 2 6 8 10 4.50`). Pass plain decimals for `price` (no leading `$` or commas).
- `deck <length> <width> <board_width_mm> <gap_mm>` — computes board count, total linear metres of decking, and edge fit for a deck (for example, `deck 4 3 140 5`).
- `example` — runs `board 2 6 8` (`8 board feet per board`).
- `reset` — resets to the initial empty state (`init(0)`).
- `help` — displays usage guidance while keeping the current result.

## Ranges, Formulas & Rounding

- **Board inputs:** thickness `0.01`–`24` inches (up to 2 decimals), width `0.01`–`48` inches (up to 2 decimals), length `0.01`–`100` feet (up to 2 decimals), whole-number count `1`–`10000` (defaults to `1`), and price `0.01`–`1000` per board foot (up to 2 decimals).
- **Board arithmetic:** All arithmetic uses integers (`U64`). Per-board feet round `thickness × width × length / 12` half up to the hundredth; total board feet round `thickness × width × length × count / 12` half up to the hundredth from the unrounded product; total cost multiplies that rounded total by `price` and rounds half up to the cent.
- **Deck inputs:** length and width `0.01`–`999.99` metres (up to 2 decimals), whole-millimetre board width `1`–`1000` mm, and whole-millimetre gap `0`–`100` mm.
- **Deck layout & edge outcomes:** Boards run along the deck's length. With `span = width_m × 1000` mm, the board count is `ceil(span / (board_width_mm + gap_mm))` and the actual coverage across the width is `covered = boards × board_width_mm + (boards - 1) × gap_mm`. Depending on `covered` vs `span`, the final line reports an exact fit, a trim off the last board (`covered > span`), or a remaining gap at the edge (`covered < span`, up to `gap_mm`, e.g. `deck 2.5 1.45 140 5` covers `1.445 m` and leaves a `5 mm` edge gap).

## Persistence

- `snapshot` emits the last accepted command string (`board ...` or `deck ...`, or `""` before any calculation).
- `restore` replays only strings prefixed with `board ` or `deck `, falling back to `init(0)` otherwise.
