# SSH Viewer

Multi-platform Roc SSH-2.0 viewer state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 4253 `SSH-2.0-id-ssh-viewer` protocol banner and `SSH_MSG_KEXINIT` (code 20) handshake state tracking.
- Host-key fingerprint store (`host -> SHA256:...`) with loud `host_key_mismatch` refusal on mismatch.
- `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`) rejecting unknown modes with `ERROR: unknown_display_mode`.
- `#5902` PTY vs OSC 133 capability separation: defaults to `osc133_command_blocks` (`raw_pty_granted: false`, `instance_bound: true`), emits structured escape-free OSC 133 JSON command blocks on `exec <cmd>`, and refuses `pty raw` without an explicit raw PTY grant (`ERROR: raw_pty_capability_required`).
- Arcade **challenge mode** (`challenge`): 6 escalating multiple-choice rounds about SSH, 3 lives, streak scoring, paid hints, and a harder banked-score run after game over. Additive only — all viewer behaviour is unchanged while idle.

## Commands

- `connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false]`
- `pin <host> <fingerprint>`
- `display <alternate|primary|text>`
- `exec <cmd>`
- `pty raw`
- `disconnect`
- `challenge` / `challenge off`
- `answer <1-4>` (or bare `1`–`4`)
- `hint`
- `next`
- `quit` (exits the challenge back to the viewer while one is active; otherwise the usual viewer quit)

## Challenge mode

Type `challenge` (or tap `[Challenge]` in the idle view) to start a 6-round multiple-choice run about SSH as implemented/documented by this app: the default port (22), host-key fingerprints and the `known_hosts` pin store (including this viewer's loud `host_key_mismatch` refusal), key types (ed25519/rsa/ecdsa), authentication methods, channels, and agent-forwarding risks.

- **Goal / HUD:** while a challenge is active the view shows a `CHALLENGE goal=win>=4/6 score=… round=…/6 correct=… lives=… streak=… level=…` HUD line, the current question with four numbered options, and the declared button row `[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]`. The same commands work from the text box / Quake terminal: `answer <n>` or a bare `1`–`4`.
- **Lives:** 3 lives, one try per round. A wrong answer costs 1 life, resets the streak, and advances to the next round; running out of lives before round 6 loses the run. On the last life the HUD shows `DANGER: last life!`.
- **Scoring:** a correct answer scores `(100 + 25 × current streak) × level` (a perfect level-1 run is 100+125+150+175+200+225 = 975). `hint` shows a hint for the current round for **−25 pts** at level 1 (score floors at 0) without advancing the round.
- **Win / lose:** finishing round 6 with **≥ 4/6 correct wins** (even if the last answer spent the last life), with grade **S** (score ≥ 900×level), **A** (≥ 650×level), **B** (≥ 500×level), or **C** (any other win). Otherwise the run ends with a `CHALLENGE LOSE` banner.
- **`next`:** refused mid-game (`next_available_after_game_over`). After game over, `next` **banks** the run score and starts a harder run: level + 1, lives drop (level 2 → 2 lives, level 3+ → 1 life), hints cost 25×level pts, and correct answers pay ×level. `challenge` after game over instead restarts fresh at level 1 with no banked score.
- **Exiting:** `challenge off`, or `quit` while a challenge is active, returns to the viewer (any SSH session state is untouched). Viewer commands keep working during a challenge.
- **Persistence:** challenge state is included in `records`/`snapshot` only while a challenge is active, so idle records and snapshots are byte-identical to the viewer-only format and legacy snapshots restore exactly (challenge idle).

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
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (12 `expect` checks via `roc test pkgs/id/apps/ssh-viewer/core/main.roc`, including full challenge win/lose paths, hint cost, `next`-after-game-over banking, mid-challenge snapshot round-trip, and legacy snapshot restore)
