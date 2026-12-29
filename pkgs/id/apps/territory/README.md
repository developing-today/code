# Territory

A platform-agnostic Roc 8-player territory capture game on a 16x8 grid (seats `A..H`, 9th+ participants spectate, 4-adjacent expansion, offline cell preservation and rejoin-by-name reclamation).

## How to play

The view always shows `GOAL:`, `DANGER:` (leader, distance to goal, turns left), a feedback line explaining the last action or refusal, and a verbatim state-aware `Buttons:` row — every label is a command typed exactly as shown in the text box / terminal / deck, listed only while it is currently valid.

- Setup (before any land is claimed): `solo` (you plus 2 bots, first to 24pt), `bot` (add a bot, personalities rotate greedy/expander/fortress), `map` (cycle open/seeded/archipelago/citadel). Setup locks once land is claimed, so a live match cannot be wiped or re-mapped.
- Play: `w`/`a`/`s`/`d` move the cursor; `claim` empty land beside your territory (gold `$` +2pt, relay `^` lets you claim within reach 2, mountain `#` blocked), `fortify` your own land (immune to capture, +1pt, cap 1 per 3 cells), `capture` enemy land surrounded on 3 sides. Bots answer every successful human action; there is no free-standing bot turn.
- Endings: first to the goal score (bot/seeded matches), 60% control or a full board (classic open play), or the turn limit. Exact ties at the top are draws. `yield` ends the match as a recorded loss. After the match, `next` starts an escalating round (derived seed, rotated map and bot personalities, goal +2) and `reset` retries the same round — the recorded win/loss and grade (S/A/B/C) stand either way. `help` shows the rules in-view.
- Junk or unknown input is an exact no-op. Snapshots are additive (legacy v1/v2 restore with defaults), re-sanitised to game invariants on restore, and carry a `check` checksum that must match when present.

## Local replay

Start with the unsigned seed `18446744073709551615` (`18446744073709551615n`
in JavaScript) to replay recorded participant inputs on the seed-zero open
board. The game requests no subscriptions and ignores host events. The
first claim seats participant 1 as `p1`. Send `{"kind":"Claim","x":3,"y":2}`
and then claim (4,2), (4,3), (4,4), (5,4) and (6,4) for six connected cells.

A local snapshot includes `"local_only":1` in its checked state. Restore,
`reset` and `next` keep the session local. These runs neither propose graph
writes nor qualify for a leaderboard. All other launch seeds and existing
saves keep their usual presence behavior and snapshot format.

## Manifest Contract (`app.toml`)

- **App Identity**: `id = "territory"`, `name = "Territory"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`
- **Program Entry (`[program]`)**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface (`[interfaces.web]`)**: `mode = "adapter"`, `route = "/territory"`
- **Platforms (`[platforms]`)**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/territory-web.wasm"`
- **Purity & Permissions (`[platforms]`)**: `purity = "impure"`, `permissions = ["players"]`

## Host ABI & Platform Contracts

Territory implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) and the [Wants Protocol](../../crates/id-caps/WANTS_PROTOCOL.md):

- **Game package** exports `State` and `program = { init, update, view, layout, records, wants, snapshot, restore }` from [Game.roc](game/Game.roc). Inline tests cover the replay, ordinary multiplayer, and button-only wins and losses.
- **Wants subscription** uses `players` in ordinary games, matching [app.toml](app.toml). The local preset returns empty subscription and request lists.
- **`roc-world` Adapter (`program/main.roc`, `program/build.sh`)**: Binds `program = Game.program` against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc). `bash program/build.sh` runs a standalone `wasm32` build (`--wasm-memory=8454144`), `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate` to produce `program/territory.wasm`.
- **`roc-web-wasm` Adapter (`web/main.roc`, `web/build.sh`)**: Binds `program = Game.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)). `bash web/build.sh` runs the same `wasm32`/`wasm-opt`/`wasm-tools` pipeline plus `wasm_size_budget territory territory-web.wasm` ([`../../examples/wasm-size-budget.sh`](../../examples/wasm-size-budget.sh)) to produce `web/territory-web.wasm`.
- **`roc-stdio` Line Adapter (`stdio/main.roc`, `stdio/build.sh`)**: Custom line-protocol adapter against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) that joins participant `Alice` (`id: 1`) on `init`, translates `claim <x> <y>`, `fortify <x> <y>`, and `capture <x> <y>` into JSON events, and handles `records`/`state`, `snapshot`, and `quit`/`exit`. `bash stdio/build.sh` builds `stdio/territory-stdio` (`--target=x64musl`).

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`
