# Diff & Patch Hunk Viewer

Paste a unified diff, as `git diff`, `git format-patch` or `diff -u` print it, and read it a hunk at a time.

1. Enter `paste`, then send the diff one line at a time (a host that sends several lines at once is fine too), then `end`. `cancel` drops the paste and keeps the previous diff.
2. The summary counts files, hunks and added and removed lines, per file and per hunk, with each hunk's `@@ -a,b +c,d @@` header. `stats` (or `summary`) comes back to it.
3. `hunk [n]` shows one hunk as pasted, and `side [n]` shows it side by side with old line numbers on the left and new ones on the right; removed lines pair with the added lines that follow them. Omitting `n` reuses the currently focused hunk (or hunk `1` from the summary). `next` and `prev` move between hunks in the current view.

`play` starts an 8-round arcade challenge over built-in sample diffs: count added, removed or context lines, files changed, and (in the later rounds, summarised by their hunk headers) work the counts out from `old = context + removed` and `new = context + added`. Every answer is counted by the app's own parser over the sample. The campaign variant comes from the host seed and advances on every new campaign, so a memorised answer list does not carry over, and the `example` diff below is deliberately not round 1's sample. Answer with `guess <n>` or a bare number, or move the pick with `+` / `-` (`up` / `down` = 10) and commit it with `guess`. Three tries a round, three lives a campaign, too-high/too-low and close feedback, a `GOAL` line and `DANGER` stakes (emphasised on the last try or life), one `hint` per round shaving 15 off the award (repeating it is refused with no extra charge), streaks raising the award, and a grade (S/A/B/C for a win, D/F for a loss) at the end. Failing a round costs a life, does not reveal the answer, and reshuffles the sample variant, so probing or deliberately failing cannot be farmed into the retry. `score` shows the HUD; `next` or `again` starts a fresh campaign after a win or loss (while idle, `next` still moves to the next hunk), `quit` leaves, and `reset` restarts the campaign while keeping the loaded diff and pin (while idle it changes nothing and says so). The viewer — paste, stats, hunk/side navigation, pin, example, clear — pauses mid-round, keeping the loaded diff untouched. The view declares a state-aware verbatim `Buttons:` row (for example `Buttons: [Hint] [Guess] [+] [Score] [Quit]` at a round's start, dropping `[Hint]` once used and `[-]`/`[+]` at the pick bounds, `[Play] [Example] [Help]` while idle) plus matching panel actions; commands ignore case and brackets, so `[Play]`, `PLAY` and `play` are the same, aliases such as `answer`, `clue` and `plus` work, and a known verb with stray extra words is refused with a notice and changes nothing. Challenge state rides in snapshots as a checksummed `; game ...` suffix, so editing the score in a snapshot drops the campaign on restore (the diff still restores), while legacy snapshots restore idle.

`example` loads a worked diff: one file, `greet.txt`, with two hunks. The first, `@@ -1,3 +1,4 @@`, replaces `world` with `there` and `friend` (+2 -1); the second, `@@ -10,4 +11,5 @@`, replaces `two` and `three` with `2`, `3` and `4` (+3 -2). In all, +5 -3.

Hunks are read by the line counts in their headers, so a removed line that starts `---` or an added line that starts `+++` stays part of the hunk, and an empty line inside a hunk counts as context. File names come from `+++` lines (or `---` for a deleted file) and `diff --git` lines; a file with only a mode change shows with no hunks. Text around the diff, such as a commit message, is skipped.

A hunk that ends before its header's counts, a line that does not fit them, an added or removed line outside any hunk, a malformed header or a paste with no hunks is reported with its line number, and the previous diff is kept. A diff can have up to 2000 lines of up to 400 bytes each; a view shows up to 40 lines. Commands are at most 160 bytes. `help`, `reset`, and `clear` work on every host (`reset` restarts the campaign and keeps the diff and pin; `clear` drops only the diff, keeping the pin and any finished score, and pauses mid-round, so `quit` first). It makes no network requests (`wants` returns `"{}"`).

## Manifest & Platforms

From `app.toml`:

- **Identity:** `id = "diff-patch-view"`, `name = "Diff & Patch Hunk Viewer"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/diff-patch-view"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/diff-patch-view-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` at `core/App.roc:37`, covered by 65 inline `expect` tests)
- **Adapter entrypoints & outputs:** `program/main.roc` and `web/main.roc` expose `App.program` (`program/diff-patch-view.wasm`, `web/diff-patch-view-web.wasm`), while `stdio/main.roc` exposes `App.stdio_program` (`stdio/diff-patch-view-stdio`)

## Persistence & Hosts

`pin` and `unpin` toggle `persistence_hint` between `auto_saved` and `pinned_permanent` (starting at `ephemeral` on an untouched workspace). Pasted diffs are bounded in `paste_line` so their JSON-escaped `id.workspace/v1` snapshot and `graph_proposal` each stay within 65,536 bytes (rejecting overflowing pastes while preserving the previous diff). Snapshots use `id.workspace/v1` JSON (with legacy `dpv1` restore migration); a live or finished challenge appends a validated, checksummed `; game <level> <score> <lives> <tries> <status> <hints> <streak> <pick> <variant> <campaigns> <seed> <check>` suffix line (dropped rather than the diff if it would cross the 65,536-byte bound; a legacy 8-field suffix without variant/checksum still restores as variant 0, and inconsistent or over-cap fields drop the campaign while keeping the diff), and an idle snapshot is byte-for-byte the workspace JSON, so legacy snapshots restore with no game running and bounded `RocJson.decode_bounded(raw, 65536)` validation, rejecting control bytes (`< 0x20` except tab) and failing closed to the initial state on corrupt, wrong-schema, wrong-`app_id`, or oversized payloads. `records` emits `workspace_schema`, `persistence_hint`, `workspace_export`, `graph_proposal` (`Graph.plan_with_limits` 64 ops / 65,536 bytes), and a byte-exact `id.backup/v2` BLAKE3 manifest (`developing-today/id/node-backup-manifest/v2\0`).

## Build and Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/diff-patch-view/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/stdio/build.sh
node pkgs/id/apps/diff-patch-view/test-web.mjs
```

- `program/build.sh` outputs `program/diff-patch-view.wasm` and `web/build.sh` outputs `web/diff-patch-view-web.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`); `web/build.sh` also checks `wasm_size_budget diff-patch-view diff-patch-view-web.wasm`.
- `stdio/build.sh` outputs `stdio/diff-patch-view-stdio` (`--target=x64musl`).
- All three `build.sh` scripts reject any CLI arguments (`exit 2`).
- `test-web.mjs` loads `web/diff-patch-view-web.wasm` via `../../examples/roc-web-wasm/web/runtime.mjs` (`WebWasmApp`) and verifies the WASM app against a seeded unified-diff generator that independently counts files, hunks, and added/removed lines.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` protocol (`core/App.roc:36-37`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in `app.toml`.

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "diff-patch-view"`, `name = "Diff & Patch Hunk Viewer"`, `version = "0.1.0"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/diff-patch-view-web.wasm"`, `purity = "pure"`, `permissions = []`), `core/App.roc` (`program` at `L12-22`, `stdio_program` at `L24-29`, `wants = |_model| "{}"` at `L36-37`, `layout` at `L45-46`, `snapshot` at `L1234-1235`, `restore` at `L1382-1383`, `records` at `L1440-1441`, and 65 inline `expect` checks), `test-web.mjs`, and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
