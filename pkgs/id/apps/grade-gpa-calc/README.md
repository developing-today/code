# Grade & GPA Calculator

All arithmetic is exact fixed-point integer arithmetic (zero floats), rounded once at display. Invalid entries leave the previous result intact.

- `needed 82 40 90` — solves the final-exam score required for a target grade (reports `102.0%` as out of reach; `needed 75 30 80` solves to `91.7%`).
- `gpa A 3 B+ 4` — computes GPA from letter grades and credits (`A+`, `A`, `A-`, `B+`, `B`, `B-`, `C+`, `C`, `C-`, `D+`, `D`, `D-`, `F`; whole credits `1`–`30`).
- `cumul <prior_gpa> <prior_credits> <grade> <credits>...` — combines a prior cumulative GPA with a new term's grades (e.g. `cumul 3.50 60 A 3 B- 3`).
- `target <prior_gpa> <prior_credits> <term_credits> <target_gpa>` (e.g. `target 3.20 45 12 3.30`) — solves the term GPA required to reach a target cumulative GPA with reachability status (`Already secured`, `Achievable`, or `Out of reach (above 4.00)`).
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Saves use `Workspace.encode_lines` (`ws1`); `restore` also accepts plain single-line commands. `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

## Host ABI & Platform Contracts

Declared in `app.toml` (`id = "grade-gpa-calc"`, `name = "Grade & GPA Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/grade-gpa-calc"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/grade-gpa-calc-web.wasm"`).
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []`; `core/App.roc` (28 inline `expect` checks) defines `wants = |_model| "{}"` at `core/App.roc:39`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `App.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/grade-gpa-calc-web.wasm`): binds `App.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Inspect.stdio_full(...)` via `id-midway-kit` (pairing `App.program` handlers with `App.stdio_program.view` for `"grade-gpa-calc"`)

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `stdio` supports `records`, `snapshot`, `restore <text>`, `view`, and `quit`/`exit` with zero ANSI ESC bytes.

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 28 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/grade-gpa-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/grade-gpa-calc/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/grade-gpa-calc/test-web.mjs
```

## Challenge campaign

Type `play` for an 8-job arcade campaign in four seed layouts (`seed % 4`; layout 1 is the original job set, so seed-0 hosts and legacy snapshots replay identically): exact needed-final percents and GPA hundredths (a 3.43 GPA is answered as 343). Three tries per job, staged `hint`s that shave the award and stay bought even if a life is lost (the exact answer is never revealed on a retry), `next` after a win or loss (preserving your calculator setup), `quit` to leave. Winning escalates the next campaign to a new layout with 2 lives; losing eases the retry to a new layout with 4 lives and grades F; quit, reset, calculator and `example` after a finished campaign also advance the layout, so revealed answers cannot be replayed for free. Grades run S (1800+, perfect is 1980) through F. `+`/`+10`/`+100` and `-`/`-10`/`-100` set your pick and `answer` commits it (or `answer <n>`, or a bare number), so a button-only win is feasible; `undo` takes back only the pick — tries, lives, hints and score already spent stand, and a finished campaign cannot be resurrected. Commands are case-insensitive (typing a button label like `Play` or `Reset` verbatim works, as do lowercase grade letters). The `Buttons:` row and Panel actions are state-aware — only labels that work verbatim in the current phase are shown (e.g. `Buttons: [Play] [Example] [Reset] [Help]` while idle, `[Answer] [+] [+10] [+100] [Hint] [Quit] [Reset] [Help]` on a fresh job) — and drive the same commands as the text box and terminal. Junk or extra-argument input is a loud `ERROR:` that changes nothing. The calculator, `example`, and workspace commands are paused mid-job so a stale result cannot answer it or rewind it, and using the calculator after a campaign clears it onto the next layout. Campaign state rides in the snapshot after the workspace record (nonzero layouts add a trailing `grade-variant-N` marker line); legacy snapshots restore unchanged, and inconsistent or score-minting campaign snapshots are rejected.
