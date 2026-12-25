# Roof Pitch & Rafter Length Calculator

Enter `pitch 6 12` for a rise over a run: a 6:12 pitch is 26.57 degrees and a 50.0% grade. The angle is computed by integer CORDIC vectoring in microdegrees — no floating point anywhere — and matches published pitch tables (12:12 is exactly 45.00 degrees).

Enter `rafter 6 12 2` to add a horizontal overhang: the slope length per unit run is sqrt(6^2 + 12^2) = 13.4164 (integer Newton square root), so the rafter covering run 12 plus overhang 2 is 14 * 13.4164 / 12 = 15.65. Enter `area 15.65 10 10` for material area: a 15.65 slope length over a 10 building length is 156.50 square units, and with 10% waste, 172.15. All arithmetic is exact integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Challenge game

Type `play` to start an 8-job arcade campaign over the same roof maths: grade percent, pitch written as x:12, the 12:12 angle, Pythagorean rafter lengths (including one scaled by its overhang), slope area with waste (one slope, then two), and a rafter count along an eave. Every job has an exact integer answer — too low falls short, too high overshoots. You get 3 tries per job and 3 lives per campaign; running out of tries costs a life and retries the job, and running out of lives ends the campaign. Clearing a job awards `50 + 25*level + 25*unused tries + 10*streak - hint cost` points (staged hints cost 15, then 20, then 25 more), a miss costs 10 points, and a perfect run scores 1980 for grade S (A at 1500+, B at 1100+, C at 700+, else D; a loss grades D/E/F by the job reached). `next` after a win starts a harder rematch bank with one fewer life (floor 1); after a loss it retries at three lives.

Commit an answer with `answer <n>`, a bare number, or set a pick with `+100` / `+10` / `+` / `-` and commit it with `answer` — a button-only run can clear all 8 jobs that way. Commands are case-insensitive (`PLAY`, `Answer 25`, `Pitch 6 12` all work, and calculator snapshots stay canonical lowercase). `hint` gives up to 3 staged hints per job, `undo` restores the pick only (tries, hints, lives and score are never refunded, so a miss or hint cannot be taken back to brute-force a job), `score` shows the campaign state and grade thresholds, `quit` leaves the game keeping the calculator setup, and `reset` clears the campaign while preserving that setup. Invalid or extra-word commands explain themselves and use nothing. Every state declares the verbatim row `Buttons: [play] [+100] [+10] [+] [-] [answer] [hint] [undo] [next] [quit] [reset]`, matching the exact accepted commands for the default-controls deck, text box and terminal, with Panel actions for the same commands plus `help`. The calculator and `example` are paused mid-job (quit first) so neither can oracle or clear a running job; using the calculator after a win or loss clears the campaign and says so. DANGER lines flag the last try, the last life, and both together, and job 8 is announced as the final job. Snapshots stay the plain calculator command while idle (legacy snapshots restore byte-identically), and a running or finished campaign appends a `game ...` suffix carrying level, score, lives, tries, pick, hints, streak, status and the one-step undo pick. Restore validates reachable states only — score at or below the perfect-run bound for the job, a win only at job 8 with the exact final pick, a loss only at zero lives/tries — so forged high-score or fake-win snapshots are rejected.

## Hosts and checks

Use `example` to try it (paused mid-job) and `reset` to clear a campaign while keeping the calculator setup. Each host uses the same pure Roc program (`id = "roof-pitch-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`) across all eight declared platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/roof-pitch-calc` (`mode = "adapter"`), and `wasm_bundle = "web/roof-pitch-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text, plus the `game ...` campaign suffix while a challenge is running or finished.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 26 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
