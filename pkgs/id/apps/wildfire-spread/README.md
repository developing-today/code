# Wildfire Spread

A seeded forest fire, a wind, and a budget of firebreaks. Save the
target share of the burnable land by the time the fire is out; the
view always carries GOAL and DANGER lines (target, margin, wind).

Every square has a fuel (rock `o`, grass `,`, brush `"` or forest
`T`), a moisture level and an ignition threshold, all drawn from the
seed (modulo 9000). Each tick, an unburnt square takes heat from every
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
`[Break]`, `BREAK` and `break` are one command, while an unknown or
extra-word input such as `nextplease` or `break now` is rejected
whole with a loud `ERROR:` notice, no gameplay change, and never
decomposes into letters. Rejected inputs (edge of the forest, too
close to the flames, rock, out of breaks, wrong stage, empty input)
each show a specific notice.

The `Buttons:` row is state-aware and verbatim: every label is an
exact command, and only legal/useful actions are listed — no `Next`
mid-forest, no `Level` after tick 1, no moves into the edge, no
`Break`/`Hint` that would fail, and a finished forest offers only
`[Next] [Reset] [Help]`. A button-only player can win (move,
`[Break]`, `[Burn]`, `[Next]`) and lose (`[Burn]`, `[Next]`). At the
start of a Normal forest it reads:

`Buttons: [Up] [Left] [Down] [Right] [Break] [Step] [Burn] [Hint]
[Level] [Help]`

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
- `next`: after a win, escalate one level (capped at Hard) with a
  jumped seed; after a loss, ease one level (floored at Easy).
  `reset`: retry the current seed at the current level. Resetting
  after the fire has ticked, a break was placed or a hint was taken
  charges crew debt (75 plus 50 per hint) that survives Reset, Level
  and Next and is deducted from the score, so scouting a forest (or
  hinting) and replaying it clean is never free; a pristine reset
  before anything is spent is free.
- `records` (`roc-stdio` host): display the JSON records payload
  instead of the board view.

Score is live: 10 per saved square minus 5 per burnt one, less 50
per hint and any crew debt. Winning adds 500 per difficulty level
(so farming Easy cannot match Hard) plus 25 per unspent break and
earns a grade: S/A/B/C at 150%/125%/110%/100% of the target, with
75+ penalty capping the grade at B and 150+ at C. Losses grade
D/E/F by how close they came (75%/50% of target).

Legacy saves keep the `WF1<seed+10><difficulty><path>` format
(seed `0..89`, no debt) and replay unchanged. Other states use
`WF2:<seed>:<difficulty>:<debt>:<path>` (seed `0..8999`, debt capped
at 600). The path holds up to 600 tape characters: every accepted
command plus a one-character token for each rejected input, so
`restore` replays the board and the notice exactly. Restore only
accepts canonical, in-bounds strings whose replay re-snapshots to
itself, and falls back to `init(0)` otherwise. A tape stuffed with
rejection tokens can still Step/Burn — the tokens trim away — so
junk input cannot lock a forest.

## Manifest & Runtime

Declared in `app.toml` (`id = "wildfire-spread"`,
`name = "Wildfire Spread"`, `version = "0.1.0"`,
`primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`,
`[program] kind = "roc-world"`, `source = "program/"`):

- **Route:** `/wildfire-spread` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`,
  `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`,
  `line_mode = true`, `wasm_bundle = "web/wildfire-spread-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
  (`wants = |_m| "{}"` at `game/Game.roc:460-461`; 41 inline `expect` checks; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Host ABI & platform contracts:**
  - `program/main.roc`: binds `Game.program` against [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  - `web/main.roc`: binds `Game.program` against [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  - `stdio/main.roc`: binds `Inspect.stdio(Game.program)` via `id-midway-kit` against [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)

## Test

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/wildfire-spread/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/wildfire-spread/game/main.roc
python3 pkgs/id/scripts/roc_app_census.py --check --app wildfire-spread
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wildfire-spread/stdio/build.sh
```

Third pass (lane WY): button labels are exact commands (`[Down]`
moves down; capitalised `[Break]`/`[Reset]` work), unknown words
are rejected whole with feedback for every invalid move, hints cost
50 points and cap at three per forest, Level works any time before
tick 1, and the view carries GOAL/DANGER lines.

Arcade-quarter second pass (lane ZN): state-aware verbatim Buttons
row (button-only win and lose paths), always-on GOAL/DANGER, crew
debt surviving Reset/Level/Next (scout/hint farming is charged),
win escalates and loss eases a level, difficulty-scaled win bonus,
reachable S–F grades with penalty caps, loud ERROR on junk/extra-
word/empty input with no gameplay change, junk-stuffed tapes can
still Step/Burn, seeds widened to 9000 with a canonical bounded
`WF2` snapshot format while legacy `WF1` saves replay unchanged.
