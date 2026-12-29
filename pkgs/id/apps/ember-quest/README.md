# Ember Quest

A top-down action-adventure written in pure Roc (`roc-world` + `roc-web-wasm` + `roc-stdio`), inspired by classic 8-bit dungeon quests.

## World Map (8 Connected Rooms)

**Overworld (Rooms 0–3):**

```
[2: Ruined Bridge] -- [3: Ember Crag]  (North portal 'D' -> Dungeon)
         |                  |
[0: Village Shrine] -- [1: Whispering Forest]
```

**Ember Keep Dungeon (Rooms 4–7):**

```
[6: Armory Vault]  --L-- [7: Ember Sanctum (Boss)]
         L
[4: Entry Hall]    --G-- [5: Guarded Vault]
```

- **Village Shrine (0):** Safe start room with Healing Shrine (`*`), Rupees (`$`), Heart (`h`), and slashable bushes (`t`).
- **Whispering Forest (1):** Slimes, Octo Spitter, bushes, bombs, and a **cracked secret wall (`%`)** hiding a **Heart Container (`H`)** (+2 max HP).
- **Ruined Bridge (2):** River crossing (`~`) with bridges (`=`), Ghost phasing over water, Octo Spitter, and a **pressure switch (`_`)** that opens the **barred gate (`G`)** guarding **Key #1 (`k`)**.
- **Ember Crag (3):** Charging Knight, Slime, bomb refill, and the glowing **Dungeon Entrance (`D`)**.
- **Entry Hall (4):** Floor switch (`_`) opens the barred gate to **Guarded Vault (5)**; locked door (`L`) leads north to **Armory Vault (6)**.
- **Guarded Vault (5):** Lava moats, Charging Knight, Octo Spitter, **Key #2**, Heart, and Bombs.
- **Armory Vault (6):** **Ember Crest (`U`, +1 sword damage)**, **Key #3**, cracked secret wall (`%`) hiding 4 Bombs & 50 Rupees, and the locked door to the **Ember Sanctum**.
- **Ember Sanctum (7):** Battle the multi-phase **Ember Warden (`W`)** to spawn the **Crown of Embers (`C`)**!

## Controls

| Action                                                                                 | Keys                          | Stdio Command                 |
| -------------------------------------------------------------------------------------- | ----------------------------- | ----------------------------- |
| Move                                                                                   | `WASD` / Arrow keys           | `up`, `down`, `left`, `right` |
| Sword Slash                                                                            | `Space` / `J` / `Z` / `Enter` | `slash`                       |
| Shield Block (4 ticks, blocks front shots)                                             | `F` / `X`                     | `shield`                      |
| Boomerang (stun & fetch pickups)                                                       | `B` / `K`                     | `boomerang`                   |
| Bomb (3×3 blast, breaks `%` & boss armor; **hurts you too — retreat during the fuse**) | `E` / `C`                     | `bomb`                        |
| Pause / Resume                                                                         | `P`                           | `pause`                       |
| Help Overlay                                                                           | `?` / `H`                     | `help`                        |
| Restart (keeps `best_score`; `Enter`/`R` after win = Quest+1)                          | `R`                           | `restart`                     |
| Next / Continue (Enter: slash in play, Quest+1 after win)                              | `Enter`                       | `next`, `continue`, `enter`   |
| Wait one tick                                                                          | `T` / `.`                     | `tick`, `wait`                |

Word commands work everywhere (text box, terminal, stdio), in any case, and
the on-screen button row (`[Up][Down][Left][Right][Slash][Bomb]` /
`[Shield][Boom][Pause][Help][Restart]`) can be sent verbatim, brackets and
all. Aliases: `north`/`south`/`east`/`west`, `attack`/`sword`, `block`,
`boom`. The banner row shows a contextual goal/hint, or a `DANGER:` warning
(lit bomb fuse, charging Knight, enraged Warden, low HP); `records` carries
the same text as `hint` plus a `danger` flag. Leaving the Ember Sanctum
before claiming the Crown is safe — it respawns on re-entry.

## Enemies & Boss

- **`s` Slime** — Wanders and lunges when within 4 tiles.
- **`o` Octo Spitter** — Aligns on row/column and fires cardinal pebbles (blocked by your Shield when facing them).
- **`K` Charging Knight** — Armored front! Telegraphs (`!`) when aligned, then dashes 2 tiles.
- **`g` Ghost / Wisp** — Phases straight across water and lava moats toward you.
- **`W` Ember Warden (Boss)** — Phase 1 fires 3-way aimed ember spreads while orbiting. Enrages at ≤50% HP (Phase 2: faster 4-way cross bursts). Bombs crack its armor for 4 damage + stun; Boomerang stuns it so sword strikes deal bonus damage.

## Tile & Pickup Legend

- `#` Wall · `~` Water/Lava · `=` Bridge · `t` Slashable Bush · `%` Cracked Secret Wall
- `G` Barred Gate · `_` Pressure Switch · `L` Locked Door · `*` Healing Shrine · `D` Dungeon Portal
- `$` Rupee · `h` Heart · `k` Key · `b` Bomb Pack · `H` Heart Container · `U` Ember Crest · `C` Crown of Embers

## Audio & Sprite Metadata

- **`records.audio_cues`** — Per-tick SFX cues (`slash`, `hit`, `block`, `bomb`, `fire`, `secret`, `key`, `door`, `pickup`, `hurt`, `boss_roar`, `victory`, `game_over`), cleared on the next update.
- **`records.mml`** & **`records.music`** — Four distinct valid MML tracks (`overworld`, `dungeon`, `boss`, `victory`), valid `MUSIC_THEMES` values (`"retro8bit"`, `"cavern"`, `"boss"`, `"harbor"`), adaptive `intensity`, and `boss` flag.
- **Embedded sprites** — `Game.palette` (33-color Grove palette), `Game.sprites` (14 crisp 8×8 indexed pixel-matrix frames), and `Game.sprite_manifest_json`. No dependency on gitignored `id-sprites/Gallery.roc`.

## Host ABI & Platform Contracts

Declared in `app.toml` and `game/Game.roc`:

- **App metadata:** `id = "ember-quest"`, `name = "Ember Quest"`, `version = "0.1.0"`, `primary_genre = "adventure"`, `genres = ["adventure", "action", "rpg"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/ember-quest"`
- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/ember-quest-web.wasm"`
- **Source & WANTS contract:** `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` (47 inline `expect` checks) defines `wants` at `game/Game.roc:1728` — while `m.phase == "playing"` and `m.help_open == 0`, it emits `{"v":1,"subscribe":["time.tick:300"],"requests":[]}`; otherwise it emits `{}`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/ember-quest-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): local `{ init, update, view }` line-oriented adapter wrapping `Game.program` (16 inline `expect` checks)

## Verification

From the repository root (remote CI is the supported verification path):

```bash
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-quest/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-quest/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-quest/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-quest/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-quest/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/ember-quest/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/ember-quest/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-quest/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-quest/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-quest/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_ux_conformance.py --check --json
```

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`; `game/Game.roc` contains 47 inline `expect` checks and `stdio/main.roc` contains 16 inline `expect` checks.
