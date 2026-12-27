# Paper, Photo & Ring Size Reference

Enter `paper A4` for paper dimensions: A4 is 210 × 297 mm, which is 8.27 × 11.69 in. The paper table covers the ISO 216 A series (`A0`–`A6`, case-sensitive) and the North American sheets (`letter`, `legal`, `tabloid`) at their exact inch definitions, so letter converts to exactly 8.50 × 11.00 in. Enter `photo 4x6` for standard print sizes (`4x6`, `5x7`, `8x10`), shown in inches and millimetres. Enter `ring 7` for a ring size (`3` to `13` in `0.5` half-size steps): US 7 is 54.4 mm in circumference, 17.3 mm inside diameter, EU size 54.

Inch values are computed from the millimetre dimensions (inches = mm / 25.4) in exact integer arithmetic, rounded once at display. Ring circumference follows the standard US sizing progression (about 2.55 mm per size, anchored at US 7 = 54.4 mm). This is a size reference only; comparing a specific image's print layout and crop lives in `print-fit`. Invalid entries leave the previous result intact.

## Manifest and protocol contract

From `app.toml` and `core/App.roc`:

- **App ID / Name / Route**: `paper-size-ref` / `Paper, Photo & Ring Size Reference` / `/paper-size-ref`
- **Mode & Surface**: `mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/paper-size-ref-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`
- **Wants & Records**: `wants = |_model| "{}"` (no host capabilities requested); `records = |model| Panel.records(panel(model))`
- **Commands & Input limit**: `paper <size>`, `photo <size>`, `ring <us-size>`, `help`, `example` (`paper A4`), and `reset`. Single-line input is capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`); longer lines return `"Use at most 400 UTF-8 bytes. Enter help for an example."`.
- **Snapshot & Restore**: `snapshot` emits the plain-text command string (`Str.join_with(model.words, " ")`). `restore` accepts only strings starting with `"paper "`, `"photo "`, or `"ring "` (re-running `update(init(0), 1, text)`) and falls back to `init(0)` otherwise.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `core/App.roc` contains 15 `expect` tests.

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
