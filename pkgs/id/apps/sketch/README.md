# Sketch

Pure multi-platform Roc vector canvas (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Vector shapes (`rect`, `line`, `circle`, `text`) and freehand strokes.
- Preview-only transient drafts excluded from committed strokes and snapshots.
- Owner-scoped undo tombstones and redo-as-new-stroke (`copy_of` provenance).
- Pressure honesty (only stylus strokes with declared pressure emit pressure samples).
- SVG, Screen JSON v1, Semantic JSON v1, and escape-free `roc-stdio` rendering.
- **Copy-the-target challenge:** `challenge` starts 5 escalating rounds (rect/circle/line/text/rect, placement tolerance 25→5); draw a fresh copy of the target, then `check`. `hint` reveals the exact spot (−25), `next` advances after a cleared round. Score/streak/3 lives, `DANGER` on the last life, win/lose with S/A/B/C/F grade. Existing canvas strokes are preserved and cannot satisfy a target.

## Platforms & Contract

- **App metadata (`app.toml`):** `id = "sketch"`, `name = "Sketch"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web interface:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/sketch"`, `wasm_bundle = "web/sketch-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & I/O:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` and 11 inline `expect` tests in `core/App.roc`)

## Commands & Events

- **WASM / World JSON events (`update`):** `BeginDraft`, `AppendDraftVertices`, `ConfirmStroke`, `AddShape`, `UndoOwnStroke`, `CopyOwnStroke`, `Redeliver`, and `ChallengeStart`/`ChallengeCheck`/`ChallengeHint`/`ChallengeNext` (with `SKT1` JSON `snapshot`/`restore`; legacy snapshots without challenge state restore idle).
- **Stdio line commands (`stdio_update`):** `rect|line|circle|text <id> <x> <y> [label]`, `undo <id>`, `copy <new> <old>`, `challenge`, `check`, `hint`, `next`, `svg`, `list`, `reset`, `clear`, `help`/`usage`, and `quit`.

## Hosts and Checks

Run these commands in the pinned ID build environment on a Fleet runner from this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
