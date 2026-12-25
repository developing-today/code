# Snake Arena (`snake-arena`)

Pure simultaneous-move 8×8 AI duel snake arena built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26001`).

## Features

- **Simultaneous Moves & Tail-Vacation Rules (`id-sim-sdk` BitBoard):** Both snakes move on the same tick; moving into a departing tail is legal when that snake does not eat, and head-on collisions result in a draw.
- **2-Ply Safe-Pellet AI:** Deterministic rival AI evaluates open escape exits one step ahead alongside Manhattan distance to the pellet to avoid dead ends.
- **Multi-Round Arena Progression:** Winning or drawing a round unlocks `next`/`x` to start the next round while accumulating match wins and total score.
- **Persistence & Replay:** Pure `wants = |_m| "{}"`, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` → `"pinned_permanent"` at round `>= 2` or wins `>= 2`), and FNV-1a checksum-verified `SA2|...` snapshot/restore envelopes failing closed to `init(0)`.

## Controls

- `north`/`w`/`up`, `east`/`d`/`right`, `south`/`s`/`down`, `west`/`a`/`left` (buttons `[^][<][v][>]`): turn **and move one cell per press** (opposite 180° turns ignored, snake continues straight).
- `tick` / `.` / `step <n>`: Advance simulation by 1 or `n` simultaneous ticks.
- `next` / `x`: Start the next round after a round ends.
- `reset`: Restart the match on the current seed.

## Hosts and checks

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata (`app.toml`)

- **App:** `snake-arena` (`Snake Arena`, `0.1.0`), web adapter route `/snake-arena`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/snake-arena-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`; 18 `expect` tests in `game/Game.roc`)

Host tick `time.tick:400` advances both snakes; buttons [^][<][v][>] / WASD / arrows steer+step. Text input stays; ~ pops out the terminal.
