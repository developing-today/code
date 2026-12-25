# phpBB Forums

Multi-platform Roc forums & bulletin board app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
- Tombstone moderation hiding posts without renumbering, backed by an append-only audit log.
- Polls, data-only theme validation (rejecting executable scripts), and `app_result` stream compatibility.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- **Moderation Triage challenge** (below): an arcade mode over the forum's own moderation rules.

## Moderation Triage challenge

Type `challenge` (or tap `[Challenge]`) to play 6 escalating forum-moderation rounds — spam flood, pin-worthy answer, flame war, polite criticism, executable theme, tombstone arithmetic. Each round offers 4 moves; pick with `answer <1-4>`, a bare number, or the on-screen buttons. Button labels parse verbatim (case and brackets ignored), and the Quake terminal drives the same commands.

- **Lives & scoring:** 3 lives; a wrong pick costs a life and decays that round's points (100 → 60 → 30), correct picks add a streak bonus (+10 per consecutive correct). At 1 life the HUD shows `DANGER`. Invalid answers cost nothing and say so.
- **Hint:** `hint` costs 20 points (once per round).
- **Win/lose:** clearing all 6 rounds is a WIN with a grade (S = flawless and hint-free, then A/B/C); losing all 3 lives is a LOSE (grade F) and reveals the correct move.
- **Next:** after a WIN, `next` banks the score into a harder set (options reshuffled, a twist added, +25 points/round/level); after a LOSE it retries the level from the banked score. `challenge` restarts fresh.
- **Quit/reset:** `quit` or `reset` during a challenge returns to the forum tools with boards/topics/posts untouched (idle `quit` still exits the app). Forum and unknown commands are paused with feedback while a challenge runs, so nothing misfires.
- **Buttons:** while a challenge runs the view declares `Buttons: [1] [2] [3] [4] [Hint] [Next] [Quit] [Help]`; after a set it declares `Buttons: [Next] [Challenge] [Quit] [Help]`. The HUD (level/round/score/lives/streak) only appears during/after a challenge; the idle view just mentions the game in the status bar and `help`.
- **Snapshots:** challenge state is stored additively (`challenge_*` fields) only while a challenge is active or finished, so idle/legacy snapshots restore byte-identically.

## Manifest metadata (`app.toml`)

- **App:** `phpbb` (`Forums`, `0.1.0`), web adapter route `/phpbb`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/phpbb-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["boards", "stream.post"]` (`core/App.roc` currently subscribes to `["boards"]` with empty `requests`; 9 `expect` tests in `core/App.roc`)

## Hosts and checks

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
