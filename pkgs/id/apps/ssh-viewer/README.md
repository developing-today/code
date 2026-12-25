# SSH Viewer

Multi-platform Roc SSH-2.0 viewer state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 4253 `SSH-2.0-id-ssh-viewer` protocol banner and `SSH_MSG_KEXINIT` (code 20) handshake state tracking.
- Host-key fingerprint store (`host -> SHA256:...`) with loud `host_key_mismatch` refusal on mismatch.
- `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`) rejecting unknown modes with `ERROR: unknown_display_mode`.
- `#5902` PTY vs OSC 133 capability separation: defaults to `osc133_command_blocks` (`raw_pty_granted: false`, `instance_bound: true`), emits structured escape-free OSC 133 JSON command blocks on `exec <cmd>`, and refuses `pty raw` without an explicit raw PTY grant (`ERROR: raw_pty_capability_required`).
- Arcade **challenge mode** (`challenge`): 6 escalating multiple-choice rounds about SSH, 3 lives, streak scoring, paid hints (debt when broke, never free), seed-rotated question order, and a harder banked-score run after game over. Every rejection is a loud `ERROR` + `DANGER:` notice and extra words are never silently ignored. Additive only — idle seed-0 records/snapshots are byte-identical to the viewer-only format.

## Commands

- `connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false]`
- `pin <host> <fingerprint>`
- `display <alternate|primary|text>`
- `exec <cmd>`
- `pty raw`
- `disconnect`
- `challenge` / `challenge off` (aliases: `play`, `start`, `challenge stop`)
- `answer <1-4>` (or bare `1`–`4` / `a`–`d`; `answer a`–`d` and `answer one`–`four` also work; commands are case-insensitive)
- `hint` (once per round)
- `next`
- `restart` (fresh level-1 run at any time; viewer session untouched)
- `status` / `help`
- `quit` (exits the challenge back to the viewer while one is active; otherwise the usual viewer quit)

## Challenge mode

Type `challenge` (or tap `[challenge]` in the idle Buttons row) to start a 6-round multiple-choice run about SSH as implemented/documented by this app: the default port (22), host-key fingerprints and the `known_hosts` pin store (including this viewer's loud `host_key_mismatch` refusal), key types (ed25519/rsa/ecdsa), authentication methods, channels, and agent-forwarding risks.

- **Goal / HUD:** while a challenge is active the view shows a `CHALLENGE goal=win>=4/6 score=… round=…/6 correct=… lives=… streak=… level=…` HUD line, the current question with four numbered options, and the declared verbatim button row `Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]`, whose labels are exact commands the parser accepts, so the default-controls deck, the text box, and the Quake terminal all drive the same commands (`answer <n>`, bare `1`–`4`/`a`–`d`, case-insensitive). Idle shows `Buttons: [challenge] [help] [status]`; after game over `Buttons: [next] [challenge] [help] [challenge off]` — no dead buttons (`next` only appears when it works).
- **Lives:** 3 lives, one try per round. A wrong answer costs 1 life, resets the streak, and advances to the next round; running out of lives before round 6 loses the run. On the last life the HUD shows `DANGER: last life!`.
- **Scoring:** a correct answer scores `(100 + 25 × current streak) × level` (a perfect level-1 run is 100+125+150+175+200+225 = 975). `hint` shows a hint for the current round for **−25 pts** at level 1, **once per round**, without advancing it. A hint taken while broke is not free: the shortfall becomes `hint_debt`, repaid out of the next points earned (grades use the net score).
- **Win / lose:** finishing round 6 with **≥ 4/6 correct wins** (even if the last answer spent the last life), with grade **S** (score ≥ 900×level), **A** (≥ 650×level), **B** (≥ 500×level), or **C** (any other win). Otherwise the run ends with a `CHALLENGE LOSE` banner.
- **`next`:** refused mid-game (`next_available_after_game_over`). After game over, `next` **banks** the net run score and starts a harder run: level + 1 (max level 20), lives drop (level 2 → 2 lives, level 3+ → 1 life), hints cost 25×level pts, correct answers pay ×level, and the question order rotates. `challenge` after game over instead restarts fresh at level 1 with no banked score; `restart` does the same at any time, even mid-run.
- **Exiting:** `challenge off`, or `quit` while a challenge is active, returns to the viewer (any SSH session state is untouched). Viewer commands keep working during a challenge.
- **Question order:** the app seed (plus steps at start) rotates the 6-question order, and `next` rotates it again, so replays and harder runs are not the memorised sequence. Seed 0 / variant 0 is the original order.
- **Rejections:** empty input, unknown commands, invalid answers, repeated hints, mid-game `next`, extra words (`answer 2 junk`), and unknown/duplicated/non-boolean `connect` params are all rejected loudly with `ERROR: <code> DANGER: …` plus the current Buttons row, without advancing state. `disconnect` with no session is `ERROR: not_connected`.
- **Persistence:** challenge state is included in `records`/`snapshot` only while a challenge is active (additive `variant`/`hint_round`/`hint_debt` keys; a nonzero `seed` key is appended only when seeded), so idle seed-0 records and snapshots are byte-identical to the viewer-only format and legacy snapshots restore exactly (challenge idle). Restored challenge state is clamped to reachable values (level ≤ 20, score ≤ 975×level, lives/streaks/hints/debt bounded, `won` only for a finished ≥4/6 run), and a disconnected snapshot cannot restore as verified/raw-PTY.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["net.connect"]`, and `wasm_bundle = "web/ssh-viewer-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/ssh-viewer/app.toml` (`id = "ssh-viewer"`, `version = "0.1.0"`, `route = "/ssh-viewer"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ssh-viewer-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect"]` (note: `core/App.roc` currently emits `wants = |_model| "{}"` without issuing runtime `net.connect` capability requests)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (15 `expect` checks via `roc test pkgs/id/apps/ssh-viewer/core/main.roc`, including full challenge win/lose paths, hint cost/debt/once-per-round, Buttons-row commands verbatim, extra-word rejection, seed-rotated questions, forged-snapshot clamping, `next`-after-game-over banking, mid-challenge snapshot round-trip, and legacy snapshot restore)
