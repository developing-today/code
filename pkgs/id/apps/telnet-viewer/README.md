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
- `challenge` (alias `start`) / `challenge off`, `answer <1-4>` (or bare `1`-`4`), `hint`, `next`, `quit` (alias `exit`) — see below

## Challenge Mode

`challenge` (or the `[challenge]` button in the idle view's declared `Buttons: [challenge] [connect 127.0.0.1] [status] [help] [reset] [quit]` row) starts a run of 6 escalating multiple-choice rounds about the Telnet protocol as implemented/documented in this app. The view shows a HUD line (`goal=win>=4/6 | level | round | score | run_score | lives | streak | correct`), the current question, and a state-aware declared button row — live: `Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]`; game over: `Buttons: [next] [challenge] [challenge off] [help] [reset]` — every label is an exact command the parser accepts, so the default-controls deck, the text box, and the Quake terminal all drive the same commands. Commands are case-insensitive (`ANSWER 2`, `CHALLENGE OFF` work); extra words after a command, and empty input, are refused with an error and change nothing (`answer 2 junk` does not score, `reset junk` does not wipe). While a round is live the viewer is an oracle, so it is masked/locked: the option-code table, port, geometry, and IAC log are hidden in the semantic view, stdio view, and `records`, and `connect`/`iac`/`resize`/`ttype`/`status` are refused with feedback (no state change) until game over; `help` shows only challenge commands. `send`/`disconnect` still work.

Rules:

- Answer with `answer <1-4>` or a bare `1`, `2`, `3`, or `4`. One answer per round.
- You have 3 lives. A wrong answer costs 1 life, resets the streak, reveals the correct answer, and advances to the next round. A `DANGER: last life!` warning shows when one life remains.
- A correct answer scores `(100 + 50*(round-1) + 25*streak) * level` points, so later rounds and longer streaks pay more (a perfect level-1 run scores 1725).
- `hint` shows a hint for the current round at a cost of 25 points, once per round; repeat hints in the same round are refused at no extra cost. The run score pays what it can and any remainder becomes hint debt (shown in the HUD) repaid from the next correct answer, so a hint at 0 points is never free; unpaid debt carries into a `next` run and also survives `challenge off`/`quit`, `reset`, a fresh `challenge`, and snapshot/restore while idle — quitting never refunds hints. Question order and option positions rotate with the init seed, the level, and the fresh-run attempt count (seed 0, level 1, first attempt is the original order), so repeating a memorized digit sequence farms neither harder levels nor retries after quitting/resetting; `reset` keeps the session seed, attempt count, and debt while clearing connection/logs and discarding the run score.
- Win by finishing round 6 with at least 4/6 correct. Both banners grade the run score S (≥1500×level), A (≥1150×level), B (≥900×level), C (≥650×level), D (≥350×level), or F. Lose when lives reach 0 (or fewer than 4/6 correct at the end), with a `CHALLENGE LOSE game over grade=…` banner.
- `next` after game over (win or lose) starts a harder run banking your total score: level +1 (cap 9), points multiplied by the new level, and lives drop 3 → 2 → 1. Mid-game `next` is refused — there is no skip and no life cost. Typing `challenge` after game over instead starts a fresh level-1 run at score 0 (attempt count bumped, unpaid debt kept); starting while a run is mid-game is refused.
- `challenge off` or `quit` while a challenge is active exits back to the viewer (score discarded), leaving connection/option/log state untouched. Idle `quit` keeps its original disconnect/`BYE` behavior.
- Invalid answers, answers/hints after game over, and challenge commands while idle are refused with an error and no life or score loss.

Challenge state appears in `records` (a `challenge` object, including `hint_debt` and `attempt`) while a challenge is active, and in `snapshot` (`chal_*` fields, plus `seed` when nonzero); while idle only nonzero `chal_debt`/`chal_attempt` are snapshotted (additive), so a fresh idle snapshot is exactly the legacy format and legacy `TELNET1` snapshots restore exactly as before. Restore validates rather than trusting the snapshot: strings are sanitized, geometry/log sizes are clamped, the plaintext gate is recomputed from host/overlay (a forged snapshot cannot connect plaintext to a remote host), and challenge state is normalized to a reachable state — lives are derived from answered/correct, banked score is capped at what perfect earlier levels could have earned (level 1: score equals run score), and debt/attempt are bounded. Invalid `connect` ports and `overlay=` values are refused with an error instead of silently defaulting; `disconnect` while idle and empty `send` are refused with feedback.

## Platforms and Build

Declared in `app.toml`:

- **Identity & Genres:** `id = "telnet-viewer"`, `name = "Telnet Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `mode = "adapter"`, `route = "/telnet-viewer"`, `wasm_bundle = "web/telnet-viewer-web.wasm"`
- **Purity & Permissions (code-level discrepancy, [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `app.toml:22-23` declares `purity = "impure"` and `permissions = ["net.connect"]`, whereas `core/App.roc:144-145` unconditionally returns `wants = |_model| "{}"` with zero runtime `net.connect` capability requests.
- **Build Outputs & Tests:** `program/build.sh` emits `program/telnet-viewer.wasm`, `web/build.sh` emits `web/telnet-viewer-web.wasm`, and `stdio/build.sh` emits `stdio/telnet-viewer-stdio`; `core/App.roc` carries 22 inline `expect` checks.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/telnet-viewer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/telnet-viewer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/telnet-viewer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/telnet-viewer/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, 8-field record at `core/App.roc:84-94`) targeting the Wasm32
  8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  (capability protocol: [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `route = "/telnet-viewer"`, `mode = "adapter"`, bundle
  `web/telnet-viewer-web.wasm`) targeting the 8-callback Web Wasm ABI v1
  (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, defined at `core/App.roc:96-105`) targeting the native
  `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**:
  `core/App.roc:144-145` defines `wants = |_model| "{}"`, emitting no capability
  requests even though [`app.toml`](app.toml) (`app.toml:22-23`) declares
  `purity = "impure"` and `permissions = ["net.connect"]`.
