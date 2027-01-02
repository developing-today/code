# Starfall Barrage

Vertical bullet-hell danmaku shoot-'em-up written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Pilot your starfighter across a 15x11 vertical arena through 3 enemy waves and a multi-pattern Dreadnought Boss:

- **Focus Mode (`focus` / `f`)**: Toggle between Normal (2-tile speed, 3-column spread fire) and Focus (1-tile precision micro-dodge, high-DPS concentrated center laser).
- **Bullet Grazing**: Skim adjacent to enemy bullets (`*`) to rack up `+45` graze bonus points and earn an extra Starbomb every 20 grazes!
- **Starbomb (`bomb` / `b` / `space`)**: Clears every enemy bullet on screen (+25 pts each) and blasts all enemies for 24 damage.

## Controls

| Command                                       | Effect                                                 |
| --------------------------------------------- | ------------------------------------------------------ |
| `up`/`w`, `down`/`s`, `left`/`a`, `right`/`d` | Move (2 tiles normal, 1 tile focused) and auto-fire    |
| `focus` / `f`                                 | Toggle Focus Speed & Concentrated Beam (0-tick toggle) |
| `bomb` / `b` / `space`                        | Detonate screen-clear Starbomb                         |
| `wait` / `.`                                  | Hold position and fire 1 tick                          |
| `reset` / `seed <n>`                          | Restart sortie or switch deterministic bullet seed     |
| `records` / `help` / `back`                   | Toggle JSON telemetry, help overlay, or arena view     |

## `app_result` Schema

`records(model)` ([`game/Game.roc`](game/Game.roc) L530–L561) emits a top-level JSON object (`app_id`, `seed`, `wave`, `score`, `grazes`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "starfall-barrage"`, `result_kind: "score"`, `players` (`["pilot"]`), `outcome` (`"cleared"`/`"defeated"`/`"in_progress"`), `score`, `leaderboard_eligible`, `wave`, `boss_hp`, `grazes`, `enemies_destroyed`, `bombs_used`, `lives_left`, and `summary`.

## Verification

```sh
roc check pkgs/id/apps/starfall-barrage/program/main.roc
roc test pkgs/id/apps/starfall-barrage/game/main.roc
```

### Manifest (`app.toml`) & Wants Protocol Audit

Verified line-by-line on `2027-01-02T16:56:17Z` (`2027-01-02T10:56:17-06:00`, `base_sha` `5ae638acf5e4`, producer `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T16:56:17Z|2027-01-02T10:56:17-0600`) against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (646 lines, 7 col-0 `expect` checks at `L596–641`, `program` `L51–61`, `stdio_program` `L63–68`, `wants` `L527–528`, `records` `L530–531`, `app_id` `L536,551`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), build wrappers (`program/build.sh:10`, `web/build.sh:10`, `stdio/build.sh:10`), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift, `compiled_by_producer: false`):

| Field / Contract     | Manifest (`app.toml`)                                                                                                                                                                                                                                                                                  | Implementation Evidence                                                                                                                              |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| App identity         | `id = "starfall-barrage"`, `name = "Starfall Barrage"`, `version = "0.1.0"`, `primary_genre = "shmup"`, `genres = ["shmup", "arcade", "action", "bullet-hell"]`, `topics = ["arcade", "sci-fi"]`, `tags = ["shmup", "bullet-hell", "danmaku", "grazing", "focus-mode", "boss-fight", "deterministic"]` | Matches `app_id: "starfall-barrage"` in [`game/Game.roc`](game/Game.roc) L536, L551                                                                  |
| Program entrypoint   | `[program]` `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                                                                                                | [`program/main.roc`](program/main.roc) binds `Game.program` (`roc-world/platform.roc`)                                                               |
| Web & Stdio adapters | `[interfaces.web]` `mode = "adapter"`, `route = "/starfall-barrage"`, `wasm_bundle = "web/starfall-barrage-web.wasm"`                                                                                                                                                                                  | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (Midway wrapper), [`stdio/main.roc`](stdio/main.roc) (`Game.stdio_program`)           |
| Purity & Wants       | `purity = "pure"`, `permissions = []`, `line_mode = true`, `default_surface = "text"`                                                                                                                                                                                                                  | `wants = \|_st\| "{}"` at [`game/Game.roc`](game/Game.roc) L527–L528 (empty wants per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) |
| Snapshot & Tests     | 8 supported platforms (`roc-world`..`roc-ssh`)                                                                                                                                                                                                                                                         | `snapshot`/`restore` (`SB1:` tape) L563–L592; 7 inline `expect` blocks L596–L641 (646 lines total)                                                   |

## Living Roc Host ABI Cross-Reference

Starfall Barrage targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `1f4cb891098c`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (native `x64musl` and `arm64musl` targets; 3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
