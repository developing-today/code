# Cistern Keep

Feed four districts for twelve nights. The aqueduct runs dry after night eight. A full town needs five units of water per night, and each district needs five units of its own to last through the drought.

## Play

| Key     | Action                                    |
| ------- | ----------------------------------------- |
| w a s d | Select a gate on the two-by-two map       |
| x       | Toggle the selected gate                  |
| z       | Commit the settings and advance one night |
| hint    | Contextual advice (resting gate, danger, drought math) |
| ? / help | Toggle the help line (never hides warnings or the verdict) |
| reset   | Restart with the same festival schedule (send twice mid-season; once at night 0 or after the end) |
| ^ < v > | Button select (same as w a s d); gate = x, night = z |
| next    | After surviving or going dry, new festival schedule |

The view declares a button row for the host default-controls deck — `[^] [<] [v] [>] [Gate] [Night] [Hint] [Help] [Reset]` while playing, `[next] [Reset] [Hint] [Help]` once the season ends. Each label lowercased is a command the text box and terminal accept too; word commands (`up left down right gate night commit hint help reset restart retry next`), standard key names (`arrowup arrowdown arrowleft arrowright space return enter`), phrases (`toggle gate`, `end turn`, `commit night`, `new game`, `play again`), the legacy labels `x gate` / `z next night`, and keys in either case all alias the same actions. Square brackets appear nowhere else in the view — feedback notes never echo typed input, so a typed bracket label cannot forge a second button row. Nothing is silently dead: a move off the panel edge, an unknown word, `undo`, `quit`, and gate/night presses after the season ends all answer with an explanatory note and change no puzzle state (empty submits and host JSON payloads stay silent). There is no undo and no quit command; gates retoggle freely before a night is committed, and the snapshot saves the season as it stands. One stray `reset` cannot wipe a run in progress — the first mid-season reset only arms it and names the night and score at stake, any other command disarms it, and a second consecutive `reset` restarts.

Asterisks mark the selected gate, and a `*` after a district name marks tonight's festival (double draw). The view states the goal, names every district in DANGER of going dry tonight, warns about tonight's spill and below-stock tanks before the drought (together, when both apply — the win-relevant warning is never masked by the grade-only one), calls a drought shortfall beyond the basin DOOMED, and reports each resolved night (rain, drawn, spilled) as it happens. The header previews the basin carried into tomorrow and the grade pace set by spill so far; in the drought the report counts stored water against what is still owed. A hint stays on screen while you navigate to act on it and clears once a gate toggles, so it never contradicts the board. The season ends in a YOU WIN / YOU LOSE verdict with final score and grade. A **v** lets water through and a **-** shuts it off. The numbers by each district preview tonight's delivery, draw, and resulting level (`+in -draw =after`). Each tilde on the gauge is one stored unit. Gate settings persist until you change them. Move and toggle as often as you like before committing.

The game starts with four units in each tank and an empty basin. Each night resolves in this order.

1. Rain adds eight units on odd nights and four on even nights through night eight. No rain falls after that.
2. The distributor passes up to six units. Divide that amount equally among open gates, rounding down. Each tank holds nine units. Water that cannot fit or divide evenly stays in the basin.
3. The basin can carry two units into tomorrow. The rest spills.
4. Each district draws one unit. The district hosting the festival draws two instead. The festival moves clockwise, starting at the Port in seed zero. The seed shifts its starting point by up to three districts. The first missed payment ends the game. An empty tank is safe if it covered tonight's draw.

**Opening tip** — On the first night, compare opening all four gates with opening three. Four gates carry one unit each. Three carry two each and leave exactly two in the basin for the next light rain. All four seed offsets are winnable with zero spill by the same resting rotation (the inline expects play each one to completion); the seed only moves where the festival starts — Port, Farm, Hall, or Mill. In the drought, `hint` does the remaining-draws math per district: a single short district takes the whole basin through its gate alone, two districts short one each split it through both gates, and a shortfall larger than the basin is called lost rather than advised around.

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

A C1 save contains the festival offset, cursor, two decimal digits per night's gate mask and the pending mask. Set bits 1, 2, 4 and 8 open the Mill, Port, Hall and Farm respectively. Saves are at most 30 ASCII bytes. Restore replays the committed settings and checks for an exact re-encoding, so legacy C1 saves restore exactly as before and forged saves (bad header, offset, cursor, mask, or trailing nights after the season ended) fall back to seed zero. Help visibility, hint/refusal/feedback notes, and an armed reset are transient and never enter the save; a restored game starts disarmed with the last night's summary rebuilt by replay.

## Platforms and manifest

Declared in `app.toml` (`id = "cistern-keep"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/cistern-keep"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/cistern-keep-web.wasm"`), `roc-stdio` (`stdio/main.roc`), plus gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`; in `game/Game.roc`, `wants` returns `{"v":1,"subscribe":[],"requests":[]}` and 38 inline `expect` checks verify rules and replay

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cistern-keep/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cistern-keep/stdio/build.sh
```
