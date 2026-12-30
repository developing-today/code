# chmod and umask Helper

Enter `mode 751` or `mode 4751` to read an octal mode (3-digit or 4-digit with `setuid`/`setgid`/`sticky`) in every form at once: symbolic form (plus `s`/`S`/`t`/`T`), owner/group/other classes, and special bits. Enter a nine-character symbolic form with `symbolic` to go the other way.

- `umask 022 666` applies a mask (`requested AND NOT mask`).
- `delta 644 +w`, `delta 775 g-w`, or comma-separated symbolic clauses apply permission changes to a 3-digit or 4-digit octal mode.
- `table 751` or `table 4751` prints a binary/octal/symbolic permission breakdown table.
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.
- Commands are canonicalised first: verb case and extra whitespace do not matter (symbolic `S`/`T` and preset names keep their case). Extra words after a no-argument command, and unknown commands, get an explanatory notice and change nothing — `reset junk` does not reset.

## Challenge mode

Type `play` for an 8-round arcade challenge over this calculator's own domain: guess the exact whole-number answer (`guess <n>` or a bare number, or move the pick with `+`/`-` — `up`/`down` move it by 10 — and commit with `guess`). Rounds escalate from symbolic-to-octal conversion, through decimal values and `umask` application, to special bits, symbolic `delta`, and a mixed final round. Leading zeros are fine; an unparseable guess costs no try. The view always shows a `GOAL` line and a state-aware `Buttons:` row whose labels are verbatim typed commands (`Buttons: play | help` when idle; `guess`, `hint`, `+`, `-`, `up`, `down`, `score`, `quit` mid-round; `next`, `score`, `help` after a finish). The same commands work in the text box and the Quake terminal.

- Three tries a round and three lives a campaign on the first run. A wrong guess says too high or too low (with a `Close!` flag within a tenth of the answer); failing a round costs a life and retries the same round, and a `DANGER` warning shows on the last life or try.
- A correct answer scores 60 + 20×tries-left + 10×round + 25×streak points (plus a rematch bonus, below). `hint` (alias `clue`) is capped at 2 per round and costs 15 points immediately; if the score cannot cover it, the shortfall becomes hint debt that later awards repay first. Debt is never refunded by `restart`, `reset`, `quit`, undo, or retry.
- `score` shows the live HUD (`Score`/`Debt`/`Round`/`Lives`/`Tries`/`Streak`/`Pick`/`Campaign`, under a `GOAL round n/8` prompt). Clearing round 8 wins (`YOU WIN!`); losing all 3 lives loses (`GAME OVER.`). Both finishes show an S–F grade. `next` or `again` starts an escalating rematch after a win or loss (campaign 2 allows 2 tries a round, campaign 3+ only 1, with +25 award per extra campaign level); quitting or resetting a finished game does not dodge the escalation. `restart` starts the current campaign over at once, `skip` gives up a round for a life, `quit` (alias `stop`) leaves mid-campaign, and `help` explains the commands.
- Legacy aliases still work: `challenge [seed]`/`start` start the (fixed) campaign, and `answer <n>` guesses.
- The calculator, example, and workspace pause while a round is live — guess, hint, or quit first — so they cannot be used as an oracle mid-round. `reset` is setup-preserving: calculator state, workspace, hint debt, and campaign difficulty survive; only live campaign progress clears. Challenge state rides in snapshots as a `; game …` suffix (debt and campaign appended); legacy snapshots without the new fields restore with campaign 1 and unpaid legacy hints converted to debt, suffix-free legacy snapshots restore idle, the idle snapshot is byte-identical (`""` when pristine), and forged unreachable states (impossible score/lives/tries/hints) are rejected to idle.

Invalid entries leave the previous mode intact. Saves use `Workspace.encode_lines` (`ws1`) plus the challenge suffix above; `restore` also accepts plain single-line commands and suffix-free legacy snapshots (restored idle). `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

## Hosts and checks

Use `example` to try it and `reset` to start over (setup-preserving, above). Each host uses the same pure Roc program and requests no permissions. `stdio` supports `records`, `snapshot`, `restore <text>`, `view`, and `quit`/`exit` with zero ANSI ESC bytes.

Run these commands from the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/chmod-bitmask/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/chmod-bitmask/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chmod-bitmask/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chmod-bitmask/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/chmod-bitmask/test-web.mjs
```

### Declared Manifest (`app.toml`)

- **App & Program:** `id = "chmod-bitmask"` (`name = "chmod and umask Helper"`), `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface (`[interfaces.web]`):** `mode = "adapter"`, `route = "/chmod-bitmask"` (with `wasm_bundle = "web/chmod-bitmask-web.wasm"` declared under `[platforms]`)
- **Purity, Permissions & Tests:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` at `core/App.roc:36-37` and 30 inline `expect` checks in `core/App.roc`)

## Host ABI & Platform Contracts

- **Host ABI specifications:** `program/main.roc` (`line 10`: `program = App.program`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md)); `web/main.roc` (`line 10`: `program = App.program`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` (`lines 12-19`: `program = Inspect.stdio_full(..., "chmod-bitmask")` with `App.stdio_program.view`) wraps `App.program` (`core/App.roc:22`) for `roc-stdio` ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability wants contract:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — `core/App.roc:36-37` returns `"{}"` (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` in `app.toml`.
- **Build pipelines:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are zero-argument scripts (exiting with status `2` on unexpected arguments): `program/build.sh` and `web/build.sh` build `program/chmod-bitmask.wasm` and `web/chmod-bitmask-web.wasm` via `roc build --target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, and `wasm-tools strip`/`validate` (with `web/build.sh` also enforcing `wasm_size_budget`), while `stdio/build.sh` builds `stdio/chmod-bitmask-stdio` via `--target=x64musl`.

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `5e8aba6169de`:

- **Identity & routing:** `id = "chmod-bitmask"`, `name = "chmod and umask Helper"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/chmod-bitmask"`, `wasm_bundle = "web/chmod-bitmask-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`core/App.roc:36-37`) with zero host capability requests and `30` inline `expect` assertions (`core/App.roc:1023-1373`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:12-19` bind `App.program` / `App.stdio_program.view` with zero code-level manifest drift.
