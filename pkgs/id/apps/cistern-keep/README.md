# Cistern Keep

Feed four districts for twelve nights. The aqueduct runs dry after night eight. A full town needs five units of water per night, and each district needs five units of its own to last through the drought.

## Play

| Key      | Action                                                                                                                                     |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| w a s d  | Select a gate on the two-by-two map                                                                                                        |
| x        | Toggle the selected gate                                                                                                                   |
| z        | Commit the settings and advance one night                                                                                                  |
| hint     | Contextual advice for 5 debt (resting gate, danger, drought math; mid-season only, cap 20 hints)                                           |
| quit     | Forfeit the season, recorded as a loss (grade F)                                                                                           |
| ? / help | Toggle the help line (never hides warnings or the verdict)                                                                                 |
| reset    | Retry this level on a rotated schedule (send twice mid-season; once at night 0 or after the end; a pristine night-0 reset is the identity) |
| next     | After the season ends: a win raises the level, a loss/forfeit eases it, always on a rotated schedule                                       |

The view ends with a verbatim, state-aware button row for the host default-controls deck, text box and Quake terminal — for example `Buttons: [s] [d] [x] [z] [hint] [quit] [help] [reset]` at the top-left district (edge-blocked directions are omitted, as is `[hint]` at the hint cap), and `Buttons: [next] [reset] [help]` once the season ends. Each bracketed token is the exact command that fires right now; typing a bracketed token itself (`[x]`, `[Gate]`) is junk. Typed word commands (`up left down right gate night commit hint quit help reset restart retry next`), standard key names (`arrowup arrowdown arrowleft arrowright space return enter`), phrases (`toggle gate`, `end turn`, `commit night`, `new game`, `play again`), the legacy labels `x gate` / `z next night`, and keys in either case alias the same actions. Junk, empty, bracketed, blocked or inapplicable input (including `undo`, mistimed `next`/`hint`/`quit`, and gate/night presses after the end) is a loud `ERROR:` with zero puzzle-state change — the snapshot is byte-identical and help/an armed reset survive it; only host JSON payloads stay silent. Feedback notes never echo typed input, so a typed bracket label cannot forge a second button row. One stray `reset` cannot wipe a run in progress — the first mid-season reset only arms it and names the night, score and hint debt at stake, any other valid command disarms it, and a second consecutive `reset` restarts this level on a rotated schedule (festival offset, rotation pattern and short/up districts all move, so a restart never replays the identical board once anything is at stake).

Asterisks mark the selected gate, and a `*` after a district name marks tonight's festival (double draw). The view states `GOAL:`, `DANGER:`, `SCORE:` and `GRADE:` lines (level/relief and attempt in the title), names every district in DANGER of going dry tonight, warns about tonight's spill and below-stock tanks before the drought (together, when both apply — the win-relevant warning is never masked by the grade-only one), calls a drought shortfall beyond the basin DOOMED, and reports each resolved night (rain, drawn, spilled) as it happens. The header previews the basin carried into tomorrow; in the drought the report counts stored water against what is still owed. A hint costs 5 debt, deducted from the score; the tab survives reset, quit, a loss and its easing/retry, and restore, and is settled only by a win. A hint stays on screen while you navigate to act on it and clears once a gate toggles, so it never contradicts the board. The season ends in a YOU WIN / YOU LOSE verdict with final score and grade. A **v** lets water through and a **-** shuts it off. The numbers by each district preview tonight's delivery, draw, and resulting level (`+in -draw =after`). Each tilde on the gauge is one stored unit. Gate settings persist until you change them. Move and toggle as often as you like before committing.

At level 1 the game starts with four units in each tank and an empty basin. Winning raises the level (up to level 5): one more district starts a unit short each level, shrinking the spill slack from four units to zero. Losing or forfeiting eases one level; a loss at level 1 earns a relief season instead (one district starts a unit up, grade capped at A), and winning relief returns to level 1. Each night resolves in this order.

1. Rain adds eight units on odd nights and four on even nights through night eight. No rain falls after that.
2. The distributor passes up to six units. Divide that amount equally among open gates, rounding down. Each tank holds nine units. Water that cannot fit or divide evenly stays in the basin.
3. The basin can carry two units into tomorrow. The rest spills.
4. Each district draws one unit. The district hosting the festival draws two instead. The festival rotates through all four districts every four nights, starting at the Port in seed zero; the seed shifts its starting point, and later attempts rotate the pattern itself. The first missed payment ends the game. An empty tank is safe if it covered tonight's draw.

