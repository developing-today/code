# Telnet Viewer

Multi-platform Roc Telnet client state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 854 / 857 (`ECHO=1`) / 858 (`SGA=3`) / 1073 (`NAWS=31`) / 1091 (`TTYPE=24`) IAC option negotiation state machine and command log (`WILL`, `WONT`, `DO`, `DONT`, `SB NAWS`, `SB TTYPE`).
- `#13929 Q4` plaintext non-loopback security gate: permits loopback (`127.0.0.0/8` numeric dotted quad, `::1`, `localhost`) in plaintext — a hostname merely starting with `127.` is not loopback, refuses non-loopback hosts with `plaintext_gate_refused` (`plaintext_non_loopback_refused`) unless `overlay=true` is explicitly enabled.
- Clean NVT text echo (`ECHO:<text>`) with zero ANSI escape sequences (`0x1B`).
- Semantic JSON v1 views (`Ui.render_json`), JSON records (`RocJson.encode`), and total `snapshot`/`restore`.
- Arcade challenge mode: 6 escalating multiple-choice rounds on the Telnet protocol as implemented here (default port 23, `IAC`=255, `WILL`/`WONT`/`DO`/`DONT`, `ECHO`/`SGA`/`NAWS`/`TTYPE` options, `SB`/`SE` subnegotiation, urgent-data Synch).

## Commands

- `connect <host> [port] [overlay=true|false]`
- `iac <will|wont|do|dont> <echo|sga|naws|ttype>`
- `resize <cols> <rows>`
- `ttype <name>`
- `send <text>`
- `disconnect`
- `status`
- `reset`
- `help` / `usage`
- `quit`
- `challenge` / `challenge off`, `answer <1-4>` (or bare `1`-`4`), `hint`, `next` — see below

## Challenge Mode

`challenge` (or the `[challenge]` button in the idle view's declared `Buttons: [challenge] [connect 127.0.0.1 23] [status] [help] [reset] [quit]` row) starts a run of 6 escalating multiple-choice rounds about the Telnet protocol as implemented/documented in this app. Viewer commands keep working during a run; the view shows a HUD line (`goal=win>=4/6 | level | round | score | run_score | lives | streak | correct`), the current question, and a declared button row `Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]` — every label is an exact command the parser accepts, so the default-controls deck, the text box, and the Quake terminal all drive the same commands. Commands are case-insensitive (`ANSWER 2`, `CHALLENGE OFF` work); extra words after a command are refused with an error and change nothing (`answer 2 junk` does not score, `reset junk` does not wipe).

Rules:

- Answer with `answer <1-4>` or a bare `1`, `2`, `3`, or `4`. One answer per round.
- You have 3 lives. A wrong answer costs 1 life, resets the streak, reveals the correct answer, and advances to the next round. A `DANGER: last life!` warning shows when one life remains.
- A correct answer scores `(100 + 50*(round-1) + 25*streak) * level` points, so later rounds and longer streaks pay more (a perfect level-1 run scores 1725).
- `hint` shows a hint for the current round at a cost of 25 points, once per round; repeat hints in the same round are refused at no extra cost. The run score pays what it can and any remainder becomes hint debt (shown in the HUD) repaid from the next correct answer, so a hint at 0 points is never free; unpaid debt carries into a `next` run. Question order and option positions rotate with the init seed and the level (seed 0, level 1 is the original order), so repeating a memorized digit sequence does not farm harder levels; `reset` keeps the session seed.
- Win by finishing round 6 with at least 4/6 correct; the win banner grades the run score S (≥1500×level), A (≥1150×level), B (≥900×level), or C. Lose when lives reach 0 (or fewer than 4/6 correct at the end), with a `CHALLENGE LOSE game over` banner.
- `next` after game over (win or lose) starts a harder run banking your total score: level +1 (cap 9), points multiplied by the new level, and lives drop 3 → 2 → 1. Mid-game `next` is refused — there is no skip and no life cost. Typing `challenge` after game over instead starts a fresh level-1 run at score 0; starting while a run is mid-game is refused.
- `challenge off` or `quit` while a challenge is active exits back to the viewer (score discarded), leaving connection/option/log state untouched. Idle `quit` keeps its original disconnect/`BYE` behavior.
- Invalid answers, answers/hints after game over, and challenge commands while idle are refused with an error and no life or score loss.

Challenge state appears in `records` (a `challenge` object, including `hint_debt`) and `snapshot` (`chal_*` fields, plus `seed` when nonzero) only while a challenge is active, so idle records are byte-identical to the pre-challenge format and legacy `TELNET1` snapshots restore exactly as before. Restore validates rather than trusting the snapshot: strings are sanitized, geometry/log sizes are clamped, the plaintext gate is recomputed from host/overlay (a forged snapshot cannot connect plaintext to a remote host), and challenge state is normalized to a reachable state. Invalid `connect` ports and `overlay=` values are refused with an error instead of silently defaulting; `disconnect` while idle and empty `send` are refused with feedback.

## Platforms and Build

Declared in `app.toml`:

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/telnet-viewer"`, `wasm_bundle = "web/telnet-viewer-web.wasm"`
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["net.connect"]` (note: `core/App.roc` currently emits `wants = |_model| "{}"` without requesting `net.connect`)

Build and check from `pkgs/id/apps/telnet-viewer/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
