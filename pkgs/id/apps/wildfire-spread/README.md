# Wildfire Spread

A seeded forest fire, a wind, and a budget of firebreaks. Save the target share of the burnable land by the time the fire is out.

Every square has a fuel (rock `o`, grass `,`, brush `"` or forest `T`), a moisture level and an ignition threshold, all drawn from the seed (modulo 90). Each tick, an unburnt square takes heat from every burning neighbour: 30 from grass, 40 from brush and 50 from forest, plus 20 for each point of wind strength when the fire runs with the wind, or minus 15 when it runs into it. Heat never fades. A square catches once its heat passes 20 plus its threshold plus 15 for each point of moisture, and then burns for 2, 3 or 4 ticks by fuel. Fire shows as `*` and ash as `.`.

A firebreak (`=`) is a cleared square that never burns. Crews won't clear a square within two squares of the flames, and breaks can be taken back only before the first tick.

## Play

`Game.update` matches lowercase single-letter commands and `reset`:

- `w` `a` `s` `d`: move the cursor (`>`).
- `x`: clear a firebreak, or take one back before the first tick.
- `n`: step one tick. `g`: let the fire burn out.
- `v`: before any other accepted key, cycle the level (`Normal` default → `Hard` → `Easy`). Easy is 12 by 8 with one fire, 8 breaks and a 40% target, Normal 16 by 10 with two fires, 12 breaks and 30%, and Hard 20 by 12 with three fires, 16 breaks and 25%.
- `reset`: restart the current seed at Normal difficulty (works during play or after `won`/`lost`).
- `records` (`roc-stdio` host): display the JSON records payload instead of the board view.

While `in_progress`, score is `0`. Once the fire is out, every saved square scores 10, and meeting the target (`won`) adds 1000. Saves use the `WF1<seed+10><difficulty><path>` format holding the seed (`0..89`), level (`1..3`), and up to 600 accepted key bytes; `restore` replays them and falls back to `init(0)` on invalid input.

## Manifest & Runtime

Declared in `app.toml` (`id = "wildfire-spread"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`):

- **Route:** `/wildfire-spread` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/wildfire-spread-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{"v":1,"subscribe":[],"requests":[]}` in `game/Game.roc`; 18 inline `expect` checks)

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

Buttons/arrows steer like WASD (`[^][<][v][>] [X break] [N step] [G burn] [Reset]`). Score is live (10/saved − 5/burnt); a win adds 1000 + 25 per unspent break. `reset` keeps the difficulty; `next` after a win deals a new forest.

Second pass (lane UB): word/button aliases (`break/step/burn/level/hint`)
drive like X/N/G/V; `hint` parks the cursor on the legal break square
nearest the flames; `next` deals a new forest after a loss as well as a
win; win/lose notices carry a grade and a DANGER warning fires when saved
squares near the target.
