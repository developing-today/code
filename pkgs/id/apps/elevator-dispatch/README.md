# Elevator Dispatch

A seeded office tower gets a day of riders, and you tune the policy that hands each new hall call to a car. The goal is to beat the plain nearest-car baseline's total wait on the same day.

When a call appears, every car gets a cost and the cheapest car takes the rider (the earlier letter wins a tie):

- **Distance weight:** times the floors between the car and the call.
- **Load weight:** times the riders already given to that car.
- **Reverse penalty:** added once when the car is heading away from the call.
- **Idle cars park at:** where a car with nothing to do goes, or `stay`.

A car stops when someone gets off or one of its riders is waiting there (8 aboard at most), keeps its direction while it has stops ahead, and otherwise turns round. One tick moves a car one floor or opens its doors. A rider's wait runs from the call to boarding.

The baseline is distance weight 1 with nothing else and idle cars staying put. The riders and the baseline's total are fixed by the seed, so the same policy always gives the same result.

## Play

- `W` / `S`: pick a setting before the day starts.
- `A` / `D`: lower or raise it (weights 0 to 9).
- `N`: step one tick. `G`: run the rest of the day.
- `E`: after a day ends, rewind it and edit the policy again.
- `V`: before any other key, change the level. Easy is 8 floors, 2 cars and 20 riders, Normal 10 floors, 3 cars and 36 riders, and Hard 12 floors, 3 cars and 54 riders.

Beating the baseline scores 1000 plus 10 for every tick of waiting saved. Saves hold the seed, the level and every accepted key, at most 600, and restore replays them.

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
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`; 20 `expect` tests in `game/Game.roc`)

Word/button controls (`up/down/left/right/step/run/edit/level`) mirror WASD/N/G/E/V and replay as the same tape keys.

`hint` simulates the day for every one-step policy change and applies the best improving nudge; `undo` replays the tape without its last key; `next` after a day deals the next seed at the same level; wins carry a grade and long waits raise a DANGER line.
