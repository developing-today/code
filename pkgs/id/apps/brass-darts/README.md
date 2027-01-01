# Brass Darts

Play 101 double-out. Throw three darts per visit and get from 101 to
exactly zero on a double or the center bull. The scoreboard counts
points earned, while Left shows how many points the active player needs.
Overshoot, leave one, or reach zero on the wrong ring and the whole
visit is void (the notice says which). After eight rounds the highest
score (smallest Left) wins if nobody checked out. Joint leaders draw.

The view always shows the goal line, the exact checkout double when one
is on (setup play is your own call), the pace needed per visit to finish
before the visits run out (it climbs every round the checkout slips), a
danger line (a bust warning when the current aim would void the visit, or
the nearest rival's remaining points, called out when a rival is on a
finish), and a projected score. Throw notices report points, visit total,
your best visit, points left, and drift from the aim. The end screen
names the result (`YOU WIN`, `P<n> WINS`, `CPU P<n> WINS — you lose`, or
`DRAW`), the winning margin, and a match score with an S–F grade: best
human points, a checkout bonus, capped margin and best-visit credit,
minus penalties per human bust and per coach dart. A close loss can
still grade well; a blowout grades F.

Use lowercase `a`/`d` around the standard clockwise board and `w`/`s` to switch
rings. Lowercase `x` throws. Singles, doubles and triples score one, two and three
times the sector value. Outer bull scores 25 and center bull 50.
Throws can drift into adjacent sectors or slide to singles. The bull has
no sector, so `a`/`d` there explain themselves instead of doing nothing.

A new game starts with 1 human player (seats 2–4 CPU) at **Normal**
difficulty. Before the first throw, lowercase `u` cycles 1–4 local players
and lowercase `v` cycles CPU difficulty (`Normal -> Hard -> Easy`);
after the first throw setup is locked and `u`/`v` say so. Higher
difficulty sharpens the CPU and makes human throws drift more. Lowercase
`b` is a **coach dart**: it auto-aims and throws for a human seat, but
only 3 are available per match (shared across human seats) and each one
costs score points, so it cannot play the match for you. `c` advances one
CPU dart, and `f` fast-forwards all CPU darts until a human seat or the
end of the match. Commands are exact lowercase keys: junk, extra
arguments, or capitalised input get a loud `ERROR:` notice and change
nothing; a real key at the wrong time gets a `NOTICE:` explaining why.

`r` or `reset` restarts **keeping the chosen humans, difficulty, and
level** — but once any dart has been thrown the restart (and every `n`
next match) moves to a fresh, unrevealed seed, so a memorised sequence of
drifts and CPU throws cannot be replayed for a better grade. Restarting
before the first throw just resets the setup screen. After a human win,
`n` escalates difficulty one step (capped at Hard) and raises the level,
which sharpens CPU aim further; a CPU win or draw keeps difficulty and
level for a retry on the fresh seed.

Every view ends with a declared button row for the default-controls deck,
text box, and Quake terminal, listing only actions that work right now,
e.g. `Buttons: [u] humans  [v] difficulty  [a] sector-  [d] sector+
[w] ring+  [s] ring-  [x] throw  [b] coach (3 left)  [r] restart` at
setup (the `[b]` button disappears once coach darts run out),
`Buttons: [c] CPU dart  [f] fast-forward  [r] restart` on a CPU turn, and
`Buttons: [n] next match  [r] restart  [reset] fresh seed` at the end.
Keyboard/text input works exactly as before.

## State, Records, and Snapshots

- **Snapshots:** legacy `B4` core, byte-identical while no coach dart is spent and the level is 1, so old snapshots restore exactly as before: `B4<seed+10000000000><humans><difficulty><10+cursor><path>` (odd core length `17..=209` bytes). When coach darts are spent or the level is above 1, an additive `A<autos>L<100+level>` suffix carries those two fields (autos `0..3`, level `1..99`). `restore` replays committed throws (CPU darts via the same policy aim, so fast-forwarded matches replay identically; busts and best visit are recomputed) and falls back to `init(0)` unless `snapshot(candidate) == text`, which rejects crafted prefixes, out-of-range setup/cursor/suffix digits, the noncanonical zero suffix, invalid throw codes, CPU codes that are not the policy aim, and trailing codes after the match ends — forgery is bounded to states reachable by real throws. Transient feedback notices are not saved; a restored game shows the last throw's notice.
- **Records & Wants:** `records` emits JSON with `p1`, `p2`, `p3`, `p4`, `humans`, `difficulty`, `seat`, `cpu`, `score`, and `app_result` (`app_id: "brass-darts"`, `result_kind: "match"`, `players: ["p1","p2","p3","p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`), plus additive `points`, `grade` (`"-"` until the match ends, then `"S"`–`"F"`), and `level`. `wants` returns `{}` (`game/Game.roc:399-400`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).

## Platforms, Build, and Test

Declared in `app.toml` (`id = "brass-darts"`, `name = "Brass Darts"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, web adapter route `/brass-darts`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/brass-darts-web.wasm"`, `purity = "pure"`, `permissions = []`; 81 inline `expect` checks in `game/Game.roc`). `platforms.supported` declares all 8 targets: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (the five line-mode gateway targets share the `roc-world` program via `line_mode = true`):

| Platform       | Entrypoint         | Build script            | Output                     |
| -------------- | ------------------ | ----------------------- | -------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/brass-darts.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/brass-darts-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/brass-darts-stdio`  |

All three build scripts delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh). In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text view. From the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/brass-darts/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/brass-darts/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/brass-darts/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/brass-darts/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/brass-darts/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/brass-darts/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/brass-darts/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/brass-darts/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/brass-darts/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app brass-darts
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                                                                         | Verified source                                                                                                                                                     |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `brass-darts` / `Brass Darts` / `0.1.0`                                                                                                                | `app.toml:2-4`, [`game/Game.roc`](game/Game.roc)                                                                                                                    |
| `[app].description`                         | Aim for a sector and a ring. Throw three darts per visit. Count down from 101, finishing exactly on a double or bull. Closest wins after eight rounds. | `app.toml:5`                                                                                                                                                        |
| `[app].primary_genre` / `genres`            | `dice` / `["dice", "push-your-luck"]`                                                                                                                  | `app.toml:6-7`                                                                                                                                                      |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                               | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`brass-darts.wasm`)                          |
| `[interfaces.web].mode` / `route`           | `adapter` / `/brass-darts`                                                                                                                             | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                                    |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                                              | `app.toml:18` (8 platforms)                                                                                                                                         |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                                                                        | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`brass-darts-stdio`) |
| `[platforms].wasm_bundle`                   | `web/brass-darts-web.wasm`                                                                                                                             | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`brass-darts-web.wasm`)                                                                         |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                                          | `app.toml:22-23`, `wants =                                                                                                                                          | _m  | "{}"`at`game/Game.roc:399-400` (`81`inline`expect` checks) |

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`,
  `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:399-400` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`: `purity = "pure"`, `permissions = []`; 81 inline `expect` checks in `game/Game.roc`).

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py)).
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [ID Roc Game Workflow](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
