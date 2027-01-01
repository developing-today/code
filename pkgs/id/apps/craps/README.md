# Roc Craps world

A one-player Craps world program for `id`, sharing the platform in
`../../examples/roc-world`. It is played with play chips only: the player
starts with 100 chips and plays until they have doubled them to 200 or lost
them all. Each round the player puts 10 chips on the pass line or on don't
pass, then rolls two dice.

The first roll of a round is the come-out roll. Pass wins on 7 or 11 and
loses on 2, 3 or 12; don't pass wins on 2 or 3, loses on 7 or 11, and stands
off on 12. Any other total becomes the point, and the player rolls again
until the point comes back (pass wins) or a 7 does (don't pass wins).

Inputs are `pass` or `dont` to bet, `roll`, and `reset`. Click-classified
primary pointer `release`s on row 1 work too: on `[pass]`, `[don't]` or
`[roll]`.

It is the starter library's Craps witness for seeded randomness (#21553): the
dice come from a xorshift generator seeded by the host and kept in the state,
so a replayed journal or a restored snapshot rolls exactly the same dice on
every peer.

Records are published as JSON: the last roll, the bank, the bet, the point,
the wins and losses, and an `app_result` block of kind `score`. A snapshot is
fixed width: the bet, the point, the dice, the bank, the tallies, how the last
round ended, then the generator state and the seed. One that play could not
leave (a point with no bet, a bank off the 10-chip steps or past 200, or a bet
after the game ended) restores a new game.

## Platforms and manifest

Declared in `app.toml` (`id = "craps"`, `name = "Craps"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program]` `kind = "roc-world"` from `program/`, `[interfaces.web]` `mode = "adapter"` at route `/craps`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/craps-web.wasm"`, `purity = "pure"`, `permissions = []`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/craps-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (the five line-mode gateway targets share the `roc-world` program via `line_mode = true`).
- **Host capability subscription (`wants`):** `game/Game.roc:191` returns `{}` (no host subscriptions or requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Host ABI & Platform Contracts

- **Plaza ABI v1 (`program/main.roc`, `roc-world`):** Targets [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`plaza_*`, v1: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program`.
- **Web Wasm ABI v1 (`web/main.roc`, `roc-web-wasm`):** Targets [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`web_*`, v1) via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`, producing `web/craps-web.wasm` matching `app.toml` `wasm_bundle`.
- **Native stdio (`stdio/main.roc`, `roc-stdio`):** Targets the native `x64musl` 3-callback stdio platform in [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) with `program = Inspect.stdio_resettable(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Capability & checkpoint contract:** Pure guest (`purity = "pure"`, `permissions = []` in `app.toml`); `wants = |_model| "{}"` at `game/Game.roc:191` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), and `snapshot`/`restore` (`game/Game.roc:235`–`255`) encode fixed-width `utf8-text-v1` checkpoints.
- **Text-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "text"` and `line_mode = true`.

## Build and test

```sh
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```

`stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`.

CI builds and tests it (39 inline `expect` tests in `game/Game.roc`) with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T19:17:45Z` (`origin/main` `ad39976d0a28`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                   | Verified source / contract alignment                                                                                                                                                                                                                       |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "craps"`, `name = "Craps"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`                                                                                        | Matches `records` `app_id = "craps"` (`game/Game.roc:219`) and directory `pkgs/id/apps/craps/`.                                                                                                                                                            |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                   | [`program/main.roc`](program/main.roc) (`L13`) binds `Game.program` (`game/Game.roc:50`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/craps.wasm`.                           |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/craps"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L13`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/craps-web.wasm` and runs `wasm_size_budget`.                              |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/craps-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio_resettable(Game.program)`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 39 inline `expect` checks (`L381-453`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                         | `wants = \|_model\| "{}"` (`game/Game.roc:190-191`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                               |
