# phpBB Forums

Multi-platform Roc forums & bulletin board app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
- Tombstone moderation hiding posts without renumbering, backed by an append-only audit log.
- Polls, data-only theme validation (rejecting executable scripts), and `app_result` stream compatibility.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- **Moderation Triage challenge** (below): an arcade mode over the forum's own moderation rules.

## Moderation Triage challenge

Type `challenge` (or tap `[Challenge]`) to play 6 escalating forum-moderation rounds — spam flood, pin-worthy answer, flame war, polite criticism, executable theme, tombstone arithmetic. The view and replies always declare a `GOAL:` line and a state-aware `Buttons:` row; every label works typed verbatim (case and brackets ignored, aliases canonicalised before recording), and the text box / Quake terminal drive the same commands. The seed rotates the option order (seed 0 keeps the legacy rotation). Extra words, empty input and out-of-range picks are loud `ERROR`s that consume no life, points or hint; picks are final — there is no undo refunding lives, tries, hints or score.

- **Lives & scoring:** 3 lives; a wrong pick costs a life and decays that round's points (100 → 60 → 30 at level 1, faster from level 2), correct picks add a streak bonus (+10 per consecutive correct, capped) and a capped level bonus. At 1 life the HUD shows `DANGER`. The HUD also shows banked score, hints used/cap, hint debt and best possible grade.
- **Hint:** `hint` costs 20 at level 1 (30/40/50 at higher levels), once per round and capped per level (3, or 2 from level 3). It is paid from score; any unpaid part becomes **debt** repaid from future points — hints are never free at score 0. Debt and hints-used survive `reset`, a lost set's retry, and `quit`, so they cannot be farmed away. The `[Hint]` button disappears when unavailable.
- **Win/lose:** clearing all 6 rounds is a WIN with a grade (S = flawless, hint-free and debt-free, then A/B/C/D); losing all 3 lives is a LOSE (grade F) and reveals the correct move.
- **Next:** after a WIN, `next` banks the score into a harder level (options re-rotated, a twist added, pricier/capped hints, faster point decay, level bonus capped, level capped at 20); after a LOSE it retries the level from the banked score with hints/debt carried over. `challenge` restarts fresh at level 1 (debt still carries over).
- **Reset vs quit:** `reset` replays the current level from the banked score, preserving forum state, seed, hints used and debt; `quit` returns to the forum tools with boards/topics/posts untouched (idle `quit` still exits the app). Forum and unknown commands are paused with feedback while a challenge runs, so nothing misfires.
- **Buttons:** idle declares `Buttons: [Challenge] [Help]`; mid-set `Buttons: [1] [2] [3] [4] [Hint] [Reset] [Quit] [Help]` (`[Hint]` only while available, no dead `[Next]`); after a set `Buttons: [Next] [Challenge] [Reset] [Quit] [Help]`.
- **Snapshots:** challenge state is stored additively (`challenge_*` fields). Idle with no debt and seed 0 adds nothing, so legacy snapshots restore byte-identically; legacy mid-set snapshots without debt/seed fields restore as debt 0 / seed 0. Forged snapshots are bounded (level/score/lives/tries/streak/hints/debt/seed capped, an active set with 0 lives restores as lost, feedback carrying a fake button row is replaced).

## Manifest metadata (`app.toml`)

- **App:** `phpbb` (`Forums`, `0.1.0`), web adapter route `/phpbb`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/phpbb-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["boards", "stream.post"]` (`core/App.roc` currently subscribes to `["boards"]` with empty `requests`; 16 `expect` tests in `core/App.roc`)

## Hosts and checks

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
