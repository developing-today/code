# Snake Arena (`snake-arena`)

Simultaneous-move 8×8 AI duel snake arena built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26001`).

## Goal

**First to the round's pellet target wins the round; first to 3 round wins takes the match.** Crashing into a wall, a body, the rival's head, or the lethal shrink ring loses the round on the spot — so every round is a race: eat `*` before the rival does, or bait it into a crash. The view always shows the goal, the pellet race (`You 1/2  Rival 0/2`), a compass hint to the pellet, and a danger line (lethal cell ahead, shrink countdown, or the closing ring).

## Features

- **Simultaneous Moves & Tail-Vacation Rules (`id-sim-sdk` BitBoard):** Both snakes move on the same tick; moving into a departing tail is legal when that snake does not eat, and head-on collisions result in a draw.
- **2-Ply Safe-Pellet AI:** Deterministic rival AI evaluates open escape exits one step ahead alongside Manhattan distance to the pellet to avoid dead ends — and it respects the shrink ring too.
- **Escalating Rounds:** The pellet target grows (2 → 3 → 4 → 5), the host tick tightens (400 → 360 → 320 → 280 ms), the round-win bonus grows (+5 → +7 → +9 → +11 → +13, plus +10 for taking the match), and the arena shrinks sooner (lethal outer ring at tick 48 → 42 → 36 → 28, a second ring 18 ticks later) so no round can stall forever. Pellets never spawn inside the lethal ring, and a pellet swallowed by the ring relocates.
- **Scoring:** Pellets eaten always bank into the match total at round end; winning the round adds the bonus on top. Winning or drawing a round unlocks `next`/`x`; when the match is decided (or the round cap is reached), `next` starts a fresh match on the next seed instead of dead-ending.
- **Feedback:** Every command answers — unknown input, `help`, an early `next`, a bad `step`, and 180° turn attempts all explain themselves without silently eating the input, and pellet eats, crashes, target wins, draws, and the shrink moment each get their own banner.
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` → `"pinned_permanent"` at round `>= 2` or wins `>= 2`), and FNV-1a checksum-verified snapshot/restore failing closed to `init(0)`. New snapshots are `SA3|...` (adds a notice code so feedback round-trips); legacy `SA2|...` snapshots still restore.

## Controls

Declared button row, shown in every view — the default-controls deck, the text box, and the Quake terminal all send these same commands (labels, bracketed labels, and the words below are interchangeable):

```
[Up] [Left] [Down] [Right] [Tick] [Next] [Help] [Reset]
```

- `Up`/`north`/`w`/`up`/`^`, `Right`/`east`/`d`/`right`/`>`, `Down`/`south`/`s`/`down`/`v`, `Left`/`west`/`a`/`left`/`<` (arrow keys too): turn **and move one cell per press** (a 180° press keeps going straight, and says so).
- `Tick`/`tick`/`.`/`step <n>`: advance 1 or `n` (1–200) simultaneous ticks. The host clock (`time.tick`) also advances a live round.
- `Next`/`next`/`x`: start the next round after a round ends; after a decided match, start a fresh match on the next seed. Pressing it mid-round explains the goal instead of doing nothing.
- `Reset`/`reset`: mid-round, restart **this round only** — seed, round/difficulty, match wins, and banked total are kept. After a round ends (score already banked), reset starts a fresh match on the same seed.
- `rematch`/`again`: fresh match on the same seed at any time.
- `Help`/`help`/`?`: show the rules banner without advancing.

## Hosts and checks

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Manifest metadata (`app.toml`)

- **App:** `id = "snake-arena"`, `name = "Snake Arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "strategy"]`
- **Program & Web:** `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/snake-arena"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/snake-arena-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`wants` subscribes to `time.tick`, 400 ms in round 1 tightening to 280 ms; 29 `expect` tests in `game/Game.roc`, including scripted match win and match loss played to completion)

Host tick advances both snakes while a round is live; buttons / WASD / arrows steer+step. Text input stays; ~ pops out the terminal.

## Host ABI & Platform Contracts

This app targets the `id` host ABI contracts and exposes three thin platform wrappers over `game/Game.roc`:

- **Platform ABI Specs**:
  - [`roc-world` ABI](../../examples/roc-world/ABI.md) — Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, v1) entry point in `program/main.roc` exporting `Game.program` (`game/Game.roc:49`; `[program] kind = "roc-world"`, `source = "program/"`).
  - [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) — browser WebAssembly entry point in `web/main.roc` exporting `Game.program` (`game/Game.roc:49`), built to `web/snake-arena-web.wasm` and served via web adapter route `/snake-arena`.
  - [`roc-stdio`](../../examples/roc-stdio/README.md) — native `x64musl` CLI inspection/REPL entry point in `stdio/main.roc` exporting `Inspect.stdio_full(Game.program, "snake-arena")`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest & Surface Contract (`app.toml`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  - `default_surface = "text"`, `line_mode = true`
  - `purity = "impure"`, `permissions = ["time.tick"]`
- **Host Effect Subscriptions (`wants`)**: conforms to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); `game/Game.roc:928-937` (checked by inline `expect`s at `game/Game.roc:966-970`) returns `{"v":1,"subscribe":["time.tick:<interval>"],"requests":[]}` with `<interval>` set to `400` ms (`round <= 1`), `360` ms (`round == 2`), `320` ms (`round == 3`), or `280` ms (`round >= 4`), matching `purity = "impure"` / `permissions = ["time.tick"]` with zero runtime ABI drift.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T14:17:23Z` / `2027-01-01T08:17:23-06:00` (base `a094ea15eedd40f6669c9945cfba9c6856a0fde7`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T14:17:23Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source alignment                                                                                                                                         |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "snake-arena"`, `name = "Snake Arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "strategy"]`                          | Matches `stdio/main.roc:12` (`Inspect.stdio_full(Game.program, "snake-arena")`), `records` (`game/Game.roc:881-882+`), and directory `pkgs/id/apps/snake-arena/`. |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | `program/main.roc:10` binds `Game.program` (`game/Game.roc:39-49`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                              |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/snake-arena"`                                                                                                              | `web/main.roc:10` binds `Game.program` with `wasm_bundle = "web/snake-arena-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.              |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`; `line_mode = true` | `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 1,178 lines and 29 inline `expect` checks (`L946-1170`).                       |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                                                        | `wants` (`game/Game.roc:928-937`) subscribes to `time.tick:<interval>` (`400`/`360`/`320`/`280` ms by round) with zero drift.                                     |
