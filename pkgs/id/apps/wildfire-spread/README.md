# Wildfire Spread

A seeded forest fire, a wind, and a budget of firebreaks. Save the
target share of the burnable land by the time the fire is out; the
view's GOAL line states the target and warns DANGER as saved squares
near it.

Every square has a fuel (rock `o`, grass `,`, brush `"` or forest
`T`), a moisture level and an ignition threshold, all drawn from the
seed (modulo 90). Each tick, an unburnt square takes heat from every
burning neighbour: 30 from grass, 40 from brush and 50 from forest,
plus 20 for each point of wind strength when the fire runs with the
wind, or minus 15 when it runs into it. Heat never fades. A square
catches once its heat passes 20 plus its threshold plus 15 for each
point of moisture, and then burns for 2, 3 or 4 ticks by fuel. Fire
shows as `*` and ash as `.`.

A firebreak (`=`) is a cleared square that never burns. Crews won't
clear a square within two squares of the flames, and breaks can be
taken back only before the first tick.

## Play

Buttons and typed commands drive the same game. Input is
canonicalised whole: case, spaces and brackets are ignored, so
`[Break]`, `BREAK` and `break` are one command, while an unknown
word such as `nextplease` is rejected whole with a notice and never
decomposes into letters. Rejected inputs (edge of the forest, too
close to the flames, rock, out of breaks, wrong stage) each show a
specific notice.

`Buttons: [Up] [Left] [Down] [Right] [Break] [Step] [Burn] [Hint]
[Level] [Next] [Reset]`

- `w`/`a`/`s`/`d`, `up`/`left`/`down`/`right`: move the cursor
  (`>`). `v` is the level key, never down.
- `x` / `break`: clear a firebreak, or take one back before tick 1.
- `n` / `step`: step one tick. `g` / `burn`: let the fire burn out.
- `h` / `hint`: park the cursor on the legal break square nearest
  the flames. Costs 50 points, at most three hints per forest.
- `v` / `level`: before the first tick, cycle the level (Normal
  default, then Hard, then Easy), keeping the seed. Easy is 12 by 8
  with one fire, 8 breaks and a 40% target; Normal 16 by 10 with
  two fires, 12 breaks and 30%; Hard 20 by 12 with three fires, 16
  breaks and 25%.
- `help` / `?`: a one-line strategy tip.
- `next`: after a win or a loss, deal the next seed at the same
  level. `reset`: retry the current seed at the current level.
- `records` (`roc-stdio` host): display the JSON records payload
  instead of the board view.

Score is live: 10 per saved square minus 5 per burnt one, less 50
per hint. Winning adds 1000 plus 25 per unspent break and earns a
grade (S/A/B/C by saved squares against the target; F on a loss).

Saves use the `WF1<seed+10><difficulty><path>` format holding the
seed (`0..89`), level (`1..3`), and up to 600 tape characters:
every accepted command plus a one-character token for each rejected
input, so `restore` replays the board and the notice exactly and
falls back to `init(0)` on invalid input. Legacy saves replay
unchanged.

## Manifest & Runtime

Declared in `app.toml` (`id = "wildfire-spread"`,
`version = "0.1.0"`, `[program] kind = "roc-world"`,
`source = "program/"`):

- **Route:** `/wildfire-spread` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`,
  `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`,
  `line_mode = true`, `wasm_bundle = "web/wildfire-spread-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
  (`wants` emits `{"v":1,"subscribe":[],"requests":[]}` in
  `game/Game.roc`; 33 inline `expect` checks)

## Test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wildfire-spread/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/stdio/build.sh
```

Third pass (lane WY): button labels are exact commands (`[Down]`
moves down; capitalised `[Break]`/`[Reset]` work), unknown words
are rejected whole with feedback for every invalid move, hints cost
50 points and cap at three per forest, Level works any time before
tick 1, and the view carries GOAL/DANGER lines.
