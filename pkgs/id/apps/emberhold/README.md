# Emberhold

Keep three settlers alive in a mountain pass for 24 days. The walls need to stand one section high by the summer quake on day 12, two by the avalanche on day 18, and three by the flood on day 24. The same seed always opens the same valley; the low two bits choose which way its seams run. After a win, `next` climbs to the next valley: valleys 4-7 and 8-9 replay the mirrored maps at levels 2 and 3, where each winter night burns 2 or 3 coal instead of 1. After a loss, `next` retries the same valley — losing never climbs or banks level score. `reset` rematches the current valley at the same level; restarts after real progress charge escalating score debt (5, 10, 15...) and bought hints stay bought, so no restart wipes penalties or replays a revealed valley for free.

## Play

Use one key per order. The scout starts at the hall. Each step digs the destination automatically. A tunnel yields nothing on return visits. Builders and smiths can work while the scout is away.

| Key     | Order                                                      | Cost                             |
| ------- | ---------------------------------------------------------- | -------------------------------- |
| w a s d | Step north, west, south or east                            | One day                          |
| x       | Cycle between zero, one and two farmers                    | Free                             |
| f       | Forge a bar                                                | One day, two ore and one coal    |
| b       | Build a wall section                                       | One day, one bar and three stone |
| h       | Build the hothouse, adding two meals each day from then on | One day, three stone and one ore |
| p       | Pass a day to harvest                                      | One day                          |
| hint    | Contextual advice for the next deadline                    | Max 3, debt 10 then 20 then 40   |
| undo    | Rewind the last shift (hint costs stay paid)               | -5 score debt per shift          |
| help    | Toggle the help text (`?` also works)                      | Free                             |
| next    | Win: climb to the next valley. Loss: retry this valley     | New game / restart debt          |
| reset   | Begin again in the same valley at the same level           | New game                         |

The scout is marked `@` and the hall is `H`. Each miner takes one unit from fresh stone `:`, ore `O` or coal `C`. Digging opens a tunnel `.`. A cache `+` adds eight meals and a steam vent `!` spoils up to five. Cliffs `#` block movement. A blocked step, unaffordable recipe or unknown order costs no day and explains itself in the notice line under the crew roster; completed shifts report what they gained there too. The view carries a `GOAL:` line, a `DANGER:` line every day (naming tonight's threat, or that there is none), live score/grade/debt, and a state-aware `Buttons:` row — e.g. `Buttons: [^] [<] [v] [>] [shift] [wait] [hint] [help]` at the start, `Buttons: [undo] [next] [reset]` after a verdict. Only orders that can succeed right now are shown (blocked steps, unaffordable recipes, spent hints and mid-game `next` are hidden), and every label works exactly as typed, bare or bracketed, in any case (`Forge`, `[forge]` and `f` are the same order; arrows `^<v>` and words like `north`/`crew`/`wall` also canonicalise). Junk or multi-word input is a loud `ERROR:` and changes nothing but the notice line.

Each season lasts six days. Each farmer brings home three meals in spring, four in summer, two in autumn and zero in winter. Every other settler mines. Each day the order resolves first, then the farm and hothouse produce, then the crew eats three meals. The granary stores up to 24 leftover meals. Winter also consumes coal each night (one at level 1, more in harder valleys). Missing a meal, fuel payment or wall deadline ends the game.

**Opening tip** — Farmers feed the crew but only miners stock the walls, so the crew assignment is the real decision each day. Watch the forecast and `DANGER:` lines, and buy a `hint` when a deadline looms and the stores look short.

## Portability and replay

The pure Roc program takes one short text command per event, with no timer or platform services. A shared world plays cooperatively as one settlement. Hosts serialize input and any player can give orders, including a reset. The app publishes the settlement balances and a completion result under `records`. Scoring awards a point per completed day, 25 per wall, and 100 plus 50 per valley level above the first for surviving the flood (paid on the win, never banked by arriving), minus all debt — hints 10/20/40, undos 5 each, restarts 5/10/15... (never below zero). The S–F grade is judged against the clean-win par; a loss is capped at E (late) and usually F.

A versioned save contains the valley, farmer assignment and order per shift, and the current assignment, plus a suffix only when penalties exist: the legacy `!hints` form when debt is exactly the hint prices (older saves restore and re-encode unchanged), otherwise an extended fixed-width `!h` + 3-digit debt + 2-digit restarts form. The base save occupies at most 52 bytes. Loading replays legal actions and requires an exact re-encoding or falls back to a new game in valley zero. Malformed data cannot invent supplies, underpaid hint debt is rejected, and undo/reset/restore cannot refund penalties.

## Platforms and build

`app.toml` declares `id = "emberhold"`, `name = "Emberhold"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/emberhold"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:583-584` returns `wants = |_m| "{}"`), and `wasm_bundle = "web/emberhold-web.wasm"`.

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/emberhold/game/main.roc  # 65 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/emberhold/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/emberhold/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/emberhold/stdio/build.sh
```

Arrows (`^<v>`), plain words (`north`, `forge`, `build`, `wait`, `shift`), uppercase keys and the on-screen `Buttons:` row all work and canonicalise to the tape keys, so saves stay identical however an order was given. The view shows the goal, live score, a feedback notice for every order (including why a rejected order spent no day), and tonight's danger (quake/avalanche/flood deadline, starvation, coal). `hint` buys capped, escalating-debt advice; `undo` rewinds one shift for 5 debt; a win lets `next` climb to a harder valley, a loss makes it retry this one, and `reset` rematches the current valley at a restart-debt charge.

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Wasm32 Plaza world host (`program/main.roc` -> `Game.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`program/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`, compiling `--target=wasm32` to `program/emberhold.wasm` for `roc-world` and adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `Game.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/emberhold-web.wasm` for route `/emberhold` (`[interfaces.web] mode = "adapter"`).
- **Native stdio host (`stdio/main.roc` -> `Inspect.stdio(Game.program)`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md); `stdio/build.sh` compiles `--target=x64musl` to `stdio/emberhold-stdio`).
- **Capabilities & `wants`:** `game/Game.roc:583-584` returns `wants = |_m| "{}"` (per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `app.toml` (`purity = "pure"`, `permissions = []`, `default_surface = "text"`, `line_mode = true`; `Game.program` at `game/Game.roc:40`, 65 inline `expect` checks).

## Manifest Drift Audit

- **Audit Anchor:** `767c6aae9474` (`origin/main`)
- **Manifest (`app.toml`):** `id = "emberhold"`, `name = "Emberhold"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres` = [`roguelike`, `adventure`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/emberhold"`), `[platforms]` (all 8 standard targets, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/emberhold-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `game/Game.roc` (886 lines) exports `program` (`L50`), declares `wants = |_m| "{}"` (`L583-584`), and defines 65 inline `expect` assertions (`L703-886`). Entrypoints `program/main.roc:L10` (`Game.program`), `web/main.roc:L10` (`Game.program`), and `stdio/main.roc:L12` (`Inspect.stdio(Game.program)`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
