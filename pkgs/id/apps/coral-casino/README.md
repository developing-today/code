# Coral Casino

Play six rounds of open-hand Twenty-One. Each of four seats starts with
24 fictional chips, risks two each hand and competes for the highest final
balance. Tied leaders draw. Chips have no monetary value. The view shows a
GOAL line, a DANGER warning when P1 is trailing into the final hand, down
to a few chips, or mathematically unable to catch the leader, and a RESULT
line with P1's score and grade (S/A/B for a clear win by final chips, C for
a shared lead, D within four chips, F otherwise) when the match ends.

- The view ends with a state-aware `Buttons:` row; every label is a command
  that works exactly as typed in that state. Commands are case-insensitive
  and accept bracketed forms (`[hit]`) and aliases (`h`/`s`, `players`,
  `difficulty`, `restart`, `new`); they are canonicalised before being
  recorded. Unknown, extra-word or mistimed commands (for example `hit`
  before dealing, `deal` mid-hand, `double` after the first decision, or
  changing setup mid-match) explain themselves and consume no turn.
- Set the human count with **humans** and the bot difficulty with **level**
  before dealing; setup locks once the match starts. Pass the device in
  seat order. **deal** deals the initial cards.
- On your turn **hit** hits, **stand** stands and **double** doubles the
  stake in exchange for exactly one more card on your first decision.
- Aces are worth 1 or 11. A two-card 21 wins three chips, beats a drawn
  21 and pushes against another natural. Busts always lose. The common
  dealer stands on all 17s, including soft 17. Each round uses a fresh
  single deck. No splits, insurance or surrender.
- **auto** plays one human decision with the same policy the bots use at
  the chosen difficulty (and deals when no hand is live); **cpu** advances
  a computer seat manually in hosts without automatic scheduling;
  **advance** runs every computer seat in a row until a human seat
  or the end of the match. Easy
  players stand at 13, normal players at 17, and hard players use soft
  totals, doubling opportunities and the dealer's exposed card.
- **reset** replays the same match keeping the human count and difficulty.
  After six hands, **next** starts a new match on the next seed keeping
  the setup — and if a human won, the bots level up one difficulty step
  (capped at Hard) for the rematch. Snapshots replay only legal canonical
  commands; a refusal note rides as an additive suffix, and legacy
  snapshots without one restore exactly as before.

The Roc guest is deterministic. Play with trusted friends on a shared
device, since a saved seed lets anyone reconstruct the cards.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "coral-casino"`, `name = "Coral Casino"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/coral-casino"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/coral-casino-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`game/Game.roc:433-434` declares `wants = |_m| "{}"`; 45 inline `expect` checks in `game/Game.roc` at `L523-674`)
- **Build & test:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh) (and `stdio/main.roc` binds `Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)). From the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/coral-casino/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/coral-casino/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/coral-casino/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/coral-casino/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/coral-casino/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/coral-casino/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/coral-casino/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/coral-casino/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/coral-casino/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app coral-casino
```

Buttons words (`deal humans level auto reset`, then `hit stand double auto reset`, `cpu advance reset` on bot turns, `next reset` after six hands) canonicalise to the tape keys; soft totals, bust/21, the leader, DANGER and the final grade show live.

## `app_result` Schema

`records(m)` ([`game/Game.roc`](game/Game.roc) L436–L445) emits a top-level JSON object (`p1`, `p2`, `p3`, `p4`, `humans`, `difficulty`, `seat`, `cpu`, `score`, `app_result`) whose nested `app_result` object contains `app_id: "coral-casino"`, `result_kind: "match"`, `players` (`["p1", "p2", "p3", "p4"]`), `score`, `outcome`, and `summary`. `snapshot` ([`game/Game.roc`](game/Game.roc) L457–L458) and `restore` ([`game/Game.roc`](game/Game.roc) L498–L499) use the `C4` prefix with optional `~<a..k>` note suffix (replaying `15`–`263` byte tapes with `humans` `1..4` and `difficulty` `1..3`).

### Manifest (`app.toml`) Audit

Verified line-by-line on `2027-01-02T15:56:28Z` (`2027-01-02T09:56:28-06:00`, `origin/main` `86f6292e02bc`, producer `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T15:56:28Z|2027-01-02T09:56:28-0600`) against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (674 lines, 45 inline `expect` checks at `L523–L674`, `program` `L17–L27`, `wants` `L433–L434`, `records` `L436–L445`, `app_id` `L445`), platform entrypoints, and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift, `compiled_by_producer: false`):

| Field                                   | Declared value                                                     | Verified source                                                                                                                        |
| --------------------------------------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`         | `coral-casino` / `Coral Casino` / `0.1.0`                          | `app.toml:2-4`, `game/Game.roc:445` (`app_id: "coral-casino"`)                                                                         |
| `[app].primary_genre` / `genres`        | `dice` / `["dice", "push-your-luck"]`                              | `app.toml:6-7`                                                                                                                         |
| `[program].kind` / `source`             | `roc-world` / `program/`                                           | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`Game.program`), [`program/build.sh`](program/build.sh) -> `build-midway.sh` |
| `[interfaces.web].mode` / `route`       | `adapter` / `/coral-casino`                                        | `app.toml:14-15`, [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) -> `build-midway.sh`                                  |
| `[platforms].supported` / `wasm_bundle` | 8 platforms (`roc-world`..`roc-ssh`) / `web/coral-casino-web.wasm` | `app.toml:18-21`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh)               |
| `[platforms].purity` / `permissions`    | `pure` / `[]`                                                      | `app.toml:22-23`, `wants = \|_m\| "{}"` at `game/Game.roc:433-434`; `45` inline `expect` checks (L523–L674)                            |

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
  (`Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:433-434` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`: `purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:17-27`, 45 inline `expect` checks at `L523-674`).

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py)).
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [ID Roc Game Workflow](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
