# Paper, Photo & Ring Size Reference

Enter `paper A4` for paper dimensions: A4 is 210 × 297 mm, which is 8.27 × 11.69 in. The paper table covers the ISO 216 A series (`A0`–`A6`) and the North American sheets (`letter`, `legal`, `tabloid`) at their exact inch definitions, so letter converts to exactly 8.50 × 11.00 in. Enter `photo 4x6` for standard print sizes (`4x6`, `5x7`, `8x10`), shown in inches and millimetres. Commands and size names are case-insensitive (`Paper a4`, `PAPER Letter`, `Photo 4X6` all work). Enter `ring 7` for a ring size (`3` to `13` in `0.5` half-size steps): US 7 is 54.4 mm in circumference, 17.3 mm inside diameter, EU size 54.

Inch values are computed from the millimetre dimensions (inches = mm / 25.4) in exact integer arithmetic, rounded once at display. Ring circumference follows the standard US sizing progression (about 2.55 mm per size, anchored at US 7 = 54.4 mm). This is a size reference only; comparing a specific image's print layout and crop lives in `print-fit`. Invalid entries leave the previous result intact.

## Size Quiz

Enter `play` for a 6-round multiple-choice quiz drawn from this app's own size data (A-series dimensions and halving, Letter vs A4, Legal/Tabloid, photo prints, what fits inside A4). **GOAL: answer round 6 correctly with a life to spare** — a wrong final answer loses the quiz even with lives left. Answer with `answer <1-4>` or a bare `1`–`4`. Later rounds pay more points, streaks add a bonus, and wrong answers cost one of your 3 lives, with a danger warning at one life left. The reference utility (including `example`) is locked while a quiz is running, and any previous lookup is hidden until the quiz ends, so it cannot give answers away. `hint` buys a clue for 30 points per campaign level (refused, uncharged, until you have earned enough; once per round), `undo` only hides a paid hint without refunding it — answers are final, so undo never refunds points or lives, un-reveals an answer, or resurrects a finished quiz — and `quit` returns to the reference utility while keeping your campaign for the next `play`. Winning or losing earns a grade (S/A/B/C/D); after a win `next` starts a harder campaign (tougher table from campaign 2, double-or-more points, pricier hints, 2 lives from campaign 3, capped at campaign 9), and after a loss `next` or `play` retries the same campaign. The host seed and the campaign rotate the question order and the seed rotates the option order, so no memorised answer sequence carries across seeds or campaigns. The view declares state-aware controls as exact command strings, e.g. `Buttons: [play] [paper A4] [photo 4x6] [ring 7] [help]` when idle and `Buttons: [1] [2] [3] [4] [hint] [quit]` mid-quiz (`[undo]` appears only while a paid hint is showing). `reset` restarts the current campaign without wiping your reference lookup, campaign, or seed. Every rejected command explains itself and changes nothing.

## Manifest and protocol contract

From `app.toml` and `core/App.roc`:

- **App ID / Name / Route**: `paper-size-ref` / `Paper, Photo & Ring Size Reference` / `/paper-size-ref`
- **Mode & Surface**: `mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/paper-size-ref-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`
- **Wants & Records**: `wants = |_model| "{}"` (no host capabilities requested); `records = |model| Panel.records(panel(model))`
- **Commands & Input limit**: `paper <size>`, `photo <size>`, `ring <us-size>`, `play`, `answer <1-4>` (or bare `1`–`4` while playing), `hint`, `undo` (hides a paid hint only), `next`, `quit`, `help`, `example` (`paper A4`, locked mid-quiz like the other reference lookups), and `reset` (restarts the campaign, keeping the reference lookup, campaign, and seed). Commands and size names are case-insensitive. Single-line input is capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`); longer lines return `"Use at most 400 UTF-8 bytes. Enter help for an example."`.
- **Snapshot & Restore**: seed-0 utility-only models snapshot as the plain-text command string (`Str.join_with(model.words, " ")`), and legacy `"paper "` / `"photo "` / `"ring "` snapshots restore game-off. Otherwise `snapshot` emits a `quiz3|...` record carrying the words, message, full game state (including undo state), and the seed, which `restore` round-trips exactly. Legacy `quiz2|...` records (no seed field) still restore with seed 0. Restore validates the record before trusting it — exact part count, canonical numbers/booleans, a real reference lookup, and a game state reachable under the rules — and anything forged or malformed falls back to `init(0)`.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `core/App.roc` contains 50 `expect` tests.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Or from the repository root via `nix develop ./pkgs/id --command`:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/paper-size-ref/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-size-ref/stdio/build.sh
```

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
