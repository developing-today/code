# Peg Solitaire (peg-solitaire)

Peg Solitaire on the 33-hole English cross board, on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

The game is pure: it reads no clock and no random source, so the same seed and the same moves give the same game on every surface.

## Rules

- The board is a 7x7 square with its four 2x2 corners cut away, leaving 33 holes. All holes but one start with a peg.
- A peg jumps up, down, left or right over a neighbouring peg into the empty hole just beyond it. The jumped peg is removed.
- The game ends when no jump is left. One peg left in the centre is a perfect finish.
- Finishing with **5 pegs or fewer is a WIN** and earns `next`; **6 or more is a LOSE**, and `reset` retries the same seed. There is no seed-shopping command: the seed is set when the run starts, and `next` is locked until a WIN.
- A WIN's `next` deals the next seed/start hole at the next level, where scores multiply by the level. A loss retries the same seed, with the attempt count rising.

| Pegs left at the end | Finish                  | Grade (before hint-debt caps) |
| -------------------- | ----------------------- | ----------------------------- |
| 1, in the centre     | Perfect                 | S (clean: no hints/restarts)  |
| 1, elsewhere         | One peg left            | A                             |
| 2 or 3               | Excellent               | B                             |
| 4 or 5               | Good                    | C                             |
| 6 to 9               | The number of pegs left | D                             |
| 10 or more           | The number of pegs left | F                             |

Score is 100 per peg removed plus a finish bonus (perfect 5000, one peg 3000, 2–3 pegs 1500, 4–5 pegs 500), multiplied by the level, minus hint debt.

**Hints** are capped at **5 per run** with escalating debt (100/200/300/400/500, subtracted from the score and capping the grade; re-asking on the same board charges again). Hint debt and the attempt count survive `reset`, `quit`/`resume`, a loss, an earned `next`, and snapshot restore — none of them shed debt. The hint itself is only ever revealed by buying one; it never appears in the view or records before that.

## Seeds

The seed picks the hole that starts empty. Seed 0, and every multiple of 33, is the classic centre start. Seeds 1 to 32 pick the other holes in reading order, from the top row down. An earned `next` advances the seed by one (wrapping at the `U64` maximum).

## Controls

Every view ends with a state-aware `Buttons:` row. Each button label is exactly a command the parser accepts verbatim — the default-controls deck sends it as-is, and the text box / terminal take the same commands. Only live commands are offered (no `undo`/`reset` before a jump, no `hint` past the cap or after the end, no `next` until a WIN earns it). Button-only play works: `select` a peg that can jump, then press one of its `jump` buttons.

| Surface | Control                                                                                                                   |
| ------- | ------------------------------------------------------------------------------------------------------------------------- |
| Text    | `select <row,col>` selects a peg that can jump; `deselect` clears it                                                      |
| Text    | `jump <row,col> <row,col>` jumps from the first hole to the second                                                        |
| Text    | `hint` (capped, debt), `undo`, `reset` (retry seed, attempt +1)                                                           |
| Text    | `next` (only after a WIN), `quit`, `resume`                                                                               |
| Pointer | Button row under the board (undo / hint / next / reset bands), routed through the same commands, so gating and debt apply |
| Pointer | Click a peg that can jump to select it, then click a highlighted hole                                                     |
| Pointer | Click the selected peg again to deselect it; a secondary click undoes                                                     |

Rows and columns are numbered from 1, so the centre is `4,4`. Pointer events expect a JSON `type: "pointer"`, `event: "release"`, `is_click: true` payload with 0-based `x` (column) and `y` (row) and `button` set to `"primary"` or `"secondary"`. Junk, unknown and extra-argument input is a loud `ERROR:` notice and changes nothing else; a real click that does nothing is likewise an `ERROR:` (non-click pointer events such as presses are filtered silently).

## Views and records

The text view shows pegs as `o`, empty holes as `.`, the selected peg as `@` and the holes it can jump into as `+`, with the level, seed, start hole, score, pegs left, jumps available, moves made, hints left, debt and attempts. Every view carries a `GOAL:` line, a `DANGER:` line (dead-end and stranded-peg warnings), any `ERROR:`/`NOTICE:` line, a bought hint, and the `Buttons:` row. A finished board banners `GAME OVER: WIN` or `GAME OVER: LOSE` with its S–F grade; a quit board banners `QUIT` with `[resume] [reset]` buttons.

`records` emits JSON containing `app_id` (`"peg-solitaire"`), `seed`, `start` (`"<row>,<col>"`), `board`, `pegs`, `jumps`, `moves`, `over`, `perfect`, `tier`, `grade`, `score`, `level`, `hints_used`, `hints_left`, `debt`, `attempts`, `quit`, `notice`, `warning`, `next_earned`, `next_seed`, and an `app_result` object (`app_id`, `result_kind: "completion"`, `players: ["player"]`, `outcome: "in_progress" | "won" | "lost"`, `summary`).

## Snapshot

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`, `history`, `selected` (0-based board index, or `49` when no peg is selected), `hint`, and `board` (without selection highlighting), plus additive `hints`/`debt`, `attempts`, `level`, `quit` and `notice` fields that are omitted at their default/zero values — so legacy snapshots encode byte-identically and old snapshot strings still restore. `restore` re-deals and replays `history`, validating to reachable-state bounds: history must be canonical jumps that each apply and reproduce `board`, `selected` must be `49` or a peg with a legal jump, a stored `hint` must be exactly the hint that board would sell and be paid for (`hints`/`debt` must agree, at most 5 hints), and `attempts`/`level`/`quit`/`notice` must be in range; otherwise it falls back to `init(0)`.

## Manifest and capabilities

Declared in `app.toml` (`id = "peg-solitaire"`, `name = "Peg Solitaire"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/peg-solitaire"` (`wasm_bundle = "web/peg-solitaire-web.wasm"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & capabilities:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `game/Game.roc:652`

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 44 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/peg-solitaire/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/peg-solitaire/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/peg-solitaire/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/peg-solitaire/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/peg-solitaire/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/peg-solitaire/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/peg-solitaire/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app peg-solitaire
```

The build scripts emit `program/peg-solitaire.wasm`, `web/peg-solitaire-web.wasm`, and `stdio/peg-solitaire-stdio`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, `game/Game.roc:43-53`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, `game/Game.roc:43-53`) targeting the Web Wasm ABI v1 (`web_*`, v1, bundle `web/peg-solitaire-web.wasm`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program`, `game/Game.roc:54-59`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`game/Game.roc`](game/Game.roc) lines 651–652 implement `wants = |_model| "{}"` (no host subscriptions or requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/peg-solitaire"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `text` surface (`line_mode = true`).

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T18:07:50Z` (`origin/main` `82fc60566434`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                           | Verified source / contract alignment                                                                                                                                                                                             |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "peg-solitaire"`, `name = "Peg Solitaire"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`                                                                                      | Matches `records` `app_id = "peg-solitaire"` in [`game/Game.roc`](game/Game.roc) (`L657`, `L682`) and directory `pkgs/id/apps/peg-solitaire/`.                                                                                   |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                           | [`program/main.roc`](program/main.roc) binds `Game.program` (`game/Game.roc:53`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/peg-solitaire.wasm`. |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/peg-solitaire"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/peg-solitaire-web.wasm`.                                |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/peg-solitaire-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) binds `Game.stdio_program` (`game/Game.roc:59`) with standalone [`stdio/build.sh`](stdio/build.sh). `game/Game.roc` contains 44 inline `expect` checks (`L797-1104`).                         |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                 | `wants = \|_model\| "{}"` (`game/Game.roc:651-652`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                     |
