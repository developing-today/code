# Emberhold

Keep three settlers alive in a mountain pass for 24 days. The walls need to stand one section high by the summer quake on day 12, two by the avalanche on day 18, and three by the flood on day 24. The same seed always opens the same valley; the low two bits choose which way its seams run. After a verdict, `next` climbs to the next valley: valleys 4-7 and 8-9 replay the mirrored maps at levels 2 and 3, where each winter night burns 2 or 3 coal instead of 1. `reset` rematches the current valley at the same level.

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
| hint    | Contextual advice for the next deadline                    | Max 3 per game, -15 score each   |
| undo    | Rewind the last shift (hint costs stay paid)               | Free                             |
| help    | Toggle the help text (`?` also works)                      | Free                             |
| next    | After a verdict, climb to the next, harder valley          | New game                         |
| reset   | Begin again in the same valley at the same level           | New game                         |

The scout is marked `@` and the hall is `H`. Each miner takes one unit from fresh stone `:`, ore `O` or coal `C`. Digging opens a tunnel `.`. A cache `+` adds eight meals and a steam vent `!` spoils up to five. Cliffs `#` block movement. A blocked step, unaffordable recipe or unknown order costs no day and explains itself in the notice line under the crew roster; completed shifts report what they gained there too. The view carries a `GOAL:` line, a `DANGER:` warning when tonight would end the game, and a `Buttons: [^] [<] [v] [>] [shift] [forge] [build] [hothouse] [wait] [hint] [undo] [help] [next] [reset]` row whose labels work exactly as typed, bare or bracketed, in any case (`Forge`, `[forge]` and `f` are the same order; arrows `^<v>` and words like `north`/`crew`/`wall` also canonicalise).

Each season lasts six days. Each farmer brings home three meals in spring, four in summer, two in autumn and zero in winter. Every other settler mines. Each day the order resolves first, then the farm and hothouse produce, then the crew eats three meals. The granary stores up to 24 leftover meals. Winter also consumes coal each night (one at level 1, more in harder valleys). Missing a meal, fuel payment or wall deadline ends the game.

**Opening tip** — Farmers feed the crew but only miners stock the walls, so the crew assignment is the real decision each day. Watch the forecast and `DANGER:` lines, and buy a `hint` when a deadline looms and the stores look short.

## Portability and replay

The pure Roc program takes one short text command per event, with no timer or platform services. A shared world plays cooperatively as one settlement. Hosts serialize input and any player can give orders, including a reset. The app publishes the settlement balances and a completion result under `records`. Scoring awards a point per completed day, 25 per wall, 100 for surviving the flood and 50 per valley level above the first, minus 15 per hint bought (never below zero).

A versioned save contains the valley, farmer assignment and order per shift, and the current assignment, plus an additive `!hints` suffix only when hints were bought, so older saves restore unchanged. The base save occupies at most 52 bytes. Loading replays legal actions and requires an exact re-encoding or falls back to a new game in valley zero. Malformed data cannot invent supplies, and undo/restore cannot refund hint costs.

## Platforms and build

`app.toml` declares `id = "emberhold"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/emberhold"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`), and `wasm_bundle = "web/emberhold-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 56 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arrows (`^<v>`), plain words (`north`, `forge`, `build`, `wait`, `shift`), uppercase keys and the on-screen `Buttons:` row all work and canonicalise to the tape keys, so saves stay identical however an order was given. The view shows the goal, live score, a feedback notice for every order (including why a rejected order spent no day), and tonight's danger (quake/avalanche/flood deadline, starvation, coal). `hint` buys capped, score-costed advice; `undo` rewinds one shift; after a verdict `next` climbs to a harder valley and `reset` rematches the current one.
