# Diff & Patch Hunk Viewer

Paste a unified diff, as `git diff`, `git format-patch` or `diff -u` print it, and read it a hunk at a time.

1. Enter `paste`, then send the diff one line at a time (a host that sends several lines at once is fine too), then `end`. `cancel` drops the paste and keeps the previous diff.
2. The summary counts files, hunks and added and removed lines, per file and per hunk, with each hunk's `@@ -a,b +c,d @@` header. `stats` (or `summary`) comes back to it.
3. `hunk [n]` shows one hunk as pasted, and `side [n]` shows it side by side with old line numbers on the left and new ones on the right; removed lines pair with the added lines that follow them. Omitting `n` reuses the currently focused hunk (or hunk `1` from the summary). `next` and `prev` move between hunks in the current view.

`example` loads a worked diff: one file, `greet.txt`, with two hunks. The first, `@@ -1,3 +1,4 @@`, replaces `world` with `there` and `friend` (+2 -1); the second, `@@ -10,4 +11,5 @@`, replaces `two` and `three` with `2`, `3` and `4` (+3 -2). In all, +5 -3.

`challenge` starts an arcade quiz over diff maths: 6 rounds of built-in example-style hunks, escalating from counting added/removed lines to new-file start and line numbers, net growth, and total changed lines. Answer with `answer <n>` or a bare number while a round is live; a correct answer scores 100 + 25 per streak step, a wrong answer costs one of 3 lives and retries the round (with a `DANGER` warning on the last life), and `hint` costs 25 points once per round. Clearing all 6 rounds shows a `WIN!` banner with a grade (600+ earns grade B or better, a perfect run scores 975 for grade S); running out of lives shows `LOSE!` with a grade. After either, `next` starts a harder set (level up after a win, retry after a loss) — mid-round `next` still means next hunk — and `challenge off` quits back to the diff. The view declares a `[Challenge] [Hint] [Next] [Help]` button row (the default-controls deck).

Hunks are read by the line counts in their headers, so a removed line that starts `---` or an added line that starts `+++` stays part of the hunk, and an empty line inside a hunk counts as context. File names come from `+++` lines (or `---` for a deleted file) and `diff --git` lines; a file with only a mode change shows with no hunks. Text around the diff, such as a commit message, is skipped.

A hunk that ends before its header's counts, a line that does not fit them, an added or removed line outside any hunk, a malformed header or a paste with no hunks is reported with its line number, and the previous diff is kept. A diff can have up to 2000 lines of up to 400 bytes each; a view shows up to 40 lines. Commands are at most 160 bytes. `help`, `reset`, and `clear` work on every host (`reset` and `clear` both return to `init(0)`). It makes no network requests (`wants` returns `"{}"`).

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "diff-patch-view"`, `name = "Diff & Patch Hunk Viewer"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/diff-patch-view"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/diff-patch-view-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 61 inline `expect` tests)
- **Adapter build outputs:** `program/diff-patch-view.wasm`, `web/diff-patch-view-web.wasm`, and `stdio/diff-patch-view-stdio`

## Persistence & Hosts

`pin` and `unpin` toggle `persistence_hint` between `auto_saved` and `pinned_permanent` (starting at `ephemeral` on an untouched workspace). Pasted diffs are bounded in `paste_line` so their JSON-escaped `id.workspace/v1` snapshot and `graph_proposal` each stay within 65,536 bytes (rejecting overflowing pastes while preserving the previous diff). Snapshots use `id.workspace/v1` JSON including the challenge state in a `game` field (`""` when idle, else an encoded level/round/score/lives/streak/hinted/state/event string, so a mid-challenge snapshot restores exactly; legacy snapshots without the field, and legacy `dpv1`, restore idle) (with legacy `dpv1` restore migration) and bounded `RocJson.decode_bounded(raw, 65536)` validation, rejecting control bytes (`< 0x20` except tab) and failing closed to the initial state on corrupt, wrong-schema, wrong-`app_id`, or oversized payloads. `records` emits `workspace_schema`, `persistence_hint`, `workspace_export`, `graph_proposal` (`Graph.plan_with_limits` 64 ops / 65,536 bytes), and a byte-exact `id.backup/v2` BLAKE3 manifest (`developing-today/id/node-backup-manifest/v2\0`).

## Build and Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/diff-patch-view/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/diff-patch-view/stdio/build.sh
node pkgs/id/apps/diff-patch-view/test-web.mjs
```
