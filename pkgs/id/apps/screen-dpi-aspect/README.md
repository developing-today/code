# Screen DPI and Aspect Ratio

Enter `screen 1280 720 15.60 50` for a 15.60-inch display at 50% resolution scale. This gives 94.1 PPI, a 16:9 aspect ratio, a 13.60 × 7.65 inch display, and an equivalent 640 × 360 scaled grid (47.1 PPI on the same panel). The example is deliberately not any challenge round's setup. Use the visible panel diagonal, not the outside bezel.

Width and height are whole pixels from 1 to 16384; diagonal is 0.01 to 1000.00 inches; the optional scale defaults to 100 and accepts whole percentages from 1 to 400. Scaled dimensions round to the nearest pixel, with a minimum of one. Density and physical dimensions are rounded only at display precision using integer comparisons. Non-square pixels and bezel dimensions are not modeled.

Use `example` to fill the sample, `help` for commands or `reset` to clear.

Saves store the last valid measurement, and invalid input retains it. The web, terminal and world adapters use the same pure state and never read or upload anything.

## Challenge mode

Type `challenge` (or press `[Challenge]`; commands are case-insensitive and work identically from the buttons, text box, and Quake terminal) for six exact-answer rounds computed by the calculator's own density/dimension/scale maths: PPI ×10, scaled width, physical size in hundredths of an inch, and scaled PPI ×10. The seed rotates the round order. Answer with `answer N` (or a bare number); only the exact value counts. Each round allows 3 tries, scoring 100/60/30 by try plus a streak bonus of 10 per prior consecutive win; a wrong answer costs a try and the streak, with WARNING feedback, a DANGER line on the last try, and a DANGER line once the goal is unreachable. `hint` gives a method-only clue (no near-exact numbers) for 15 points, once per round, and only when the points are in hand — it is never free and cannot be refunded by undo. `next` advances after a round is decided (it cannot skip a live round, and `challenge` cannot restart a live set to erase losses). Reaching the 400-point goal after six rounds is a WIN (otherwise a LOSE), graded S/A/B/C/D against the goal; a perfect run scores 750. Pressing `next` after the finish banks the score into a harder set of six rounds (goal 1100, hints −30, streak carried over); `challenge` after the finish replays a fresh campaign and `reset` abandons everything. Invalid, mistimed, unknown and extra-word input always gets explanatory feedback and never costs a try, point or round.

The view always shows the score/goal/streak/wins/losses/tries line, the current goal, any DANGER line, and a state-aware `Buttons:` row declaring only actions valid right now (for example `Buttons: [Challenge] [Example] [Help] [Reset]` when idle, `Buttons: [Hint] [Help] [Reset]` only when a hint is actually affordable and unused, `Buttons: [Next] [Help] [Reset]` between rounds); every declared label typed verbatim, brackets included, works. During a live round the calculator and workspace are locked and any earlier calculation is masked, so the tool cannot answer its own round; between rounds they work again without touching challenge state. Challenge state is stored in snapshots under a `ch3` header (adding seed and hint-used fields) wrapping the unchanged legacy/`ws1` snapshot, so older saves — plain legacy, `ws1`, and `ch1`/`ch2` challenge saves — still restore; forged challenge snapshots that do not describe a reachable state are rejected. Idle seed-0 snapshots are byte-identical to before.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `screen 1280 720 15.60 50`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Platforms and build

Declared in `app.toml` (`id = "screen-dpi-aspect"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/screen-dpi-aspect"`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`
- **Surface**: `default_surface = "semantic"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 45 inline `expect` checks in `core/App.roc`

Build and test commands:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