**Opening tip** — On the first night, compare opening all four gates with opening three. Four gates carry one unit each; three carry two each and leave exactly two in the basin for the next light rain. Beyond that, the board itself is the guide: the view previews tonight's delivery, draw and resulting level per district, names districts in danger, and warns about spill and drought stock. Exact resting-gate and drought-routing advice is what the paid `hint` sells.

## Scoring and grades

Each resolved night earns ten points. Surviving earns another 100 plus one per remaining stored unit, minus hint debt (floored at zero). The season maximum is 224 at level 1, one less per higher level (220 at level 5) and 225 on relief; the net score is the maximum minus spill minus hint debt. Grades are by that deficit: S flawless, A one unit spilled (or a flawless relief season, capped), B two to four spilled, C one hint, D two hints, E four or more hints in a win, and F for going dry or forfeiting. Every band is reachable.

## Host contract

The pure Roc program takes one order at a time and uses no timers. All players in a shared world operate the same gate panel. Hosts serialize their inputs. Records include water balances, the gate mask, the first district to go dry, level/relief/attempt, hints/debt/grade and a completion result for the keeper. Outcomes are `in_progress`, `dry`, `survived` and `forfeit`.

A legacy C1 save contains the festival offset, cursor, two decimal digits per night's gate mask and the pending mask, and is still emitted whenever the season is legacy-representable (level/relief/attempt/hints zero, not forfeited), so legacy saves restore and re-encode byte-identically. New state uses an additive C2 save: offset, cursor, level, relief, attempt (two digits), hints (two digits; debt is 5 per hint), forfeit flag, then the same journal and pending mask. Set bits 1, 2, 4 and 8 open the Mill, Port, Hall and Farm respectively. Saves are at most 37 ASCII bytes. Restore bounds-checks every C2 field (shift/cursor/level/relief/hints/forfeit ranges, level and relief never combined) before any arithmetic, replays the committed settings, and checks for an exact re-encoding, so forged saves (bad header, offset, cursor, level, hints, mask, forfeit after a terminal journal, or trailing nights after the season ended) fall back to seed zero. Help visibility, hint/error/feedback notes, and an armed reset are transient and never enter the save; a restored game starts disarmed with the last night's summary (or the forfeit note) rebuilt by replay.

## Platforms and manifest

Declared in [`app.toml`](app.toml) (`id = "cistern-keep"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "puzzle"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/cistern-keep"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/cistern-keep-web.wasm"`), `roc-stdio` (`stdio/main.roc`), plus gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`; in `game/Game.roc`, `wants` returns `{}` and 46 inline `expect` checks verify rules and replay

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/cistern-keep/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cistern-keep/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/cistern-keep/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/stdio/build.sh
```

## Host ABI & Platform Contracts

This app implements the canonical host ABI contracts documented in
[`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
[`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md),
[`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and
[`roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig):

- **Entrypoint bindings:** `program/main.roc` wires `Game.program` (`game/Game.roc:49-59`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) for `roc-world`, `web/main.roc` wires `Game.program` (`game/Game.roc:49-59`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) for `roc-web-wasm` (`web/cistern-keep-web.wasm`), and `stdio/main.roc` wires `Inspect.stdio(Game.program)` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) for `roc-stdio`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest contract (`app.toml`):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, and `app.toml:22-23` (`purity = "pure"`, `permissions = []`).
- **Capability subscription (`wants`):** `game/Game.roc:510-511` defines `wants = |_m| "{}"`, requesting no host capabilities under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and matching `app.toml:22-23` (46 inline `expect` checks in `game/Game.roc`).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `cistern-keep` Roc Plaza strategy app (`pkgs/id/apps/cistern-keep`, manifest tracked by [`roc_app_census.py`](../../scripts/roc_app_census.py)) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (patch-series handoff follows the [Patch-Series Exchange Contract (`r3`)](../../../../doc/living/patch-series-exchange.md#the-published-folder-layout-and-lifecycle)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (1,061 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh` -> `../../../scripts/build-midway.sh`) at base commit `c2e4bce883b8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "cistern-keep"`, `name = "Cistern Keep"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "puzzle"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cistern-keep"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/cistern-keep-web.wasm"`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_m| "{}"` (`game/Game.roc:510-511`), with `Game.program` (`49-59`), `Inspect.stdio(Game.program)` in `stdio/main.roc`, `layout` (`507-508`), `records` (`513-517`, emitting `"app_id":"cistern-keep"`), `snapshot` (`534`), `restore` (`557`), and `46` inline `expect` checks (`624-1052`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app cistern-keep` alongside the `roc check` and `roc test` commands above.
