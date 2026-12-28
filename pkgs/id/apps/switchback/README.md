# Switchback

Ride a narrow viaduct above the clouds. **GOAL: reach row 64 alive** — that is a WIN, graded S/A/B/C/D by stars collected; falling off the edge or into a gap is a LOSE (grade D deep into the course, otherwise F). Collect stars on the centreline for combo points. Odd seeds mirror the course.

- **w** launches and selects high gear (two rows per tick), **s** low gear (one). Use low gear in bends. **a**/**d** queue one left/right move for the next tick, **e** queues straight; steer before advancing. Each gear checks every crossed row.
- **x** arms a two-row jump. When your rider reaches a JUMP marker, press **x** before the next tick; the landing must be on the road. The glider recharges after nine rows (longer at higher levels). A `DANGER:` line warns about gaps, off-road queued lanes, edges and bad landings before the tick.
- **@** is the rider, **^** airborne, **~** a gap, **X** a fall. Stars are worth 20 points times the current combo, edge riding +2, every row earns 10 and every tick costs one.
- **hint** names the next move for 15 points (at most nine per run; it never moves the rider, and the charge is kept in snapshots so restoring cannot refund it). **p**/**pause**/**resume** pause and resume, **help** (or **?**) toggles help.
- After a WIN or LOSE, **next** starts the next level (up to 9): ticks get faster, the glider recharges more slowly, and finishing pays a level bonus. **reset** retries the same level and course orientation — it never wipes your setup. **next** is locked mid-run.
- Commands are case-insensitive and word aliases work (`W`, `left`, `jump`, `Reset`, ...); every spelling is canonicalised to the same command before it can touch the tape. Unknown or mistimed commands answer with a notice instead of failing silently. The view declares an exact-command row, e.g. `Buttons: [a] [d] [e] [w] [s] [x] [hint] [p] [help] [reset]` while riding, `Buttons: [next] [reset] [help]` after a WIN/LOSE — the text box and terminal accept the same commands.
- A line host can issue **tick** manually. A running world subscribes to `time.tick:<ms>` starting at 300 ms at level 1 row 0, accelerating by 2 ms per row and 20 ms per extra level (floor 90 ms).

For an even seed, send `w d tick d tick d tick d tick` as separate commands. The first star is at row four. Riding straight (`w tick tick tick`) falls at row three. A snapshot (v2) includes the course orientation, level, hints used, pause/help flags, pending control, at most 64 input bytes and the current notice; restore replays the course with the same rules, so a save cannot override collisions, jump charges, hints or score. Legacy v1 saves (`S1...`, trailing `P` for paused) still restore at level 1.

## Hosts and checks

Declared in `app.toml` (`id = "switchback"`, `name = "Switchback"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/switchback"`): supports `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/switchback-web.wasm`), and `roc-stdio` (`stdio/main.roc`), using `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["time.tick"]`. At `game/Game.roc:375`, `wants` emits `"{}"` when finished (`over(m)`), paused, or before launch (`m.choice == 64`) and subscribes to `time.tick:${tick_ms(m)}` while a run is active; `game/Game.roc` contains 22 `expect` checks, including full WIN (centreline summit, 15 stars, grade S) and LOSE (straight-line fall) playthroughs, alias canonicalisation, hint charging, DANGER warnings, next/reset level flow, and legacy-snapshot restore.

From `pkgs/id/apps/switchback` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contract

`switchback` targets the 3 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`) with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `[interfaces.web]` `mode = "adapter"` on route `/switchback` (`wasm_bundle = "web/switchback-web.wasm"`).

- **`roc-world` Plaza guest (`program/main.roc` -> `Game.program`):** binds `../../../examples/roc-world/platform.roc` to export linear `memory` and the 16 `plaza_*` Wasm32 symbols (Plaza guest ABI v1, wired to the 8-callback Roc `Program` record) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `Game.program`):** binds `../../../examples/roc-web-wasm/platform.roc` to export an import-free Wasm32 linear-memory module with the 14 `web_*` symbols (12 required + 2 optional diagnostics) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc` -> `Inspect.stdio(Game.program)`):** wraps `Game.program` via `id-midway-kit` for the newline-delimited host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract (`game/Game.roc:374-375`):** returns `"{}"` when `over(m)`, `m.choice == 64`, or `m.paused`, and emits `{"v":1,"subscribe":["time.tick:${tick_ms(m)}"],"requests":[]}` while a run is active (see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.
