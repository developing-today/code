# Cistern Keep

Feed four districts for twelve nights. The aqueduct runs dry after night eight. A full town needs five units of water per night, and each district needs five units of its own to last through the drought.

## Play

| Key     | Action                                    |
| ------- | ----------------------------------------- |
| w a s d | Select a gate on the two-by-two map       |
| x       | Toggle the selected gate                  |
| z       | Commit the settings and advance one night |
| hint    | Contextual advice (resting gate, danger, drought math) |
| reset   | Restart with the same festival schedule   |
| ^ < v > | Button select (same as w a s d); gate = x, night = z |
| next    | After surviving or going dry, new festival schedule |

The view declares a button row for the host default-controls deck — `[^] [<] [v] [>] [Gate] [Night] [Hint] [Help] [Reset]` while playing, `[next] [Reset] [Hint] [Help]` once the season ends. Each label lowercased is a command the text box and terminal accept too; word commands (`up left down right gate night commit hint help reset restart retry next`), the legacy labels `x gate` / `z next night`, and keys in either case all alias the same actions. Square brackets appear nowhere else in the view.

Asterisks mark the selected gate, and a `*` after a district name marks tonight's festival (double draw). The view states the goal, names every district in DANGER of going dry tonight, warns about tonight's spill and below-stock tanks before the drought, and reports each resolved night (rain, drawn, spilled) as it happens. The season ends in a YOU WIN / YOU LOSE verdict with final score and grade. A **v** lets water through and a **-** shuts it off. The numbers by each district preview the delivery and the draw for the upcoming night. Each tilde on the gauge is one stored unit. Gate settings persist until you change them. Move and toggle as often as you like before committing.

The game starts with four units in each tank and an empty basin. Each night resolves in this order.

1. Rain adds eight units on odd nights and four on even nights through night eight. No rain falls after that.
2. The distributor passes up to six units. Divide that amount equally among open gates, rounding down. Each tank holds nine units. Water that cannot fit or divide evenly stays in the basin.
3. The basin can carry two units into tomorrow. The rest spills.
4. Each district draws one unit. The district hosting the festival draws two instead. The festival moves clockwise, starting at the Port in seed zero. The seed shifts its starting point by up to three districts. The first missed payment ends the game. An empty tank is safe if it covered tonight's draw.

**Opening tip** — On the first night, compare opening all four gates with opening three. Four gates carry one unit each. Three carry two each and leave exactly two in the basin for the next light rain.

## Replay and scoring

Send each character separately for this seed-zero route. The resting gate moves clockwise ahead of the festival. Balances are in map order, Mill, Port, Hall, Farm.

| Nights | Keys               | Stored at the end | Basin |
| ------ | ------------------ | ----------------- | ----- |
| 1      | `dxsxaxwz`         | 3, 4, 5, 5        | 2     |
| 2–4    | `xdxzxsxzxaxz`     | 5, 5, 5, 5        | 0     |
| 5–8    | `xwxzxdxzxsxzxaxz` | 6, 6, 6, 6        | 0     |
| 9–12   | `zzzz`             | 1, 1, 1, 1        | 0     |

Each resolved night earns ten points. Surviving earns another 100 plus one per remaining unit. A surviving town drew 60 of the 64 units that ever exist, so the final score is 224 minus total spill: 224 is a perfect zero-spill keep (grade S; A/B/C/D for one to three-plus units spilled, F for going dry). This route earns 224 points. The water ledger balances the initial 16 plus 48 from rain against 60 drawn, zero spilled and four remaining.

## Host contract

The pure Roc program takes one order at a time and uses no timers. All players in a shared world operate the same gate panel. Hosts serialize their inputs. Records include water balances, the gate mask, the first district to go dry and a completion result for the keeper. Outcomes are `in_progress`, `dry` and `survived`.

A C1 save contains the festival offset, cursor, two decimal digits per night's gate mask and the pending mask. Set bits 1, 2, 4 and 8 open the Mill, Port, Hall and Farm respectively. Saves are at most 30 ASCII bytes. Restore replays the committed settings and checks for an exact re-encoding. Bad saves fall back to seed zero.

## Platforms and manifest

Declared in `app.toml` (`id = "cistern-keep"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/cistern-keep"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/cistern-keep-web.wasm"`), `roc-stdio` (`stdio/main.roc`), plus gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`; in `game/Game.roc`, `wants` returns `{"v":1,"subscribe":[],"requests":[]}` and 30 inline `expect` checks verify rules and replay

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cistern-keep/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/stdio/build.sh
```
