# Instagram Photo Feed

Multi-platform Roc photo & media feed (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Albums and BLAKE3 content-addressed media references.
- Strict MIME validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`) and 256 MiB max size enforcement.
- UTF-8 captions, likes, comments, Semantic JSON v1 (`Ui.render_json`), and escape-free `roc-stdio` line CLI.
- **Arcade challenge mode:** 8 escalating rounds over the upload gate and feed counters — which MIME is allowed, which upload is refused and why (bad MIME vs oversize, exact 256 MiB cap, size-checked-before-MIME), and likes/comments counting. The init seed rotates each round's choice order (seed 0 keeps the canonical order), so a memorised digit sequence does not replay across seeds. 3 lives, streak scoring (100 + 25/round step + 10/streak; a no-hint perfect run scores 1780), `hint` costs 30 score once per round — any part the score cannot cover is owed from the next correct answer, so a hint is never free, and re-reading it on a retry is not charged again. `next` advances to a harder round after a win and retries the same round after a loss; a wrong answer withholds the correct choice and explanation until the round is cleared or the game is lost, so the retry is a real guess. `DANGER: last life!` warning on the final life, win/lose with an S/A/B/C/D/F grade (win: S ≥ 1700, A ≥ 1550, B ≥ 1450, else C; lose: D ≥ 600, else F). The view always shows the goal/score/round/lives/streak HUD and the declared button row `Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]` for host default controls, the text box, and the Quake terminal; every label parses verbatim as a command.

## Arcade commands

`challenge` (or `play`/`restart`) starts or restarts a run, preserving the feed; answer with `answer <n>` or a bare `1`-`4` (out-of-range bare digits in the arcade reply `invalid_answer` and cost nothing); `hint` (−30 score, owed if the score is short), `next`, and `quit`/`lab` to leave the arcade back to the feed (`quit` while idle still exits as before; bare digits while idle stay `unknown_command`). Commands are case-insensitive, while caption/album/comment text keeps its case. All feed commands (`caption`, `album`, `like`, `comment`, `list`, `help`) and records are unchanged when idle, and feed commands during a run do not disturb it. Snapshots stay `IG1` with additive `arcade` (`phase:round:score:lives:streak:hint:last_win:hint_debt`) and `seed` fields; legacy IG1 snapshots without them restore to an idle arcade in the canonical seed-0 order, and the legacy 7-field arcade form restores with zero hint debt. Structurally impossible arcade states in a snapshot (round outside 1–8, lives above 3, score/streak beyond a perfect run through the rounds cleared, won before round 8, …) restore to an idle arcade with the feed preserved instead of crashing or minting points.

## Platforms and verification

Declared in `app.toml` and `core/App.roc`:

- **Identity & genres:** `id = "instagram"`, `name = "Photo Feed"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web interface:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/instagram"`), `wasm_bundle = "web/instagram-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`)
- **Purity, permissions & wants:** `purity = "impure"`, `permissions = ["media.put"]`; `core/App.roc` currently emits `wants = |_model| "{"v":1,"subscribe":["media"],"requests":[]}"` and defines 12 inline `expect` tests (feed, MIME/size refusal, snapshot, arcade win and lose playthroughs, hint/next/lab, mid-challenge snapshot + legacy IG1 restore, idle preservation, plus regressions for hint debt/withheld reveal, seed rotation + seed snapshot, button labels/case-insensitive commands/restart, and tampered-snapshot/grade-band handling)

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
