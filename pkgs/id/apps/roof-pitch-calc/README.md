# Roof Pitch & Rafter Length Calculator

Enter `pitch 6 12` for a rise over a run: a 6:12 pitch is 26.57 degrees and a 50.0% grade. The angle is computed by integer CORDIC vectoring in microdegrees — no floating point anywhere — and matches published pitch tables (12:12 is exactly 45.00 degrees).

Enter `rafter 6 12 2` to add a horizontal overhang: the slope length per unit run is sqrt(6^2 + 12^2) = 13.4164 (integer Newton square root), so the rafter covering run 12 plus overhang 2 is 14 * 13.4164 / 12 = 15.65. Enter `area 15.65 10 10` for material area: a 15.65 slope length over a 10 building length is 156.50 square units, and with 10% waste, 172.15. All arithmetic is exact integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Challenge game

Type `play` to start an 8-job arcade campaign over the same roof maths: grade percent, pitch written as x:12, the 12:12 angle, Pythagorean rafter lengths (including one scaled by its overhang), slope area with waste (one slope, then two), and a rafter count along an eave. Every job has an exact integer answer — too low falls short, too high overshoots. You get 3 tries per job and 3 lives per campaign; running out of tries costs a life and retries the job, and running out of lives ends the campaign. Clearing a job awards `50 + 25*level + 25*unused tries + 10*streak - 15*hints` points, a miss costs 10 points, and a perfect run scores 1980.

Commit an answer with `answer <n>`, a bare number, or set a pick with `+` / `-` and commit it with `answer`. `hint` gives up to 3 staged hints per job (each takes 15 points off that job's award), `undo` takes back one move, `score` shows the campaign state, `quit` leaves the game, and `next` starts again after a win or loss. The on-screen button row is `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]`, with Panel actions for Play, Answer, Hint and Next. The calculator is paused mid-job (quit first) so a stale result can never answer a job; using the calculator after a win or loss clears the campaign. While idle the view and records are exactly the calculator's; game rows appear only during or after a campaign. Snapshots stay the plain calculator command while idle (legacy snapshots restore unchanged), and a running or finished campaign appends a `game ...` suffix carrying level, score, lives, tries, pick, hints, streak, status and the one-step undo state.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program (`id = "roof-pitch-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`) across all eight declared platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/roof-pitch-calc` (`mode = "adapter"`), and `wasm_bundle = "web/roof-pitch-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text, plus the `game ...` campaign suffix while a challenge is running or finished.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 18 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
