# Street Brawler

A classic arcade / 16-bit side-scrolling beat-'em-up and arena fighter on a pure,
deterministic **3-lane x 14-column** 2.5D grid. Chain hit-cancel combos, read
enemy telegraphs, parry for counter windows, bowl trailing foes with knockback,
equip durable street weapons via `id-rpg-core` (`Inventory`), duel multi-phase
bosses (`Combat` + `Health`), and track KO ghosts and simultaneous multi-attempt
replays via `id-roguelike` (`RunHistory`) and `id-replay-overlay` (`Overlay`).

## Controls

| Command                                 | Action                                                                                                                                                                         |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `w` / `up`, `s` / `down`                | Shift depth lane (`L0` back, `L1` mid, `L2` front)                                                                                                                             |
| `a` / `left`, `d` / `right`             | Move horizontally and face direction                                                                                                                                           |
| `j` / `jab`                             | Light jab (range 1, builds combo & meter, cancels into `j -> j -> k -> u`)                                                                                                     |
| `k` / `heavy`                           | Heavy hook (range 2, breaks `[ ]` guard, knockback bowling)                                                                                                                    |
| `u` / `special`                         | Special / uppercut (meter cost, launches, AoE for Brutus)                                                                                                                      |
| `b` / `block` / `parry`                 | Guard + 1-tick parry window (negates hit, stuns foe, opens counter!)                                                                                                           |
| `r` / `roll` / `dodge`                  | Dodge roll (12 STM, up to 2 cols, 1 invulnerability frame)                                                                                                                     |
| `t` / `throw` / `grapple`               | Throw (range 1, ignores guard, 3-col knockback bowling)                                                                                                                        |
| `e` / `pickup` / `gear`                 | Equip weapon on current cell (`+` food and `$` tokens auto-collect)                                                                                                            |
| `p` / `wait`                            | Catch breath (+15 STM, +5 meter)                                                                                                                                               |
| `char kira\|brutus\|vex` (or bare name) | Select fighter (preserves best score & history)                                                                                                                                |
| `mode arcade\|duel`                     | Switch between 3-stage Arcade and Best-of-3 Arena Duel                                                                                                                         |
| `seed <0..999999>`                      | Switch deterministic seed (preserves best score & history)                                                                                                                     |
| `hint`                                  | Contextual advice (telegraphs, guard, gear, meter, goal); first 3 per run free, then +25 debt each                                                                             |
| `reset` / `restart`                     | Restart current seed/mode/fighter; abandoning a started run adds +150 debt, retrying after a loss grants capped assist, after a win it escalates the cycle                     |
| `next`                                  | After a run ends, start the next seed: a win escalates the cycle (+10% foe HP, +1 ATK, bell 5 ticks sooner per cycle), a loss eases it (mid-run it is an ERROR, no turn taken) |
| `help` / `legend`                       | Show command reference or symbol legend                                                                                                                                        |

The view declares one state-aware `Buttons: [a] [w] [s] [d] ...` row whose labels are exact lowercase commands (sent verbatim by the default-controls deck, text box, and terminal alike) and only lists commands that do something right now — no `[e]` with nothing underfoot, no `[u]` without meter and a target, no edge moves, no tired `[k]`/`[b]`/`[r]`/`[t]`; it swaps to `[next] [reset] [hint] [help] [legend]` once a run ends. Typed aliases (`Left`, `Jab`, `Gear`, any case) still work. A `GOAL:` line states the win/lose terms, a `DANGER:` line names telegraphing foes, critical HP, or the approaching bell, and the score line shows an S–F `GRADE` (effective score is score minus anti-farm debt; assist caps at B, deep debt at D), the escalation `CYCLE`, and `DEBT`. Guard costs stamina and parry/wait rewards diminish, so holding one button cannot farm score or meter; unfinished score never banks into best score, and debt/cycle/assist survive reset, seed/char/mode switches, and snapshot restore. Junk commands are a loud `ERROR:` with no turn taken. Clearing the last foe on the final tick wins instead of timing out; out-of-range seeds are refused with usage text rather than wrapping. The seed rolls stage-1 archetypes, lane rotation, and pickup cells, so a memorised line does not port between seeds.

## Fighters

| Fighter    | Glyph | HP  | STM | ATK | DEF | SPD | Special (Cost / DMG)                        | Role                       |
| ---------- | :---: | :-: | :-: | :-: | :-: | :-: | ------------------------------------------- | -------------------------- |
| **Kira**   |  `K`  | 90  | 60  | 12  |  3  |  8  | _Crescent Flurry_ (40 / 28)                 | Fast combo rushdown        |
| **Brutus** |  `B`  | 125 | 50  | 16  |  6  |  5  | _Seismic Slam_ (45 / 26 AoE)                | Heavy armor grappler       |
| **Vex**    |  `V`  | 100 | 55  | 14  |  4  |  7  | _Tempest Counter_ (35 / 25, +10 on counter) | Counter / parry specialist |

