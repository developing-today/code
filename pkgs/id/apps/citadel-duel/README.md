# Citadel Duel

Best-of-5 competitive tactical melee arena duel written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Battle scaled AI champions across a 9x5 walled courtyard with twin central stone pillars (`#`). Read the opponent's telegraphed intent each tick to strike, lunge, dash, or guard-parry for riposte damage and stun windows.

- **5 Champion Tiers**: `1` Vanguard (1150 Elo), `2` Blade-Dancer (1300 Elo), `3` Iron Warden (1480 Elo), `4` Shadow Duelist (1650 Elo), `5` Grandmaster (1820 Elo).
- **Guard & Parry**: Guarding against an incoming Strike or Lunge negates all damage, stuns the foe for 1 tick, deals 16 riposte damage, and records a tactical parry assist.
- **Lunge & Pillar Slam**: Lunge closes 2 tiles for 22 damage (costs 2 stamina) and awards a `+10` pillar-slam bonus + assist if the foe is pinned next to a stone pillar.
- **Best of 5**: First to 3 round wins decides the match (`won` / `lost` / `draw`).

## Controls

| Command                                          | Effect                                                     |
| ------------------------------------------------ | ---------------------------------------------------------- |
| `north`/`w`, `south`/`s`, `west`/`a`, `east`/`d` | Step 1 tile and recharge stamina                           |
| `strike` / `j`                                   | Melee slash (range 1, 24 dmg, costs 1 stamina)             |
| `lunge` / `k`                                    | Dash-thrust toward foe (range 2, 22 dmg, costs 2 stamina)  |
| `guard` / `l`                                    | Brace shield (parries Strike/Lunge for 16 riposte + stun!) |
| `dash` / `e`                                     | Evade 2 tiles away from opponent (costs 1 stamina)         |
| `wait` / `.`                                     | Hold position and recover `+2` stamina                     |
| `tier <1..5>`                                    | Restart match against chosen champion Elo tier             |
| `forfeit`                                        | Concede match (`outcome: "lost"`)                          |
| `reset` / `seed <n>`                             | Restart match or switch seed                               |
| `records` / `help` / `back`                      | Toggle JSON telemetry, help overlay, or arena view         |

## `app_result` Schema

`records(model)` (`game/Game.roc:622-658`) emits a top-level JSON wrapper (`app_id`, `seed`, `tier`, `opponent_elo`, `kills`, `deaths`, `assists`, `score`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "citadel-duel"`, `result_kind: "match"`, `players` (`["duelist", opponent_name]`), `outcome` (`"won"`/`"lost"`/`"draw"`/`"in_progress"`), `score`, `leaderboard_eligible`, `kills`, `deaths`, `assists`, `opponent_elo`, `elo_delta`, `rounds_won`, `rounds_lost`, `parries`, and `summary`. `snapshot`/`restore` (`game/Game.roc:660-689`) serialize command-log replays using the `CD1:` prefix.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (770 lines, 6 col-0 `expect` checks at `L725-765`, `program` `L55-65`, `stdio_program` `L67-72`, `wants` `L619-620`, `records` `L622-623`, `app_id` `L628,645`), [`program/main.roc`](program/main.roc) (`L10`), [`web/main.roc`](web/main.roc) (`L10`), [`stdio/main.roc`](stdio/main.roc) (`L10`), build wrappers (`program/build.sh:10`, `web/build.sh:10`, `stdio/build.sh:10`), and host ABI docs on `2027-01-02T16:56:17Z` (`2027-01-02T10:56:17-06:00`, `origin/main` `5ae638acf5e4`, producer `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T16:56:17Z|2027-01-02T10:56:17-0600`; 0 manifest/source drift; `compiled_by_producer: false`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                                                                              | Verified source / contract alignment                                                                                                                                                                                                                                                 |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app]`                      | `id = "citadel-duel"`, `name = "Citadel Duel"`, `version = "0.1.0"`, `primary_genre = "arena"`, `genres = ["arena", "tactics", "action", "fighting"]`, `topics = ["arcade", "strategy"]`, `tags = ["duel", "arena", "elo", "kda", "parry", "tactical", "deterministic"]` | Matches `records` `app_id = "citadel-duel"` (`game/Game.roc:628,645`) and directory `pkgs/id/apps/citadel-duel/`.                                                                                                                                                                    |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                                                                              | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:65`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                            |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/citadel-duel"`                                                                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                                           |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/citadel-duel-web.wasm"`                                                     | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `Game.stdio_program` (`game/Game.roc:72`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh)). `game/Game.roc` has 6 inline `expect` blocks (`L725, L730, L737, L752, L758, L765`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                                                                    | `wants = \|_st\| "{}"` (`game/Game.roc:619-620`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                                            |

## Living Roc Host ABI Cross-Reference

Citadel Duel targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `5089b6950d39`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (native `x64musl` and `arm64musl` targets; 3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
