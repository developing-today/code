# Rogue FOV Dungeon (`rogue-fov-dungeon`)

Pure turn-based 5-floor roguelike built for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (Refs `#26009`).

## Features

- **Seeded Procedural Dungeon (`24×14`, 5 Floors):** Carves 4–6 rectangular rooms connected by spanning-tree L-corridors so stairs (`>`) and the Floor 5 Amulet (`*`) are reachable on every seed (including seed `0`).
- **Pure Integer Symmetric Shadowcast FOV (Radius 5) + Fog Memory:** Walls (`#`) block sightlines; explored tiles remain dimmed (`,`) while monsters remain hidden in fog of war.
- **5 Initiative-Ordered Monster Archetypes:** Rat (`r`), Goblin (`g`), Skeleton Archer (`a`, cardinal LOS arrow up to range 4), Mimic (`m`, disguised as `$` until Manhattan distance `<= 2`), and the Floor 5 Depth Warden (`W`) boss guarding the Amulet (`*`).
- **Items, Shrines, Traps & Leveling:** Gold (`$`), Healing Potions (`!`, `z`), Reveal/Blink Scrolls (`?`, `f`), ATK/DEF Shrines (`+`), hidden Traps (`^`), XP level-ups, difficulty toggle (`v` before tick 1), and permadeath scoring.
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` on Floor 1, `"pinned_permanent"` on Floor `>= 2`), and verified `< 2048` B `RFD1|...` replay snapshots.

## Controls

- `w` / `a` / `s` / `d` (or `move n|w|s|e`): Move or bump-attack adjacent monsters.
- `x` (or `wait` / `descend`): Descend stairs (`>`) or claim the Amulet (`*`), otherwise wait 1 tick.
- `z` (or `potion`): Drink a healing potion (`+8 HP` up to `max_hp`).
- `f` (or `scroll`): Read a scroll to reveal the full floor and blink to safety if surrounded.
- `v` (or `difficulty 1|2|3`): Cycle difficulty before turn 1.
- `reset`: Restart on the current seed.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `rogue-fov-dungeon` (`version = "0.1.0"`, `[interfaces.web]` `mode = "adapter"`, `route = "/rogue-fov-dungeon"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/rogue-fov-dungeon-web.wasm`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Host capability subscription (`wants`):** `game/Game.roc` returns `{}` (no host subscriptions or requests).

Test and build each target from `pkgs/id`:

```sh
# Run the 28 inline `expect` tests in game/Game.roc
roc test apps/rogue-fov-dungeon/game/main.roc
bash apps/rogue-fov-dungeon/program/build.sh
bash apps/rogue-fov-dungeon/web/build.sh
bash apps/rogue-fov-dungeon/stdio/build.sh
node apps/rogue-fov-dungeon/test-web.mjs
```
