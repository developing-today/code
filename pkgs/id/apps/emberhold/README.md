# Emberhold

Keep three settlers alive in a mountain pass for 24 days. The walls need to stand one section high by the summer quake on day 12, two by the avalanche on day 18, and three by the flood on day 24. The same seed always opens the same valley. The low two bits choose which way its seams run.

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
| reset   | Begin again in the same valley                             | New game                         |

The scout is marked `@` and the hall is `H`. Each miner takes one unit from fresh stone `:`, ore `O` or coal `C`. Digging opens a tunnel `.`. A cache `+` adds eight meals and a steam vent `!` spoils up to five. Cliffs `#` block movement. A blocked step or unaffordable recipe costs nothing.

Each season lasts six days. Each farmer brings home three meals in spring, four in summer, two in autumn and zero in winter. Every other settler mines. Each day the order resolves first, then the farm and hothouse produce, then the crew eats three meals. The granary stores up to 24 leftover meals. Winter also consumes one coal each night. Missing a meal, fuel payment or wall deadline ends the game.

**Opening tip** — Press `x` twice to send all three villagers mining. In valley zero head east three times. The crew can now forge and build the first wall. Put two villagers back on food duty before the next order.

## Portability and replay

The pure Roc program takes one short text command per event, with no timer or platform services. A shared world plays cooperatively as one settlement. Hosts serialize input and any player can give orders, including a reset. The app publishes the settlement balances and a completion result under `records`. Scoring awards a point per completed day, 25 per wall and 100 for surviving the flood.

A versioned save contains the valley, farmer assignment and order per shift, and the current assignment. It occupies at most 52 bytes. Loading replays legal actions and requires an exact re-encoding or falls back to a new game in valley zero. Malformed data cannot invent supplies.

For a repeatable playthrough use seed zero. Send each character separately.

| Through day | Inputs for this stretch | Expected balance                   |
| ----------- | ----------------------- | ---------------------------------- |
| 12          | `xxdddxxfbwxaaaxxsxaa`  | One wall, nine coal, zero meals    |
| 18          | `xxfbfbaw`              | Three walls, seven coal, six meals |
| 24          | `awdwpp`                | Two coal, four meals, score 199    |

## Platforms and build

`app.toml` declares `id = "emberhold"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/emberhold"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`), and `wasm_bundle = "web/emberhold-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 34 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arrows (`^<v>`), plain words (`north`, `forge`, `build`, `wait`, `shift`) and the on-screen button row all work and canonicalise to the tape keys, so saves stay identical. The view shows live score and names tonight's danger (quake/avalanche/flood deadline, starvation, coal). `undo` rewinds one shift; after a verdict `next` sails to the next valley.
