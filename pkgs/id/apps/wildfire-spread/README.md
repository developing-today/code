# Wildfire Spread

A seeded forest fire, a wind, and a budget of firebreaks. Save the target share of the burnable land by the time the fire is out.

Every square has a fuel (rock `o`, grass `,`, brush `"` or forest `T`), a moisture level and an ignition threshold, all drawn from the seed. Each tick, an unburnt square takes heat from every burning neighbour: 30 from grass, 40 from brush and 50 from forest, plus 20 for each point of wind strength when the fire runs with the wind, or minus 15 when it runs into it. Heat never fades. A square catches once its heat passes 20 plus its threshold plus 15 for each point of moisture, and then burns for 2, 3 or 4 ticks by fuel. Fire shows as `*` and ash as `.`.

A firebreak (`=`) is a cleared square that never burns. Crews won't clear a square within two squares of the flames, and breaks can be taken back only before the first tick.

## Play

- `W` `A` `S` `D`: move the cursor (`>`).
- `X`: clear a firebreak, or take one back before the first tick.
- `N`: step one tick. `G`: let the fire burn out.
- `V`: before any other key, change the level. Easy is 12 by 8 with one fire, 8 breaks and a 40% target, Normal 16 by 10 with two fires, 12 breaks and 30%, and Hard 20 by 12 with three fires, 16 breaks and 25%.

Every saved square scores 10, and meeting the target adds 1000. Saves hold the seed, the level and every accepted key, at most 600, and restore replays them.

## Test

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]` with
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/wildfire-spread-web.wasm"`,
`purity = "pure"`, and `permissions = []`.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wildfire-spread/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/stdio/build.sh
```
