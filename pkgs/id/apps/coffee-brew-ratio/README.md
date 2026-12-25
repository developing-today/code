# Coffee Brew Ratio & Extraction Planner

[Open Coffee Brew Ratio](https://id-launchpad.developing-today.workers.dev/try/#coffee-brew-ratio) or enter `play` for the cafe-orders game, or `brew 30 15` for the calculator. The worked example - 30 g coffee at 1:15 - needs 450 g water, split into a 60 g bloom (twice the coffee weight) plus three pours of 130 g (`Water: 450 g`, `Bloom: 60 g`, `Pours: 130 g + 130 g + 130 g`).

## Cafe orders game

Type `play` to start an 8-order campaign. Each order wants a volume of water at a brew ratio (for example, order 1 is 1 classic mug: 300 g water at 1:15); serve the grams of coffee that hit it. Orders escalate from 300 g at 1:15 (20 g exact) to 1800 g at 1:18 (100 g exact), with ratios from bold 1:12 to delicate 1:18, and the serving tolerance shrinks from ±2 g to ±1 g and finally exact-only on order 8.

- Serve with `brew <grams>`, a bare number, or set the pick with `+` / `-` (1 g steps; `++` / `--` step 5 g; `up`/`down`/`w`/`s` also work) and then `brew` on its own. The pick starts at half the exact dose each order and ranges from 1 to 250 g.
- Too few grams is **too weak** and too many is **too strong**; the feedback says how far outside the window you landed and, for over-serves, what the wasted beans cost. Each order also has a bean budget - a pick over budget warns before you serve.
- You get 3 tries per order and 3 lives per campaign. The last try is flagged `DANGER`; running out of tries costs a life and retries the order, and running out of lives ends the game.
- Scoring: an order awards `100 × order + 25 × spare tries + 10 × streak + 10 if exact`, minus 15 per hint used. A miss costs 10 points (never below zero). A clean exact playthrough scores 4360.
- `hint` gives up to three escalating hints per order (formula, division setup, then the serving window), each shaving 15 points off that order's award.
- `undo` takes back one game move (serve, hint, or pick change); `score` reports the campaign state; `quit` leaves the game and returns to the calculator; `next` restarts after a win or loss and is refused mid-order.
- The view shows the order, score, lives, tries, streak, hints, pick, and bean budget, plus a `[Play] [Brew] [+] [-] [Hint] [Undo] [Next] [Reset]` button row. The calculator is paused mid-order (`brew 30 15` is refused until you serve, quit, or finish), so a stale result cannot answer the order.

## Brew calculation

Enter `brew <coffee-grams> <ratio-denominator>` with coffee as a whole number from `1` to `9999` grams and the ratio denominator as a whole number from `1` to `30` (`15` means `1:15`). The same ratio math serves pour-over, French press and espresso starting points:

- Total water is `coffee * ratio`.
- Bloom is twice the coffee weight, capped at total water (`bloom = min(coffee * 2, water)`), so ratios below `1:3` produce `Pours: 0 g + 0 g + 0 g` (for example, `brew 1 1` gives `Water: 1 g`, `Bloom: 1 g`, `Pours: 0 g + 0 g + 0 g`).
- After the bloom, the remaining water splits evenly across three pours, with any remainder gram added to the third pour (for example, `brew 10 16` gives `46 g + 46 g + 48 g`).
- Prefer `1:10` to `1:17` for filter coffee and `1:1` to `1:3` for espresso, blooming only filter brews.

## Commands and limits

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

- `play` / `start` / `begin` — start the 8-order campaign; `next` / `again` — restart after a win or loss.
- `brew <grams>` / `serve <grams>` / `guess <grams>` / `<grams>` — serve that many grams during an order; `brew` / `enter` / `go` / `submit` serves the current pick.
- `+` / `-` / `++` / `--` — adjust the pick by 1 g or 5 g.
- `hint` / `clue`, `undo`, `score`, `quit` / `stop` — game help, one-move undo, campaign status, leave the game.
- `brew <grams> <ratio>` — compute water, bloom, and three-pour split (calculator, outside a running order).
- `example` — run the worked example (`brew 30 15`).
- `help` — show game, brew, and workspace commands.
- `reset` — clear the calculation, game, and workspace state.

Invalid commands keep the last valid brew in `snapshot` while clearing the displayed result lines until a valid command or `help` is entered. Invalid serves (outside 1-250 g) do not spend a try.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo` (during a game, `undo` first takes back the last game move)
- `export csv` / `export md` / `export json` / `export graph`

Workspace entries store the brew calculation; loading a preset or undoing a calculation does not disturb a running campaign.

## Snapshots and hosts

Plain legacy snapshots (for example `brew 30 15`) are emitted for a single default-workspace calculation and remain accepted by `restore`. A running or finished campaign appends an additive `game ...` record (level, score, lives, tries, pick, hints, streak, status, and the one-step undo state) to the legacy snapshot - or stands alone as `game ...` with no calculation - and restores the whole game. Non-default workspace state serializes with a `ws1` header (the game record rides on the stored command line) and is accepted up to 65,536 UTF-8 bytes; invalid or oversized snapshots fall back to a fresh session.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "coffee-brew-ratio"`, `name = "Coffee Brew Ratio"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/coffee-brew-ratio"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/coffee-brew-ratio-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 32 inline `expect` tests)
- **Build & test:** `roc test apps/coffee-brew-ratio/core/main.roc` and `program/build.sh` (`program/coffee-brew-ratio.wasm`), `web/build.sh` (`web/coffee-brew-ratio-web.wasm`), `stdio/build.sh` (`stdio/coffee-brew-ratio-stdio`)
