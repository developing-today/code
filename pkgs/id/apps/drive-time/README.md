# Drive Time

[Open Drive Time](https://id-launchpad.developing-today.workers.dev/try/#drive-time) or enter `drive 22:15 180 60 30`. Leave at 22:15 for a 180-mile drive averaging 60 mph, with 30 minutes of breaks.

Enter departure in 24-hour HH:MM format, distance in miles (0.01–99999.99), average speed in mph while moving (1–999.99) and total planned stop time in whole minutes (0–1440). Driving time rounds up to a whole minute. The result keeps the departure time zone and omits clock changes. It does not query traffic or routing services.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation: the legacy `drive …` snapshot is byte-identical when no challenge session exists, and challenge/session state (seed, round, score, tries, run count and debt) rides along as a suffix when it does. Declared in `app.toml` (`id = "drive-time"`, `name = "Drive Time"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, web adapter route `/drive-time`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/drive-time-web.wasm"`, `purity = "pure"`, `permissions = []`), the same local Roc program runs across all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 50 inline `expect` tests.

## Challenge Mode

The view declares a state-aware button row (for example `Buttons: challenge example reset help` with no challenge running, and `Buttons: hint next undo quit restart reset help` while playing); every label works verbatim typed, and the text box / terminal drive the same commands. Type `challenge` (aliases `play`, `start`, `game`, `arcade`, `quiz`, `race`; all commands are case-insensitive, and extra words are rejected with a notice) to start seeded, deterministic rounds built from the app's own math — driving minutes, then total minutes including stops, then arrival minute of day — with each round harder than the last and the seed varying the numbers. Answer with a plain number. You get 3 tries per round, with too-high/too-low feedback and a `DANGER` warning on the last try. A correct answer scores 100 plus a streak bonus (5 per streak, capped at 50) and wins the round with a grade (S/A/B); `next` banks your score into the next, harder round. `hint` (alias `clue`) costs 25 points once per question, and skipping a live round with `next` also costs 25. Negative score is debt: it is carried through `quit`, `reset` and `restart` into the next run and cannot be refunded by `undo`, which only reverses start/win/next/restart — never a hint, wrong guess, skip or quit. Losing all 3 tries loses the round with a grade (depth without score earns no grade) and reveals the answer; `next` then retries the round with fresh numbers. While a challenge is on, the calculator, `example` and workspace commands are locked and any earlier calculation stays hidden, so they cannot be used as an answer oracle. `quit` is final and grades the run, `restart` re-rolls a fresh run while playing, `reset` clears to the calculator keeping the seed and any debt, and each new start re-rolls the question so a seen answer cannot be replayed. `help` lists the commands.

## Workspace Commands

Locked while a challenge is running; otherwise:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Builds & Checks

- **World (`program/build.sh`):** compiles `program/main.roc` to `program/drive-time.wasm` (optimized with `wasm-opt -Os --all-features`, stripped, and validated with `wasm-tools`).
- **Web (`web/build.sh`):** compiles `web/main.roc` to `web/drive-time-web.wasm` and enforces the budget in `pkgs/id/examples/wasm-size-budget.sh`.
- **Stdio (`stdio/build.sh`):** compiles `stdio/main.roc` to the native `x64musl` binary `stdio/drive-time-stdio`.
- **Tests:** `roc test pkgs/id/apps/drive-time/core/main.roc` runs the 50 inline `expect` checks in `core/App.roc`.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T00:58:23Z` (`origin/main` `2cdaad174836`, producer `Gemini`, 0 code-level drift):

| Manifest section | Declared value (`app.toml`) | Verified source / contract alignment |
| --- | --- | --- |
| `[app]` | `id = "drive-time"`, `name = "Drive Time"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]` | Matches `app_id = "drive-time"` (`core/App.roc:197`) and directory `pkgs/id/apps/drive-time/`. |
| `[program]` | `kind = "roc-world"`, `source = "program/"` | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:21`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/drive-time.wasm`. |
| `[interfaces.web]` | `mode = "adapter"`, `route = "/drive-time"` | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-compact.sh`](../../examples/roc-web-wasm/build-compact.sh) for `web/drive-time-web.wasm`. |
| `[platforms]` (targets) | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/drive-time-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L15`) binds `App.stdio_program` (`core/App.roc:28`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/drive-time-stdio`. `core/App.roc` has 50 inline `expect` checks (`L855-1398`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []` | `wants = \|_model\| "{}"` (`core/App.roc:35-36`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). |
