# Paper, Photo & Ring Size Reference

Enter `paper A4` for paper dimensions: A4 is 210 × 297 mm, which is 8.27 × 11.69 in. The paper table covers the ISO 216 A series (`A0`–`A6`, case-sensitive) and the North American sheets (`letter`, `legal`, `tabloid`) at their exact inch definitions, so letter converts to exactly 8.50 × 11.00 in. Enter `photo 4x6` for standard print sizes (`4x6`, `5x7`, `8x10`), shown in inches and millimetres. Enter `ring 7` for a ring size (`3` to `13` in `0.5` half-size steps): US 7 is 54.4 mm in circumference, 17.3 mm inside diameter, EU size 54.

Inch values are computed from the millimetre dimensions (inches = mm / 25.4) in exact integer arithmetic, rounded once at display. Ring circumference follows the standard US sizing progression (about 2.55 mm per size, anchored at US 7 = 54.4 mm). This is a size reference only; comparing a specific image's print layout and crop lives in `print-fit`. Invalid entries leave the previous result intact.

## Size Quiz

Enter `play` for a 6-round multiple-choice quiz drawn from this app's own size data (A-series dimensions and halving, Letter vs A4, Legal/Tabloid, photo prints, what fits inside A4). Answer with `answer <1-4>` or a bare `1`–`4`. Later rounds pay more points, streaks add a bonus, and you have 3 lives — wrong answers cost a life, with a danger warning at one life left. `hint` shows a clue for 30 points (once per round), `undo` takes back the last answer or hint, and `quit` returns to the reference utility. Winning or losing earns a grade (S/A/B/C/D); `next` then starts a harder campaign with tougher questions and double points (refused mid-game). Campaign 1 answers are 1, 2, 2, 3, 4, 3; campaign 2 answers are 2, 3, 3, 2, 1, 2. The view shows a `[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]` button row.

## Manifest and protocol contract

From `app.toml` and `core/App.roc`:

- **App ID / Name / Route**: `paper-size-ref` / `Paper, Photo & Ring Size Reference` / `/paper-size-ref`
- **Mode & Surface**: `mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/paper-size-ref-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`
- **Wants & Records**: `wants = |_model| "{}"` (no host capabilities requested); `records = |model| Panel.records(panel(model))`
- **Commands & Input limit**: `paper <size>`, `photo <size>`, `ring <us-size>`, `play`, `answer <1-4>` (or bare `1`–`4` while playing), `hint`, `undo`, `next`, `quit`, `help`, `example` (`paper A4`), and `reset`. Single-line input is capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`); longer lines return `"Use at most 400 UTF-8 bytes. Enter help for an example."`.
- **Snapshot & Restore**: utility-only models snapshot as the plain-text command string (`Str.join_with(model.words, " ")`), and legacy `"paper "` / `"photo "` / `"ring "` snapshots restore game-off. Once a quiz has started, `snapshot` emits a `quiz2|...` record carrying the words, message, and full game state (including undo state), which `restore` round-trips exactly; anything else falls back to `init(0)`.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `core/App.roc` contains 29 `expect` tests.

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
