# Grade & GPA Calculator

All arithmetic is exact fixed-point integer arithmetic (zero floats), rounded once at display. Invalid entries leave the previous result intact.

- `needed 82 40 90` — solves the final-exam score required for a target grade (reports `102.0%` as out of reach; `needed 75 30 80` solves to `91.7%`).
- `gpa A 3 B+ 4` — computes GPA from letter grades and credits (`A+`, `A`, `A-`, `B+`, `B`, `B-`, `C+`, `C`, `C-`, `D+`, `D`, `D-`, `F`; whole credits `1`–`30`).
- `cumul <prior_gpa> <prior_credits> <grade> <credits>...` — combines a prior cumulative GPA with a new term's grades (e.g. `cumul 3.50 60 A 3 B- 3`).
- `target <prior_gpa> <prior_credits> <term_credits> <target_gpa>` (e.g. `target 3.20 45 12 3.30`) — solves the term GPA required to reach a target cumulative GPA with reachability status (`Already secured`, `Achievable`, or `Out of reach (above 4.00)`).
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Saves use `Workspace.encode_lines` (`ws1`); `restore` also accepts plain single-line commands. `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) (`id = "grade-gpa-calc"`, `name = "Grade & GPA Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/grade-gpa-calc"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/grade-gpa-calc-web.wasm"`).
- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, [`core/App.roc`](core/App.roc) lines 14–24) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, bundle `web/grade-gpa-calc-web.wasm`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) via `Inspect.stdio_full(..., "grade-gpa-calc")` ([`stdio/main.roc`](stdio/main.roc) lines 12–19; [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)), pairing `App.program` handlers with `App.stdio_program.view` ([`core/App.roc`](core/App.roc) lines 26–35) on the native `x64musl`/`arm64musl` 3-callback stdio platform driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []` ([`app.toml`](app.toml) lines 22–23); [`core/App.roc`](core/App.roc) (28 inline `expect` checks) defines `wants = |_model| "{}"` at lines 38–39, conforming to the [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `stdio` supports `records`, `snapshot`, `restore <text>`, `view`, and `quit`/`exit` with zero ANSI ESC bytes.

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 28 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/grade-gpa-calc/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/grade-gpa-calc/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/grade-gpa-calc/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/grade-gpa-calc/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/grade-gpa-calc/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/grade-gpa-calc/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/grade-gpa-calc/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app grade-gpa-calc
```

## Challenge campaign

Type `play` for an 8-job arcade campaign in four seed layouts (`seed % 4`; layout 1 is the original job set, so seed-0 hosts and legacy snapshots replay identically): exact needed-final percents and GPA hundredths (a 3.43 GPA is answered as 343). Three tries per job, staged `hint`s that shave the award and stay bought even if a life is lost (the exact answer is never revealed on a retry), `next` after a win or loss (preserving your calculator setup), `quit` to leave. Winning escalates the next campaign to a new layout with 2 lives; losing eases the retry to a new layout with 4 lives and grades F; quit, reset, calculator and `example` after a finished campaign also advance the layout, so revealed answers cannot be replayed for free. Grades run S (1800+, perfect is 1980) through F. `+`/`+10`/`+100` and `-`/`-10`/`-100` set your pick and `answer` commits it (or `answer <n>`, or a bare number), so a button-only win is feasible; `undo` takes back only the pick — tries, lives, hints and score already spent stand, and a finished campaign cannot be resurrected. Commands are case-insensitive (typing a button label like `Play` or `Reset` verbatim works, as do lowercase grade letters). The `Buttons:` row and Panel actions are state-aware — only labels that work verbatim in the current phase are shown (e.g. `Buttons: [Play] [Example] [Reset] [Help]` while idle, `[Answer] [+] [+10] [+100] [Hint] [Quit] [Reset] [Help]` on a fresh job) — and drive the same commands as the text box and terminal. Junk or extra-argument input is a loud `ERROR:` that changes nothing. The calculator, `example`, and workspace commands are paused mid-job so a stale result cannot answer it or rewind it, and using the calculator after a campaign clears it onto the next layout. Campaign state rides in the snapshot after the workspace record (nonzero layouts add a trailing `grade-variant-N` marker line); legacy snapshots restore unchanged, and inconsistent or score-minting campaign snapshots are rejected.

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **ID Roc game workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T05:54:57Z` / `2026-12-30T23:54:57-06:00` (base commit `03fa390debce7ca11d6a660c574bac910611105c`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "grade-gpa-calc"`, `name = "Grade & GPA Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/grade-gpa-calc"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/grade-gpa-calc-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 1,328 lines; 28 inline `expect` checks at `L1099-1321`):** `title = "Grade & GPA Calculator"` and `app_id = "grade-gpa-calc"` (`L185-186`), `wants = |_model| "{}"` (`L38-39`), `web/build.sh` emits `grade-gpa-calc-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
