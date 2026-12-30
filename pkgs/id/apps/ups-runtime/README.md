# UPS Runtime

Estimate how long a UPS or battery bank keeps a load running. A 1000 Wh battery feeding a 200 W load through an 85% efficient inverter, discharged to 80% depth, runs about 3 h 24 min (3.4 hours): 1000 × 0.85 × 0.80 = 680 Wh usable, divided by 200 W. The panel also shows the usable energy and the runtime at half, one and a half, double and triple the load.

Enter `runtime 1000 200 85 80` on the line-based host. Efficiency and depth of discharge are optional and default to 85 and 80 percent, so `runtime 1000 200` gives the same answer. The `example`, `help` and `reset` commands work across hosts.

Enter battery capacity in watt-hours (volts times amp-hours) from 0.1 to 999999.9, the load in watts from 0.01 to 999999.99, and efficiency and depth of discharge above 0 and up to 100 percent with one decimal. All arithmetic is in integers and each runtime is rounded once, half up, to the minute. The estimate assumes a steady load; real batteries deliver less under heavy loads, in the cold and as they age. It makes no network requests.

Workspace commands (powered by `id-utility-kit`): `ascii` (escape-free `<= 78`-column runtime curve), `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `router-mini`, `workstation`, `rack-2u`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Circuit-model helpers (powered by `id-circuits` `Runtime`): `size <minutes> <load_w> [eff] [dod]` (`Runtime.energy_for`), `maxload <wh> <minutes> [eff] [dod]` (`Runtime.load_for`), and `stage <min:w> [<min:w> ...]` (`Runtime.remaining_after`).

## Challenge Campaign

An 8-job arcade campaign over the same UPS math. Every job wants one exact whole-number answer — too low falls short, too high overshoots:

| Job | Prompt                                                                                                              | Answer                                                  |
| --- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| 1   | 500 Wh battery, 80% efficiency, 50% depth — usable watt-hours?                                                      | 200 (500×0.80×0.50)                                     |
| 2   | 1000 Wh, 200 W load, 85% efficiency, 80% depth — runtime in minutes?                                                | 204 (680 Wh usable / 200 W = 3.4 h)                     |
| 3   | 600 Wh, 50 W load, 80% efficiency, 75% depth — runtime in minutes?                                                  | 432 (360 Wh usable / 50 W = 7.2 h)                      |
| 4   | Size a battery for 120 minutes at 100 W, 80% efficiency, 50% depth — minimum watt-hours?                            | 500 (200 Wh delivered / 0.40)                           |
| 5   | 1000 Wh must last 120 minutes, 85% efficiency, 80% depth — maximum load in watts?                                   | 340 (680 Wh usable / 2 h)                               |
| 6   | 1000 Wh bank, 80% efficiency, 50% depth; stages 30 min at 200 W then 60 min at 100 W — stored watt-hours remaining? | 500 (200 Wh delivered uses 500 Wh stored)               |
| 7   | 2400 Wh must last 240 minutes, 90% efficiency, 80% depth — maximum load in watts?                                   | 432 (1728 Wh usable / 4 h)                              |
| 8   | 2000 Wh bank, 85% efficiency, 80% depth; after 60 min at 340 W, minutes at 170 W remaining?                         | 360 (1500 Wh stored left, 1020 Wh usable / 170 W = 6 h) |

- **Commands:** `play` (aliases `start`, `begin`, `again`) starts a campaign; `next` restarts after a win or loss. `answer <n>` commits an answer, a bare number (`200`) does the same mid-job, and `+`/`-` (aliases `up`/`down`, `right`/`left`, `more`/`less`, `w`/`s`, `d`/`a`) adjust a pick that plain `answer` (aliases `guess`, `submit`, `enter`, `go`) commits. `hint` (alias `clue`) gives up to 3 staged hints per job, `undo` takes back one move (answer, hint, or pick change; workspace undo otherwise), `score` reports standing, and `quit` (alias `stop`) leaves the campaign. The button row `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` shows during/after a campaign, and Panel actions (Play, Answer, Hint, Next, How to use) drive the same commands.
- **Scoring:** clearing a job awards `50 + 25×level + 25×unused tries + 10×streak − 15×hints used`; a miss costs 10 points (floored at 0) and one of 3 tries per job. Running out of tries costs one of 3 lives and retries the job with the exact answer revealed; running out of lives ends the campaign. Clearing all 8 jobs wins (a flawless run scores 1980). `DANGER` warnings flag the last try and the last life.
- **Calculator interplay:** the calculator and workspace are paused mid-job (commands fail until you answer, hint, undo, or quit), so a stale result can never answer a job. Using the calculator (or `example`) after a win or loss clears the campaign; while idle, view and records show the calculator rows exactly as before, with game rows appearing only during/after a campaign.
- **Persistence:** during/after a campaign, `snapshot` appends one `game ...` suffix record (level, score, lives, tries, pick, hints, streak, status, plus the one-step undo state) to the usual `runtime ...` snapshot, so host saves restore the whole game; legacy snapshots without the suffix restore unchanged.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "ups-runtime"`, `name = "UPS Runtime"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/ups-runtime"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ups-runtime-web.wasm"`, `purity = "pure"`, `permissions = []`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Wants & inline tests:** `core/App.roc` returns `wants = |_model| "{}"` and includes 46 inline `expect` tests.

Run in the pinned ID build environment from `pkgs/id/apps/ups-runtime/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:88-89`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, 46 inline `expect` checks).

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "ups-runtime"`, `name = "UPS Runtime"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/ups-runtime"`, `wasm_bundle = "web/ups-runtime-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `core/App.roc:88-89` (`wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/ups-runtime/core/main.roc` (46 inline `expect` checks in `core/App.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/ups-runtime/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/ups-runtime/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/ups-runtime/stdio/build.sh`
  - `node pkgs/id/apps/ups-runtime/test-web.mjs`
