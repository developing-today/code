# Tower Defense

Hold an 11 by 7 grid against six waves of walkers. Walkers enter at the left gate (`>`) on the middle row and take the shortest open route (`:`) to the right gate. Each one that gets through costs a life. Lose every life and the run is over; hold all six waves to win.

WASD (or `up`/`left`/`down`/`right`) moves the cursor (`+`). X (`build`) builds a tower for 10 gold on open ground, or raises the tower under the cursor: level 2 costs 10 more and level 3 costs 20 more. Z (`sell`) sells the tower under the cursor for half its invested gold. F (`wave`) sends the next wave. H (`hint`) costs 5 gold plus 5 debt and moves the cursor to the best build square (or a worthwhile upgrade); re-asking about the square already shown, or asking with nothing affordable to point at, is free. Debt (capped at 90) is subtracted from the score and, up to 20, from the next attempt's starting gold, and it survives reset, quit, `next`, level changes, and snapshot restore, so hint-then-reset is not a free oracle. The view declares a state-aware `Buttons:` row offering only actions that would work right now — directions with room to move, `[Build]` only when a build/upgrade here is affordable and legal, `[Sell]` only on a tower, `[Wave]` or `[Tick]` while a wave runs, `[Level]` only before play, `[Hint]` only when a fresh paid hint exists, plus `[Pause] [Quit] [Help] [Reset]` (`[Resume] [Reset] [Quit] [Help]` while paused, `[Next] [Reset] [Help]` once the run ends); every label is an exact command, commands are case-insensitive, and bracketed labels such as `[Build]` are accepted in the text box and terminal. Junk input prints a loud `ERROR: ...` notice and changes nothing: no beat, gold, debt, or tape slot is consumed, so the snapshot is byte-identical. Rocks (`^`) and towers block squares, so every build recomputes the walkers' route. A build that would wall off the exit or trap a walker is refused.

| Level | Damage | Fires            | Range     |
| ----- | ------ | ---------------- | --------- |
| 1     | 1      | every other beat | 1 square  |
| 2     | 1      | every beat       | 1 square  |
| 3     | 2      | every beat       | 2 squares |

Each tower aims at the walker in reach that is closest to the exit. Wave N has 3 + N walkers, one every two beats, and walkers step every two beats. A kill pays 3 gold and clearing a wave pays 5 + N. You start with 30 gold and 10 lives. V before play picks Easy (walkers have fewer hit points and step every three beats), Normal or Hard (5 lives).

The score is 10 per kill, plus 20 per life left and the gold left over on a win, minus debt; a win grades S/A/B/C/D at 650/550/450/350 points and a loss (including a `quit`/`q` forfeit) grades F. The view shows `GOAL:`, `SCORE:`/`GRADE:` (with any `DEBT:`), and a `DANGER:` warning at two lives or fewer or when a walker is about to break through. `reset` retries the same seed, difficulty, and rematch campaign, but abandoning a started run adds 5 debt (resetting a fresh or finished field adds none beyond existing debt); `next` after a win deals a new field one rematch campaign harder (one extra walker per wave with +1 hit point each, up to campaign 2, after which the difficulty rises), while `next` after a loss eases one step (campaign down first, then difficulty, floored at Easy). The rocks come from the seed and every rule is deterministic, so the same inputs always replay the same way. Saves replay at most 900 inputs, beats included. In the terminal, enter `tick` for one beat while a wave is running.

## Manifest, capabilities, and protocol

Declared in `app.toml` (`id = "tower-defense-grid"`, `name = "Tower Defense"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "tactics"]`) and implemented in `game/Game.roc` (`31` inline `expect` tests):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/tower-defense-grid"` (`wasm_bundle = "web/tower-defense-grid-web.wasm"`).
- **Platforms:** `roc-world`, `roc-web-wasm`, and `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity & capabilities:** `purity = "impure"`, `permissions = ["time.tick"]`. `game/Game.roc:647` (`wants`) subscribes to `time.tick:500` via `RocCap.beat_subscription` only while a wave is running, `phase == "in_progress"`, and unpaused, clearing when paused, between waves, and once the run ends (`program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh`).
- **Additional commands:** `p` toggles pause, `pause`/`resume` set it; `help`/`?` toggles controls help; `reset`/`restart`/`retry` retries the current seed, difficulty, and campaign (+5 debt mid-run); `quit`/`forfeit`/`q` forfeits the run at grade F; `next`/`rematch` after the run ends deals a new field, harder after a win and easier after a loss; `level`/`v` cycles difficulty before play; in `stdio` mode (`stdio/main.roc`), entering `records` switches the view to the JSON records snapshot until the next input.
- **Records & snapshots:** `records` emits `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `wave`, `lives`, `kills`, `gold`, `towers`, `beats`, `campaign`, `hints`, `debt`, and `app_result` (`app_id: "tower-defense-grid"`, `result_kind: "completion"`). Snapshots use the `TD1<seed+10><code><path>` replay format (or `TD2` when paused, up to 900 inputs, `.` per beat, `h` per paid hint, `q` for a forfeit) and fall back to `init(0)` if tampered. The code digit is `difficulty + 3 * campaign`: legacy saves carry codes 1-3 (campaign 0) and restore byte-identically, while codes 4-9 are the additive rematch campaigns. Debt rides in an additive `~<debt>.<penalty>` suffix present only when nonzero, so fresh snapshots are byte-identical to the legacy form; restore clamps debt to 90 and penalty to 20, never lets the suffix drop debt below what the tape's own hints accrued, and only ever docks gold.

## Build and test

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contract

`tower-defense-grid` targets the 3 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`) with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `[interfaces.web]` `mode = "adapter"` on route `/tower-defense-grid` (`wasm_bundle = "web/tower-defense-grid-web.wasm"`).

- **`roc-world` Plaza guest (`program/main.roc` -> `Game.program`):** binds `../../../examples/roc-world/platform.roc` to export linear `memory` and the 16 `plaza_*` Wasm32 symbols (Plaza guest ABI v1, wired to the 8-callback Roc `Program` record) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `Game.program`):** binds `../../../examples/roc-web-wasm/platform.roc` to export an import-free Wasm32 linear-memory module with the 14 `web_*` symbols (12 required + 2 optional diagnostics) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc` -> `Inspect.stdio(Game.program)`):** wraps `Game.program` via `id-midway-kit` for the newline-delimited host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract & callbacks (`game/Game.roc`):** governed by [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) — `wants` (`L646-647`) calls `RocCap.beat_subscription(m.running and m.phase == "in_progress" and !m.paused, 500)` to subscribe to `time.tick:500` only during active unpaused waves, matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`; exports `program` (`L48`), `layout` (`L745-746`), `records` (`L748-749`), `snapshot` (`L769-770`), and `restore` (`L820-821`).
