# Snake Arena (`snake-arena`)

Pure simultaneous-move 8×8 AI duel snake arena built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26001`).

## Features
- **Simultaneous Moves & Tail-Vacation Rules (`id-sim-sdk` BitBoard):** Both snakes move on the same tick; moving into a departing tail is legal when that snake does not eat, and head-on collisions result in a draw.
- **2-Ply Safe-Pellet AI:** Deterministic rival AI evaluates open escape exits one step ahead alongside Manhattan distance to the pellet to avoid dead ends.
- **Multi-Round Arena Progression:** Winning or drawing a round unlocks `next`/`x` to start the next round while accumulating match wins and total score.
- **Persistence & Replay:** Pure `wants = |_m| "{}"`, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` → `"pinned_permanent"` at round `>= 2` or wins `>= 2`), and FNV-1a checksum-verified `SA2|...` snapshot/restore envelopes failing closed to `init(0)`.

## Controls
- `north` / `w`, `east` / `d`, `south` / `s`, `west` / `a`: Turn player snake (opposite 180° turns ignored).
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
