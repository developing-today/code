# Word Search

A deterministic single-player word-search game for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. The seeded deal places each
validated target forwards, backwards, vertically, or diagonally in a 10×10
letter grid. Remaining cells use seeded samples from the target-word letter
distribution (A–Z is the fallback for an empty word list). Words are
listed below the board; a target is marked found when its exact straight path
is selected, and the game ends when all displayed words are found.

Coordinates are row-major cell indices from 0 through 99. Use
`select <start-index> <end-index>` in text/stdio, or tap the start and end cells
in the web/world board; endpoints may be given in either order. Invalid and out-of-range paths are ignored; a straight path that
misses every target counts a mistake (-10). Found words score
100 + 10 per letter; **hint** (or the [Hint] button) reveals a
target's first cell for -25. WASD moves a keyboard cursor and **X**
anchors/selects at it; [Hint] [Reset] buttons sit under the board. The `reset` command repeats the same deal.

`Game.deal(seed, words)` normalizes ASCII letters to uppercase, ignores empty,
malformed, duplicate, or overlong words, and deterministically omits any word
that cannot be placed. The public `init(seed)` deal uses ROCKET, PLANET, ORBIT,
COMET, and STAR. The full seed, board inputs, found words, current highlight,
and command history are covered by a canonical JSON snapshot. Invalid snapshots
restore a fresh seed-zero deal.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/word-search/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/stdio/build.sh
node pkgs/id/apps/word-search/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app word-search
```

All game rules and transitions live in [`game/Game.roc`](game/Game.roc); the three platform
entrypoints only expose that shared implementation.

## Manifest & Platforms (`app.toml`)

- **App:** `id = "word-search"`, `name = "Word Search"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/word-search"`
- **Supported platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/word-search-web.wasm"`
- **Capabilities & tests:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at [`game/Game.roc`](game/Game.roc) lines `259-260`, and 29 inline `expect` checks in [`game/Game.roc`](game/Game.roc))

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                                           |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `word-search` / `Word Search` / `0.1.0`                                                                               | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L264`, `L277`; `29` inline `expect` checks)                                           |
| `app.primary_genre` / `genres`            | `puzzle` / `["puzzle", "logic"]`                                                                                      | Matches puzzle catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                                               |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L8`) exposes `Game.program` (`game/Game.roc:26-36`)                                                             |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/word-search"`                                                                          | [`web/main.roc`](web/main.roc) (`L8`) exposes `Game.program`; builds `web/word-search-web.wasm`                                                          |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L8`) exposes `Game.stdio_program` (`game/Game.roc:37-42`); standalone build scripts in `program/`, `web/`, `stdio/` |
| `platforms.default_surface` / `line_mode` | `text` / `true`                                                                                                       | Text-first line-oriented command interface in `game/Game.roc`                                                                                            |
| `platforms.purity` / `permissions`        | `pure` / `[]` (`app.toml:22-23`)                                                                                      | Matches `wants = \|_model\| "{}"` in [`game/Game.roc`](game/Game.roc) (`L259-260`)                                                                       |

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc)):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program` at `game/Game.roc:36`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc)):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program` at `game/Game.roc:36`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc)):** binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program` at `game/Game.roc:42`) for the native `x64musl` 3-callback host [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` ([`game/Game.roc`](game/Game.roc), lines `259-260`):** defines `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
