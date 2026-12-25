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
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`; 38 `expect` tests in `core/App.roc`)

## Challenge campaign

Type `play` for an 8-job arcade campaign: exact post and baluster counts for fence runs, gates and railings, in one of three seed layouts (`seed % 3`; layout 1 is the original job set). Goal: clear all 8 jobs. Three tries per job, three lives, a miss costs 10 points and a try, staged `hint`s (3 per job) take 15 points each off the award and stay bought even if a life is lost — losing a life retries the job without revealing the exact count. `undo` only reverses a `+`/`-` pick adjustment; hints and answers reveal information, so they are never refunded, and undo cannot resurrect a finished campaign. Win or lose, the final score carries a grade (S/A/B/C/D) and `next` restarts on the next layout, so a replay is never identical; `quit` leaves with the calculator setup preserved. `+`/`-` sets your pick and `answer` commits it (or `answer <n>`, `enter <n>`, or a bare number); stray arguments fail loudly without using a try.

Buttons: [play] [answer] [+] [-] [hint] [undo] [next] [quit] [reset] [help] — the declared button row, Panel actions, text box, and terminal all send these verbatim commands (capitalised forms work too). The calculator and workspace (templates, presets, history, pins, diagram, export, example) are paused mid-job so a stale result cannot answer or save-scum a job; using the calculator after a campaign clears it. Campaign state rides in the snapshot after the calculator command, with a `variant1`/`variant2` suffix when the layout is not the original; legacy snapshots restore unchanged on layout 1, and tampered snapshots with unreachable scores or inconsistent lives/tries/status are rejected.
