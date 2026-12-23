# Artillery Duel

Two cannons face each other across seeded hills on a **40×16** field: yours (`P`) on column 4 (0-based index `3`) and the computer's (`C`) on column 37 (0-based index `36`). Land a shell within one column of the enemy cannon before it lands one beside yours.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `artillery-wind` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/artillery-wind"`
- **WASM bundle:** `web/artillery-wind-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface / input:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`game/Game.roc`):** emits `{"v":1,"subscribe":[],"requests":[]}`.

## Controls

Commands are lowercase and case-sensitive (`update` in `game/Game.roc`):

- `w` / `s`: raise / lower cannon angle in 5-degree steps from `15°` to `75°` (starts at `45°`).
- `a` / `d`: lower / raise power by 1 from `10` to `30` (starts at `20`).
- `x`: fire a shell.
- `v`: cycle difficulty (`Normal` → `Hard` → `Easy`) while no other accepted input has been recorded (`path == ""`).
- `reset`: restart the current normalized seed at default `Normal` difficulty (`init(m.seed)`).
- `records` *(stdio)*: toggle JSON `records` export view (`stdio/main.roc`).

## Ballistics, Opponent & Scoring

- **Terrain & wind:** Seeds are normalized modulo `90` (`0..89`). Two seeded stepped-tent hills rise from a baseline height of `3` (capped at `13`). Wind ranges from `0..6` (push `-3..+3`, displayed as `Wind <<< 3` through `Wind calm` to `Wind >>> 3`) and changes after each completed volley.
- **Flight & craters:** Shells fly a fixed-point arc (`64` sub-units per cell, gravity `4` per step, up to `400` steps) with the path rendered as `.`. A shell that leaves the field is lost; any other landing digs a crater (depth `2` at impact column, `1` on adjacent columns).
- **Computer opponent:** Answers each of your shots in the same wind, aiming wide at first and closing in by one column every volley: starting `8` columns off on `Easy` (`1`), `6` on `Normal` (`2`), and `4` on `Hard` (`3`).
- **Win / loss & bounds:** Win within `20` volleys for `300 + 20 * (20 - volley)` points. Landing a shell within one column of your own cannon loses immediately, and exceeding `600` accepted inputs (`max_path`) ends the run as a loss.

## Export & Snapshot Formats

- **`records` JSON:** emits `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `volley`, and `app_result` (`app_id: "artillery-wind"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`).
- **Snapshot (`AW1<seed+10><difficulty><path>`):** `6` to `606` UTF-8 bytes consisting of `AW1`, a two-digit encoded seed (`10`–`99` for seeds `0`–`89`), difficulty digit (`1`–`3`), and the accepted input tape (`w`, `s`, `a`, `d`, `x`). `restore` replays the tape from `start(seed, difficulty)` and requires canonical round-trip equality (`snapshot(replay) == text`), falling back to `init(0)` on malformed input.

## Test

`game/Game.roc` includes 19 `expect` tests covering seeded terrain, ballistics, craters, opponent difficulty scaling, bounds, `records`, and `AW1` snapshot/restore validation.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/artillery-wind/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/artillery-wind/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/artillery-wind/stdio/build.sh
```
