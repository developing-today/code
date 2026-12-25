# Paint Plan

Open [Paint Plan](https://id-launchpad.developing-today.workers.dev/try/#paint-plan) or enter `paint 420 2 350 10` in a line-based host. Covering 420 square feet twice with 10% extra takes 924 square feet of coverage. At 350 square feet per can, buy 3 cans, with 126 square feet of coverage left.

Use matching units for total surface area and coverage per can, such as square feet or square meters. Use the coverage rate on your paint label. Enter each area from `0.01` to `999999.99` with at most two decimal places, `1` to `10` whole coats, and an extra allowance from `0` to `100` in whole percentage points. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected).

The app multiplies before rounding up to whole cans. Even a fractional excess beyond an exact multiple of the can size counts. Coverage displayed can have up to four decimal places. Unused coverage is measured after the extra allowance.

## Commands and snapshots

- `paint <area> <coats> <coverage> <extra_pct>` — compute cans to buy, total area with extra, and remaining coverage.
- `example` — load `paint 420 2 350 10`.
- `reset` — clear the calculation and workspace state back to the initial prompt.
- `help` — display usage and workspace command help.

`snapshot` saves the most recent valid calculation in normalized form (`paint <area> <coats> <coverage> <extra>`, with area and coverage formatted to two decimal places). `restore` replays snapshot strings starting with `paint ` and falls back to the initial empty state otherwise (workspace presets, history, and pins are not encoded in `snapshot`). Rejected inputs hide calculation output lines while keeping the last valid saved fields intact. While a challenge campaign is running or finished, `snapshot` appends a `game ...` suffix carrying the campaign and one-step undo state; legacy snapshots without it restore exactly as before, and workspace presets, pins, and history keep storing the plain `paint ...` command only.

## Challenge game

`play` starts an 8-job arcade campaign: each job gives an area, coats, coverage per can, and extra percent, and you must buy the exact number of cans (`area × coats × (1 + extra%) / coverage`, rounded up) — too low leaves bare patches, too high wastes cans. Jobs escalate from 120 sq units in 1 coat to 3600 sq units in 3 coats (answers 3, 4, 6, 9, 14, 15, 25, 38 cans). The button row `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` and the Panel actions drive the same commands as the text box.

- `answer <n>`, a bare number, or `+` / `-` to set a pick then `answer` — commit an exact can count (1–999).
- Each job allows 3 tries and the campaign 3 lives; a miss costs 10 points and says too low or too high, running out of tries costs a life and retries the job, and `DANGER` warnings flag the last try or last life.
- Clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints` points. `hint` gives up to 3 staged hints per job (setup, total with extra, division), `undo` takes back one move, `score` reports progress, `next` restarts after a win or loss, and `quit` leaves the campaign.
- The calculator and workspace commands are paused mid-job (answer, hint, undo, or quit first); after a win or loss, using the calculator or workspace — or `example` / `reset` — clears the campaign. While idle, the view and records are exactly the calculator's.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Platforms and manifest

Declared in `app.toml` (`id = "paint-plan"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/paint-plan`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paint-plan-web.wasm"`
- **Purity, permissions & tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` with no network requests and defines 25 inline `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
