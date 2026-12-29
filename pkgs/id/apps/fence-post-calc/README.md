# Fence Post & Railing Spacing Calculator

Enter `posts 14 2.4` for a fence run: a 14 m run with a maximum spacing of 2.4 m needs 6 bays and therefore 7 posts, at an even spacing of 2.333 m — the bay count is the ceiling of run / maximum spacing, so the even spacing never exceeds the maximum. Add a gate width as a fourth number (`posts 14 2.4 1.1`) to deduct the gate opening from the run before spacing; the gate itself needs one post at each side. Runs and spacings are capped at 1000 m.

Enter `balusters 1800 90` for a railing: an 1800 mm railing with 90 mm balusters needs 9 balusters, leaving 990 mm of clear space spread over 10 gaps (both ends included) — 99 mm per gap, meeting the 100 mm maximum-gap rule. The app picks the smallest baluster count whose gaps all stay at or under 100 mm. Railing widths are capped at 1,000,000 mm. All arithmetic is exact integer arithmetic (centimetres and millimetres), rounded once at display. Invalid entries leave the previous result intact and say why.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in carpentry presets: `templates`, `template <name>` (`privacy`, `garden`, `picket`, `deck-rail`, `porch-rail`, `stair-rail`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII elevation diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the canonical snapshot string, which restores strictly and falls back to the initial state on malformed input.

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/fence-post-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/fence-post-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fence-post-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fence-post-calc/stdio/build.sh
```

## Manifest metadata (`app.toml`)

- **App:** `fence-post-calc` (`Fence Post & Railing Spacing Calculator`, `0.1.0`), `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program & web interface:** `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/fence-post-calc"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/fence-post-calc-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:74`; 46 `expect` tests in `core/App.roc`)

## Challenge campaign

Type `play` for an 8-job arcade campaign: exact post and baluster counts for fence runs, gates and railings, in one of three seed layouts (`seed % 3`; layout 1 is the original job set) at one of three difficulty tiers. Goal: clear all 8 jobs. Three tries per job, three lives, a miss costs 10 points and a try, and staged `hint`s (3 per job at tier 1, 2 at tier 2, 1 at tier 3) deduct 20/40/80 points from the job's award (floored at that award, so three hints on job 1 zero its 125-point award and cap an otherwise perfect clear at 1855, grade A — S starts at 1860) and stay bought even if a life is lost — losing a life retries the job without revealing the exact count, and buying every hint at tier 1 caps the grade at C. `undo` only reverses a pick adjustment (`++`/`+`/`-`/`--`); hints and answers reveal information, so they are never refunded, and undo cannot resurrect a finished campaign. Win or lose, the final score carries a grade (S/A/B/C/D/F; an early loss is an F). `next` after a win escalates (new layout, longer runs, fewer hints); `next` after a loss eases the tier down on a new layout. Quitting, resetting, or using the calculator/example after a finish also advances the layout, so revealed jobs never replay for free; `reset` keeps workspace presets and history. `answer` commits the pick (or `answer <n>`, `enter <n>`, or a bare number); stray arguments fail loudly without using a try, and capitalised commands work.

The Buttons row is state-aware and verbatim: idle shows `[play] [score] [reset] [help]`, mid-job shows `[answer]` plus the pick nudges (`[++]`/`[+]`/`[-]`/`[--]`) that can actually move, and `[hint]`/`[undo]` only while they are live, then `[score] [quit] [help]`, and a finished campaign shows `[next] [score] [quit] [reset] [help]` — the Panel actions, text box, and terminal all send these exact labels. The calculator and workspace (templates, presets, history, pins, diagram, export, example) are paused mid-job so a stale result cannot answer or save-scum a job, and workspace entries restore the calculator setup only, never a campaign. Campaign state rides in the snapshot after the calculator command, with a `variant1`..`variant8` suffix encoding layout and tier when either is non-default; legacy snapshots (no suffix, or `variant1`/`variant2`) restore unchanged at tier 1, and tampered snapshots with unreachable scores or inconsistent lives/tries/status are rejected.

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
- **Capabilities & `wants` protocol (`core/App.roc:73-74`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in `app.toml`.
