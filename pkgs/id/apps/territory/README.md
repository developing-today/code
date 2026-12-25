# Territory

A platform-agnostic Roc 8-player territory capture game on a 16x8 grid (seats `A..H`, 9th+ participants spectate, 4-adjacent expansion, offline cell preservation and rejoin-by-name reclamation).

## How to play

The view always shows `GOAL:`, `DANGER:` (leader, distance to goal, turns left), a feedback line explaining the last action or refusal, and a verbatim state-aware `Buttons:` row — every label is a command typed exactly as shown in the text box / terminal / deck, listed only while it is currently valid.

- Setup (before any land is claimed): `solo` (you plus 2 bots, first to 24pt), `bot` (add a bot, personalities rotate greedy/expander/fortress), `map` (cycle open/seeded/archipelago/citadel). Setup locks once land is claimed, so a live match cannot be wiped or re-mapped.
- Play: `w`/`a`/`s`/`d` move the cursor; `claim` empty land beside your territory (gold `$` +2pt, relay `^` lets you claim within reach 2, mountain `#` blocked), `fortify` your own land (immune to capture, +1pt, cap 1 per 3 cells), `capture` enemy land surrounded on 3 sides. Bots answer every successful human action; there is no free-standing bot turn.
- Endings: first to the goal score (bot/seeded matches), 60% control or a full board (classic open play), or the turn limit. Exact ties at the top are draws. `yield` ends the match as a recorded loss. After the match, `next` starts an escalating round (derived seed, rotated map and bot personalities, goal +2) and `reset` retries the same round — the recorded win/loss and grade (S/A/B/C) stand either way. `help` shows the rules in-view.
- Junk or unknown input is an exact no-op. Snapshots are additive (legacy v1/v2 restore with defaults), re-sanitised to game invariants on restore, and carry a `check` checksum that must match when present.

- Game logic: `game/Game.roc` (`46` inline `expect` tests, including button-only win and lose played to completion; `wants` subscribes to `["players"]`)
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/territory.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/territory-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/territory-stdio`)
- Declared platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players"]`)

## Manifest Contract (`app.toml`)

- **App ID / Version**: `territory` (`0.1.0`), genres `board`, `strategy` (`primary_genre = "board"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/territory"`, `wasm_bundle = "web/territory-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "screen"`, `line_mode = true`
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["players"]`

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`
