# Instagram Photo Feed

Multi-platform Roc photo & media feed (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Albums and BLAKE3 content-addressed media references.
- Strict MIME validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`) and 256 MiB max size enforcement.
- UTF-8 captions, likes, comments, Semantic JSON v1 (`Ui.render_json`), and escape-free `roc-stdio` line CLI.
- **Arcade challenge mode:** 8 deterministic escalating rounds over the upload gate and feed counters — which MIME is allowed, which upload is refused and why (bad MIME vs oversize, exact 256 MiB cap, size-checked-before-MIME), and likes/comments counting. 3 lives, streak scoring (100 + 25/round step + 10/streak), `hint` costs 30 score once per attempt, `next` advances to a harder round after a win and retries the same round after a loss, `DANGER: last life!` warning on the final life, win/lose with an S/A/B/C/D/F grade. The view always shows the goal/score/round/lives/streak HUD and the declared button row `[Challenge] [Hint] [Next] [Help]` for host default controls, the text box, and the Quake terminal.

## Arcade commands

`challenge` (or `play`) starts a run; answer with `answer <n>` or a bare `1`-`4`; `hint` (−30 score), `next`, and `quit`/`lab` to leave the arcade back to the feed (`quit` while idle still exits as before; bare digits while idle stay `unknown_command`). All feed commands (`caption`, `album`, `like`, `comment`, `list`, `help`) and records are unchanged when idle. Snapshots stay `IG1` with one additive `arcade` string field (`phase:round:score:lives:streak:hint:last_win`); legacy IG1 snapshots without it restore to an idle arcade. Correct answers by round: 2, 3, 1, 4, 3, 2, 1, 4 (a no-hint perfect run scores 1780, grade S).

## Platforms and verification

Declared in `app.toml` and `core/App.roc`:

- **Identity & genres:** `id = "instagram"`, `name = "Photo Feed"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web interface:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/instagram"`), `wasm_bundle = "web/instagram-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`)
- **Purity, permissions & wants:** `purity = "impure"`, `permissions = ["media.put"]`; `core/App.roc` currently emits `wants = |_model| "{"v":1,"subscribe":["media"],"requests":[]}"` and defines 8 inline `expect` tests (feed, MIME/size refusal, snapshot, arcade win and lose playthroughs, hint/next/lab, mid-challenge snapshot + legacy IG1 restore, idle preservation)

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
