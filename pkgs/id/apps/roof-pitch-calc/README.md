# Roof Pitch & Rafter Length Calculator

Enter `pitch 6 12` for a rise over a run: a 6:12 pitch is 26.57 degrees and a 50.0% grade. The angle is computed by integer CORDIC vectoring in microdegrees — no floating point anywhere — and matches published pitch tables (12:12 is exactly 45.00 degrees).

Enter `rafter 6 12 2` to add a horizontal overhang: the slope length per unit run is sqrt(6^2 + 12^2) = 13.4164 (integer Newton square root), so the rafter covering run 12 plus overhang 2 is 14 * 13.4164 / 12 = 15.65. Enter `area 15.65 10 10` for material area: a 15.65 slope length over a 10 building length is 156.50 square units, and with 10% waste, 172.15. All arithmetic is exact integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Challenge game

Type `play` to start an 8-job arcade campaign over the same roof maths: grade percent, pitch written as x:12, the equal rise/run angle, Pythagorean rafter lengths (including one scaled by its overhang), slope area with waste (one slope, then two), and a rafter count along an eave. There are four seeded job sets (A-D, chosen by `seed % 4` at init; set A is the original 25/6/45/10/132/13/660/20) and every campaign after the first rotates to the next set, so a memorised answer list never replays — set B, for example, runs 50/9/45/15/198/7/440/25. Every job has an exact integer answer — too low falls short, too high overshoots. You get 3 tries per job and 3 lives per campaign; running out of tries costs a life and retries the job, and running out of lives ends the campaign. Clearing a job awards `50 + 25*level + 25*unused tries + 10*streak - hint cost` points; staged hints cost 15/35/60 in total plus 5 per hint for each job past the first (job 8: 50/105/165), a miss costs `10 + 5*(level-1)` points (45 on job 8), and a perfect run scores 1980 in any set for grade S (A at 1500+, B at 1100+, C at 700+, else D; a loss grades D/E/F by the job reached). `next` after a win starts a harder rematch bank with one fewer life (floor 1) on the next set; after a loss it retries at three lives, also on the next set. Quitting or resetting mid-job does not dodge costs: it leaves a debt of 30 plus the current job's unpaid hint cost (capped at 300) that survives restart and snapshot restore, and the next campaign's awards pay it off first — so restart cannot farm a fresh perfect run.

Commit an answer with `answer <n>`, a bare number, or set a pick with `+100` / `+10` / `+` / `-` and commit it with `answer` — a button-only run can clear all 8 jobs that way on any set. Commands are case-insensitive (`PLAY`, `Answer 25`, `Pitch 6 12` all work, and calculator snapshots stay canonical lowercase). `hint` gives up to 3 staged hints per job, `undo` restores the pick only within the same job (tries, hints, lives and score are never refunded, and clearing a job or losing a life closes the undo window), `score` shows the campaign state, set, debt and grade thresholds, `quit` leaves the game keeping the calculator setup, and `reset` clears the campaign while preserving that setup, the set and any debt. Invalid or extra-word commands explain themselves and use nothing. The verbatim Buttons row is state-aware and lists only live commands with labels exactly as typed — idle `Buttons: [play] [reset] [help]`, mid-job the pick steps that can still move the pick plus `[answer] [hint]`, `[undo]` only when a pick can be restored, then `[quit] [reset] [help]`, and finished `Buttons: [next] [quit] [reset] [help]` — with Panel actions mirroring the same list for the default-controls deck, text box and terminal. The calculator and `example` are paused mid-job (quit first, at debt cost) and calculator rows are masked by game rows, so neither can oracle or clear a running job; using the calculator after a win or loss clears the campaign and says so (an invalid calculation keeps it and says that too). GOAL and set/debt show on the job line, DANGER lines flag the last try, the last life, and both together, and job 8 is announced as the final job. Snapshots stay the plain calculator command while idle with no campaign history (legacy snapshots restore byte-identically as set A, no debt), a running or finished campaign appends a `game ...` suffix carrying level, score, lives, tries, pick, hints, streak, status and the one-step undo fields, and a trailing `meta <set> <debt> <runs>` appears only when there is a seeded set, unpaid debt or campaigns already run to carry. Restore validates reachable states only — score at or below the perfect-run bound for the job and on the 5-point award grid, undo fields bounded the same way with no future prev job, a win only at job 8 with that set's exact final pick, a loss only at zero lives/tries, meta set/debt/runs in range — so forged high-score, fake-win or debt-dodging snapshots are rejected.

## Hosts and checks

Use `example` to try it (paused mid-job) and `reset` to clear a campaign while keeping the calculator setup. Each host uses the same pure Roc program (`id = "roof-pitch-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`) across all eight declared platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/roof-pitch-calc` (`mode = "adapter"`), and `wasm_bundle = "web/roof-pitch-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text, plus the `game ...` campaign suffix while a challenge is running or finished and a `meta ...` suffix when set/debt/run history must carry.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 32 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "roof-pitch-calc"`, `name = "Roof Pitch & Rafter Length Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/roof-pitch-calc"`, `wasm_bundle = "web/roof-pitch-calc-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `core/App.roc:33-34` (`wants : Model -> Str` / `wants = |_model| "{}"`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/roof-pitch-calc/core/main.roc` (32 inline `expect` checks in `core/App.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/roof-pitch-calc/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/roof-pitch-calc/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/roof-pitch-calc/stdio/build.sh`

## Host ABI & Platform Contracts

See [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three standalone `build.sh` scripts reject arguments with exit `2`.

- **`program/main.roc` (`roc-world`, line 10):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = App.program` (`core/App.roc:9-19`, `Panel.keep_status` over `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`) to `program/roof-pitch-calc.wasm`.
- **`web/main.roc` (`roc-web-wasm`, line 10):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = App.program`. Built by standalone `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`, and `wasm_size_budget`) to `web/roof-pitch-calc-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`, line 10):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = App.stdio_program` (`core/App.roc:21-30`). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/roof-pitch-calc-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.

## Manifest Drift Audit

Audited at base `e6b22780c3ffe178a497f8c2624412f7d1be7dff` (run `20270101-202050z`, model `Gemini`, `2027-01-01T20:20:50Z` / `2027-01-01T14:20:50-06:00`, seed `Gemini|2027-01-01T20:20:50Z|2027-01-01T14:20:50-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "roof-pitch-calc"`, `name = "Roof Pitch & Rafter Length Calculator"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/roof-pitch-calc"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/roof-pitch-calc-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 34-34); **32** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
