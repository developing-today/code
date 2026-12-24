# Gauntlet Crawl

A real-time dungeon for one or two heroes across three floors of 24 by 12 cells. Before the first beat, keys 1 to 4 pick the first hero:

| Hero         | Health | Armor | Shot speed | Shot power | Potion magic |
| ------------ | -----: | ----: | ---------: | ---------: | -----------: |
| Warrior (W)  |    500 |     2 |          1 |          3 |            1 |
| Valkyrie (V) |    500 |     3 |          2 |          2 |            2 |
| Wizard (Z)   |    440 |     0 |          2 |          2 |            3 |
| Elf (E)      |    440 |     1 |          3 |          1 |            2 |

Player 1 walks with W, A, S and D, fires with F and drinks a potion with G. Player 2 joins at any time by pressing I, J, K, L, U or O and takes the next hero; they walk with I, J, K and L, fire with U and drink with O. Each hero walks one cell a beat, and a second press in the same beat only turns them. A hero has one shot in flight at a time; it flies the way they face and stops at the first wall, door, monster or generator.

Generators (`G`) breed ghosts (`g`) and grunts (`r`) next to themselves, every 9 beats on the first floor, 7 on the second and 5 on the third. Ghosts walk every beat and burst on a hero for 10 health; grunts walk every second beat, have 2 hit points and club for 6 each time they act. Armor takes that much off each blow, down to 1. Health also drains by 1 every beat.

Food (`%`) restores 100 health, treasure (`$`) scores 100, keys (`k`) open doors (`D`) and are shared by the party, and potions (`!`) clear every monster on the floor and wound every generator by the drinker's magic. Ghosts score 10, grunts 20, generators 100 and each exit 500. Stepping onto the exit (`>`) takes the party down a floor; leaving the third floor wins, and the party falls when every hero has.

Which side a generator breeds on and what it breeds come from one stream seeded by the run, so the same seed and keys always replay the same run. The first key starts the beat, one every 200 ms; in the terminal, enter `tick` for one beat. Saves replay at most 4,000 inputs, beats included.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `gauntlet-crawl` (`name = "Gauntlet Crawl"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/gauntlet-crawl`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/gauntlet-crawl-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 200)`, subscribing to `time.tick:200` after the first input while `m.phase == "in_progress"`.

`game/Game.roc` includes 25 inline `expect` tests, and `test-web.mjs` provides the browser adapter smoke test. Run tests and build each target from `pkgs/id` inside the Nix development shell:

```sh
roc test apps/gauntlet-crawl/game/main.roc
bash apps/gauntlet-crawl/program/build.sh
bash apps/gauntlet-crawl/web/build.sh
bash apps/gauntlet-crawl/stdio/build.sh
```
