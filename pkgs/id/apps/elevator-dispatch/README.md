# Elevator Dispatch

A seeded office tower gets a day of riders, and you tune the policy that hands each new hall call to a car. The goal is to finish with a total wait under the plain nearest-car baseline's on the same day — a tie loses. A DANGER line warns when a rider has waited 20+ ticks, when the wait already reached the baseline (the day cannot win), or when the save tape is full.

When a call appears, every car gets a cost and the cheapest car takes the rider (the earlier letter wins a tie):

- **Distance weight:** times the floors between the car and the call.
- **Load weight:** times the riders already given to that car.
- **Reverse penalty:** added once when the car is heading away from the call.
- **Idle cars park at:** where a car with nothing to do goes, or `stay`.

A car stops when someone gets off or one of its riders is waiting there (8 aboard at most), keeps its direction while it has stops ahead, and otherwise turns round. One tick moves a car one floor or opens its doors. A rider's wait runs from the call to boarding.

The baseline is distance weight 1 with nothing else and idle cars staying put. The riders and the baseline's total are fixed by the seed, so the same policy always gives the same result.

## Play

Commands are case-insensitive, and every button in the declared row — `[Up] [Down] [Left] [Right] [Hint] [Step] [Run] [Edit] [Undo] [Next] [Level] [Reset] [Help]` — is an exact command the parser accepts, in bracketed or plain form, from the default controls, the text box or the terminal alike. Rejected input (unknown command, tuning after the day starts, `next` before the day ends, a setting already at its limit, nothing to undo) answers with a notice instead of failing silently.

- `W` / `S` (`up` / `down`): pick a setting before the day starts.
- `A` / `D` (`left` / `right`): lower or raise it (weights 0 to 9; the park floor runs to the top floor).
- `H` (`hint`): apply the best one-step policy nudge, found by simulating the whole day for each candidate. At most 3 hints a day; `next` refreshes them, `reset`/`level`/`edit` do not.
- `N` (`step`): step one tick. `G` (`run`): run the rest of the day.
- `E` (`edit`): after a day ends, rewind it and edit the policy again.
- `V` (`level`): before stepping, cycle the level, keeping the tuned policy (the park floor is clamped to the new tower). Easy is 8 floors, 2 cars and 20 riders, Normal 10 floors, 3 cars and 36 riders, and Hard 12 floors, 3 cars and 54 riders.
- `undo`: replay the tape without its last key. `reset` / `restart`: restart the same day keeping the policy. `next` / `rematch`: after a day ends, deal the next seed keeping the policy — one level harder after a win (up to Hard), the same level after a loss. `help` / `?` shows the controls without changing anything.

Beating the baseline scores 1000 plus 10 for every tick of waiting saved, graded by the share of the baseline saved (S at a quarter or more, then A, B, C; a loss grades F). Saves hold the seed, the level and the input tape (accepted keys plus hint/rejection markers), at most 600 keys, and restore replays them; the `ED1` format is unchanged and legacy saves restore exactly.

## Test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/elevator-dispatch/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/elevator-dispatch/stdio/build.sh
```

## Manifest metadata (`app.toml`)

- **App:** `elevator-dispatch` (`Elevator Dispatch`, `0.1.0`), web adapter route `/elevator-dispatch`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/elevator-dispatch-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`; 30 `expect` tests in `game/Game.roc`)
