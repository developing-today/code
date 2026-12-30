# Elevator Dispatch

A seeded office tower gets a day of riders, and you tune the policy that hands each new hall call to a car. The goal (`GOAL:` line) is to finish with a total wait under the plain nearest-car baseline's on the same day with every rider delivered — a tie loses, and so does a day that ends at the tick cap with riders undelivered. A `DANGER:` line warns when the wait is closing on (or has already reached) the baseline, when a rider has waited 20+ ticks, or when the save tape is full; `SCORE:`/`GRADE:` lines always show the score, grade and retry debt.

When a call appears, every car gets a cost and the cheapest car takes the rider (the earlier letter wins a tie):

- **Distance weight:** times the floors between the car and the call.
- **Load weight:** times the riders already given to that car.
- **Reverse penalty:** added once when the car is heading away from the call.
- **Idle cars park at:** where a car with nothing to do goes, or `stay`.

A car stops when someone gets off or one of its riders is waiting there (8 aboard at most), keeps its direction while it has stops ahead, and otherwise turns round. One tick moves a car one floor or opens its doors. A rider's wait runs from the call to boarding.

The baseline is distance weight 1 with nothing else and idle cars staying put. The riders and the baseline's total are fixed by the seed, so the same policy always gives the same result.

## Play

Commands are case-insensitive, and the declared `Buttons:` row is state-aware: every label it shows (drawn from `[Up] [Down] [Left] [Right] [Hint] [Step] [Run] [Edit] [Undo] [Next] [Level] [Reset] [Help]`) is an exact command the parser accepts right now, in bracketed or plain form, from the default controls, the text box or the terminal alike — tuning buttons only before stepping, `[Edit]`/`[Next]` only after the day ends, and spent hint/reset/edit/undo budgets drop out of the row. Junk and rejected input (unknown command, tuning after the day starts, `next` before the day ends, a setting already at its limit, nothing to undo, a spent retry budget) answer with a loud `ERROR:` notice and change no game state.

- `W` / `S` (`up` / `down`): pick a setting before the day starts.
- `A` / `D` (`left` / `right`): lower or raise it (weights 0 to 9; the park floor runs to the top floor).
- `H` (`hint`): apply the best one-step policy nudge, found by simulating the whole day for each candidate. At most 3 hints a day at 40 points of score debt each; `next` refreshes them, `reset`/`level`/`edit`/`undo` do not refund them.
- `N` (`step`): step one tick. `G` (`run`): run the rest of the day.
- `E` (`edit`): after a day ends, rewind it and edit the policy again (at most 3 edits a day, 20 points of debt each).
- `V` (`level`): before stepping, cycle the level, keeping the tuned policy (the park floor is clamped to the new tower). Easy is 8 floors, 2 cars and 20 riders, Normal 10 floors, 3 cars and 36 riders, and Hard 12 floors, 3 cars and 54 riders.
- `undo`: replay the tape without its last key (at most 20 a day, 5 points of debt each; undoing a hint or edit spends it for good). `reset` / `restart`: restart the same day keeping the policy (at most 3 a day, 20 points of debt each). `next` / `rematch`: after a day ends, deal the next seed keeping the policy — one level harder after a win (up to Hard), one level easier after a loss (down to Easy). `help` / `?` shows the controls without changing anything.

Beating the baseline scores 500 plus 250 per difficulty level plus 10 for every tick of waiting saved, minus hint/reset/edit/undo debt (never below zero), graded by the share of the baseline saved (S at a quarter or more, then A, B, C; a loss grades F) — so farming an eased-down Easy day or retrying with hints pays less. Saves hold the seed, the level and the input tape (accepted keys plus hint/debt/rejection markers), at most 600 keys, and restore replays them, refusing any tape that does not replay to itself; the `ED1` format is unchanged and legacy saves restore exactly.

## Test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/elevator-dispatch/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/stdio/build.sh
```

## Manifest metadata (`app.toml`)

- **App:** `elevator-dispatch` (`Elevator Dispatch`, `0.1.0`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/elevator-dispatch"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/elevator-dispatch-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`; 36 `expect` tests in `game/Game.roc`)

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` to the `roc-world` platform.
  - `web/main.roc` — binds `Game.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/elevator-dispatch-web.wasm"`).
  - `stdio/main.roc` — binds `Inspect.stdio(Game.program)` (via `id-midway-kit`) to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:513-514`) returns `"{}"` unconditionally (`wants = |_m| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: `game/Game.roc` exports the
  8-field `program` record (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) at line 56 with `wants = |_m| "{}"` (lines
  513–514), matching `purity = "pure"` and `permissions = []` in `app.toml`
  per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (verified by 36 inline `expect` tests in `game/Game.roc`).

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`58641938f86a`) on `2026-12-30T19:13:07Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "elevator-dispatch"`, `name = "Elevator Dispatch"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/elevator-dispatch"`, `wasm_bundle = "web/elevator-dispatch-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`game/Game.roc`](game/Game.roc) exports `program` (`game/Game.roc:56`), implements `wants = |_m| "{}"` (`game/Game.roc:513-514`), and contains `36` inline `expect` assertions (`game/Game.roc:692-902`); zero code-level manifest drift observed.
