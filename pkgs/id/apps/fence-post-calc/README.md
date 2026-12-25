# Fence Post & Railing Spacing Calculator

Enter `posts 12 1.8` for a fence run: a 12 m run with a maximum spacing of 1.8 m needs 7 bays and therefore 8 posts, at an even spacing of 1.714 m — the bay count is the ceiling of run / maximum spacing, so the even spacing never exceeds the maximum. Add a gate width as a fourth number (`posts 12 1.8 3`) to deduct the gate opening from the run before spacing; the gate itself needs one post at each side.

Enter `balusters 2000 90` for a railing: a 2000 mm railing with 90 mm balusters needs 10 balusters, leaving 1100 mm of clear space spread over 11 gaps (both ends included) — exactly 100 mm per gap, meeting the 100 mm maximum-gap rule. The app picks the smallest baluster count whose gaps all stay at or under 100 mm. All arithmetic is exact integer arithmetic (centimetres and millimetres), rounded once at display. Invalid entries leave the previous result intact.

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

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata (`app.toml`)

- **App:** `fence-post-calc` (`Fence Post & Railing Spacing Calculator`, `0.1.0`), web adapter route `/fence-post-calc`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/fence-post-calc-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`; 28 `expect` tests in `core/App.roc`)

## Challenge campaign

Type `play` for an 8-job arcade campaign: exact post and baluster counts for fence runs, gates and railings. Three tries per job, three lives, staged `hint`s that shave the award, `undo` for one move, `next` after a win or loss, `quit` to leave. `+`/`-` sets your pick and `answer` commits it (or `answer <n>`, or a bare number); the button row and Panel actions drive the same commands as the text box. The calculator is paused mid-job so a stale result cannot answer it, and using the calculator after a campaign clears it. Campaign state rides in the snapshot after the calculator command; legacy snapshots restore unchanged.
