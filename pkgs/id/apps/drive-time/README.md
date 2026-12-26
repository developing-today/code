# Drive Time

[Open Drive Time](https://id-launchpad.developing-today.workers.dev/try/#drive-time) or enter `drive 22:15 180 60 30`. Leave at 22:15 for a 180-mile drive averaging 60 mph. With 30 minutes of breaks you arrive at 01:45 the next day.

Enter departure in 24-hour HH:MM format, distance in miles (0.01–99999.99), average speed in mph while moving (1–999.99) and total planned stop time in whole minutes (0–1440). Driving time rounds up to a whole minute. The result keeps the departure time zone and omits clock changes. It does not query traffic or routing services.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation (the legacy `drive …` snapshot format is unchanged; a challenge in progress is not part of the snapshot). Declared in `app.toml` (`id = "drive-time"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `kind = "roc-world"`, web adapter route `/drive-time`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/drive-time-web.wasm"`, `purity = "pure"`, `permissions = []`), the same local Roc program runs across all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 44 inline `expect` tests.

## Challenge Mode

The view shows a button row: `[Challenge] [Hint] [Next] [Undo] [Reset] [Help]`. Type `challenge` (aliases `play`, `start`, `game`, `arcade`, `quiz`, `race`; all commands are case-insensitive) to start seeded, deterministic rounds built from the app's own math — driving minutes, then total minutes including stops, then arrival minute of day — with each round harder than the last. Answer with a plain number. You get 3 tries per round, with too-high/too-low feedback and a danger warning on the last try. A correct answer scores 100 plus a streak bonus (5 per streak) and wins the round with a grade (S/A/B); `next` banks your score into the next, harder round. `hint` (alias `clue`) costs 25 points once per question. Losing all 3 tries loses the round with a grade and reveals the answer; `next` then retries the round with fresh numbers, while `next` mid-round skips it. `undo` (alias `back`) takes back the last challenge move (answer, hint, skip, start); with no challenge move to undo it falls back to workspace undo. `quit` ends the challenge, `reset`/`restart` clears the app, and `help` lists the commands. The calculator and workspace commands keep working mid-challenge, and the challenge score and goal stay visible in the view and records while playing.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Builds & Checks

- **World (`program/build.sh`):** compiles `program/main.roc` to `program/drive-time.wasm` (optimized with `wasm-opt -Os --all-features`, stripped, and validated with `wasm-tools`).
- **Web (`web/build.sh`):** compiles `web/main.roc` to `web/drive-time-web.wasm` and enforces the budget in `pkgs/id/examples/wasm-size-budget.sh`.
- **Stdio (`stdio/build.sh`):** compiles `stdio/main.roc` to the native `x64musl` binary `stdio/drive-time-stdio`.
- **Tests:** `roc test pkgs/id/apps/drive-time/core/main.roc` runs the 44 inline `expect` checks in `core/App.roc`.
