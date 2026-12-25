# Epidemic Grid

An SIR outbreak sandbox. Every square of the grid holds one person, who is susceptible (`o`), infected (`*`) or recovered (`.`). Set three knobs, place patient zero, and watch the outbreak run.

Each tick, in fixed square order:

1. **Mobility:** each person has a mobility chance to swap places with a random neighbour.
2. **Spread:** a susceptible person with k infected neighbours catches it with chance k times the transmission, capped at certain.
3. **Recovery:** an infected person recovers after the recovery number of ticks and stays immune.

Every draw comes from one Park-Miller stream on the seed, so the same seed, knobs and patient zero always give the same outbreak. The chart under the grid stacks the compartments over time: infected `#` from the bottom, recovered `.` from the top, and susceptible left blank. Past 32 ticks each column covers a group of ticks.

## Play

- `W` `A` `S` `D`: move the cursor (`>`). `X`: make the person under it patient zero, or take that back.
- `T`: transmission 0% to 90% per infected neighbour. `R`: recovery 1 to 9 ticks. `M`: mobility 0% to 90%. Each key steps its knob and wraps round.
- `N`: step one tick. `G`: run until nobody is infected.
- `V`: before any other key, change the size. Small is 12 by 8, Medium 16 by 10 and Large 20 by 12.

The knobs and patient zero are fixed once the first tick runs. When the outbreak ends, everyone it never reached scores 10. Saves hold the seed, the size and every accepted key, at most 600, and restore replays them.

## Test

`game/Game.roc` contains 18 inline `expect` checks:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/epidemic-grid/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/epidemic-grid/stdio/build.sh
```

## Manifest metadata

`app.toml` registers `id = "epidemic-grid"` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`) and declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/epidemic-grid` (`mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `{"v":1,"subscribe":[],"requests":[]}` from `wants`), and `wasm_bundle = "web/epidemic-grid-web.wasm"`.

Lane SF: goal (keep 3/4 of the town untouched) with S/A/B/C grade, DANGER warning when over a quarter are sick, setup `undo`, `next` after the outbreak deals seed+1 at the same size, arrow/place/step/run word aliases, `[Up] [Left] [Down] [Right] [Place] [Step] [Run] [Undo] [Next] [Reset]` button row.