## Combo, Style & Pickups

| Sequence / Mechanic               | Effect                                                                         |
| --------------------------------- | ------------------------------------------------------------------------------ |
| `j` -> `j`                        | Double Jab (+2 dmg)                                                            |
| `j` -> `j` -> `k`                 | Chain Hook cancel (+6 dmg, guard break, knockback 2)                           |
| `... -> k -> u`                   | Combo Finisher (+12 dmg, launch; special spends meter with 0 refund)           |
| Parry Counter (`b` then strike)   | +8 counter dmg, +20/+30 meter on parry, +25 style                              |
| Juggle (`*` dizzy / `^` launched) | +50% dmg bonus                                                                 |
| Knockback Bowling                 | Knocking a foe into a trailing foe deals 6 dmg & dizzy to both                 |
| Style Ranks                       | `D` -> `C` (20) -> `B` (45) -> `A` (75, 2x) -> `S` (115, 2x) -> `SS` (165, 3x) |

**Pickups**: `+` Ramen Bowl (+25 HP), `|` Iron Pipe (+6 ATK, 8 uses), `/` Slugger Bat (+9 ATK, +1 KB, 6 uses), `$` Gold Token (+150 pts, +25 meter).

## Enemy Telegraphs & Boss Tactics

- `b` Brawler, `n` Knife Striker, `s` Shield Guard (`[s]` halves jabs — use `k` or `t`!), `g` Grappler (`G` grab range), `r` Rush Biker (`!` straight-line charge — sidestep or parry!).
- `!x!` windup, `[x]` guard, `*x*` dizzy, `GxG` grab ready, `^x^` launched, `x` KO ghost marker from prior failed runs on the same stage and seed.

| Stage                  | Boss         | HP / Phases                                         | Signature Telegraph     | Tactic                                                       |
| ---------------------- | ------------ | --------------------------------------------------- | ----------------------- | ------------------------------------------------------------ |
| 1. **Neon Alley**      | Viper King   | 75 HP / 2 phases (P2 <=50% Frenzy)                  | _Alley Sweeper_ (AoE)   | Parry `!` windups or sidestep lanes; grab Iron Pipe in W1    |
| 2. **Subway Platform** | Iron Knuckle | 95 HP / 3 phases (P2 Iron Plate, P3 Overdrive)      | _Rail Charge_           | Break his P2 DEF bonus with Slugger Bat + Chain Hook         |
| 3. **Rooftop Dojo**    | Shogun Kuro  | 120 HP / 3 phases (P2 Blade Stance, P3 Dragon Soul) | _Crimson Tempest_ (AoE) | Roll `r` through telegraphs or counter `b` into finisher `u` |

## Snapshots

Snapshots are replay strings. With default meta they keep the legacy
`SB1:<seed>:<mode>:<char>:<cmds>` form byte-identically; once cycle, debt,
hints, assist, view, or best score are non-default they use a checksummed
`SB2:` form carrying that meta, so quitting cannot shed debt or escalation.
Restore bounds-checks every field, requires canonical numbers, caps length
and command count, verifies the checksum, and requires the replay to
re-encode to the exact input; anything tampered resets cleanly to `init(0)`.

`records` emits valid JSON containing `app_result`, `graph_records`, `run_history` (`id.roguelike.stats/v1` + `id.roguelike.ledger/v1`), and `replay_trace` (`id.replay-overlay/v1`, compatible with `replay-overlay.mjs`).

## Host ABI & Platform Contracts

Declared in `app.toml` (`id = "street-brawler"`, `name = "Street Brawler"`, `version = "0.1.0"`, `primary_genre = "beat-em-up"`, `genres = ["beat-em-up", "arcade", "fighting"]`, `[program] kind = "roc-world"`, `source = "program/"`) and `game/Game.roc`:

- **Route:** `/street-brawler` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/street-brawler-web.wasm`
- **Source & WANTS contract:** `game/Game.roc` (53 inline `expect` checks) declares `purity = "pure"`, `permissions = ["graph", "graph.read"]`, and implements `wants = |_m| "{}"` at `game/Game.roc:2098`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/street-brawler-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Inspect.stdio(Game.program)` via `id-midway-kit`
- **Build scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh` (delegating to `pkgs/id/scripts/build-midway.sh`)

## Verification

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 53 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/street-brawler/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/street-brawler/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/street-brawler/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/street-brawler/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app street-brawler
```
