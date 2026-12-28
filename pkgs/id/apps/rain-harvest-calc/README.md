# Rainwater Harvesting Calculator

Enter `yield 40 15 80` for a catchment yield: 40 m² of roof in 15 mm of rain at 80% collection efficiency yields 480.0 litres (one millimetre of rain on one square metre is one litre).

Enter `size 80 10` to size storage for a dry spell: using 80 litres a day over a 10-day garden target needs 800 litres of storage, four standard 200-litre barrels (rounded up via integer ceiling division). Enter `flush 40` for a first-flush diverter volume: diverting the first 0.5 mm of rain over a 40 m² roof takes 20.0 litres.

## Validation & arithmetic

Each command must be a single line of at most 200 UTF-8 bytes. Invalid entries leave the previous result intact.

- `yield <area_m2> <rain_mm> <efficiency_pct>`: roof area > 0 m² (up to 1 decimal), rainfall > 0 mm (up to 1 decimal), whole efficiency 1–100%; rounded half-up to tenths of a litre.
- `size <daily_litres> <dry_days>`: whole daily use 1–100,000 litres, whole dry spell 1–365 days.
- `flush <area_m2>`: roof area > 0 m² (up to 1 decimal); integer half of tenths of a litre.

## Hosts and checks

Use `example` (runs `yield 50 20 90`), `help`, or `reset` (clears the challenge and re-deals its jobs, keeping the calculator result and workspace). A host can save the snapshot string, which stores the last accepted `yield`, `size`, or `flush` command in plain text (`restore` replays valid prefixed commands and falls back to the initial state otherwise); a running or finished challenge appends a `game ...` record, as does an idle state carrying a re-dealt seed or hint/miss debt (older 18-, 20- and 22-word records still restore; a clean idle snapshot stays exactly the legacy calculator command).

- **Manifest & program:** `pkgs/id/apps/rain-harvest-calc/app.toml` (`id = "rain-harvest-calc"`, `name = "Rainwater Harvesting Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`)
- **Route:** `/rain-harvest-calc` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rain-harvest-calc-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:36` `wants = |_model| "{}"`; see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

- **Tests:** `core/App.roc` contains 31 inline `expect` checks (`roc test core/main.roc`)

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/rain-harvest-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-harvest-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-harvest-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rain-harvest-calc/stdio/build.sh
```

## Challenge mode

Type `challenge` (or `play`) for the 8-job arcade challenge: exact litres (and one barrel count) for eight escalating catchment, storage and first-flush jobs. The host seed deals one of 12 input variants (seed 0 is the original set); restarting, retrying, quitting, resetting or losing a life re-deals, so answers cannot simply be memorised, and a lost life never reveals the exact answer for the retry. Answer exactly with `answer <n>` (or a bare number, or move the pick with `+`/`-` — it starts on the job's step grid, so every answer is reachable button-only — then `answer`); too low falls short and too high overshoots. Three tries per job, three lives per campaign, streak bonuses, and three staged `hint`s per job that shave 15 points each off the job's award (never free, even at score 0: unpaid hint/miss charges become debt, capped at 180, that survives quit/reset/restore and is taken from later awards, and losing a life caps the grade below S). `undo` takes back only a pick adjustment — answers and hints are final, so their feedback cannot be refunded. `next` after a win banks the score into a harder, re-dealt set (inputs lift through set 41; final grade S ≥1950 of a perfect 1980, A ≥1700, B ≥1300, C ≥1000, D ≥700, else F, and a loss is always grade F), after a loss it eases back one set with the banked score capped to that set and fresh inputs, and `quit` returns to the calculator, which (with `example`) is paused mid-job. The view's state-aware `Buttons:` row lists only verbatim commands that work in the current state — idle `Buttons: [challenge] [example] [help] [reset]`, playing e.g. `Buttons: [+] [-] [answer] [hint] [undo] [quit] [help]` (`[-]`, `[hint]` and `[undo]` drop out when unavailable), finished `Buttons: [next] [challenge] [quit] [help] [reset]` — and the Panel actions mirror it, so the default-controls deck, text box and Quake terminal all send the same commands. Junk or invalid input after a win/loss is an error that leaves the finished campaign untouched; only a successful calculator/workspace command clears it. Snapshot `game ...` records are validated against reachable states (score bounded by what the cleared jobs could earn, a win's pick is the exact final answer, an undoable previous state is only one pick step away, debt capped), so forged records restore to the initial state; legacy calculator snapshots restore unchanged.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` apps are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `10`–`360` min).

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Native world host (`program/main.roc` -> `App.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`roc-world`, plus adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `App.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/rain-harvest-calc-web.wasm` for route `/rain-harvest-calc` (`[interfaces.web] mode = "adapter"`).
- **Stdio host (`stdio/main.roc` -> `App.stdio_program`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` (`core/App.roc:36`):** returns `wants = |_model| "{}"` (zero host capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `app.toml` (`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`, `line_mode = true`).
