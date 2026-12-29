# Gauntlet Crawl

A real-time dungeon for one or two heroes across three floors of 24 by 12 cells. Before the first beat, keys 1 to 4 pick the first hero:

| Hero         | Health | Armor | Shot speed | Shot power | Potion magic |
| ------------ | -----: | ----: | ---------: | ---------: | -----------: |
| Warrior (W)  |    500 |     2 |          1 |          3 |            1 |
| Valkyrie (V) |    500 |     3 |          2 |          2 |            2 |
| Wizard (Z)   |    440 |     0 |          2 |          2 |            3 |
| Elf (E)      |    440 |     1 |          3 |          1 |            2 |

Player 1 walks with W, A, S and D, fires with F and drinks a potion with G. Player 2 joins at any time by pressing I, J, K, L, U or O and takes the next hero; they walk with I, J, K and L, fire with U and drink with O. The view's `Buttons:` row is state-aware — `[1]`–`[4]` and `[Harder]` only before the first action, `[Up][Left][Down][Right]`, `[FIRE]`, `[POTION]`, `[Wait]`, `[Hint]`, `[Next]`, `[Reset]` and player 2's `[I][J][K][L]`, `[U]`, `[O]` while the run is live, and only `[Next][Reset][Hint]` once it is over (or the one confirming button while a mid-run Reset/Next waits for its repeat press). Every declared button works verbatim, and so do the old symbol buttons (`[^][<][v][>]`), words (`up`/`north`, `shoot`, `drink`, `help`, `wait`, `retry`, `restart`, `harder`, …) and capitals for both players; all of them canonicalise to the same single tape keys as the plain keys, so replays and snapshots are identical whichever input was used. Each hero walks one cell a beat, and a second press in the same beat only turns them. A hero has one shot in flight at a time; it flies the way they face and stops at the first wall, door, monster or generator.

Generators (`G`, 3/4/5 hit points by floor) breed ghosts (`g`) and grunts (`r`) next to themselves, every 9 beats on the first floor, 7 on the second and 5 on the third at difficulty tier 0; tiers 1 and 2 (below) shave a beat off that gap each, never below 4, and add a hit point per tier. At most 20 monsters crowd a floor at once. Ghosts walk every beat and burst on a hero for 10 health; grunts walk every second beat, have 2 hit points and club for 6 each time they act. Armor takes that much off each blow, down to 1. Health also drains by 1 every beat — that drain, not a score cap, is what bounds farming bred monsters for points.

Food (`%`) restores 100 health, treasure (`$`) scores 100, keys (`k`) open doors (`D`) at once and are shared by the party, and potions (`!`) clear every monster on the floor and wound every generator by the drinker's magic. A locked door can also be battered down by pressing into it on three beats (one press a beat, health draining meanwhile), so spending a key on a shortcut door can never softlock a floor whose exit sits behind a locked door. Ghosts score 10, grunts 20, generators 100 and each exit 500. Stepping onto the exit (`>`) takes the party down a floor; leaving the third floor wins, and the party falls when every hero has.

Which side a generator breeds on and what it breeds come from one stream seeded by the run, so the same seed and keys always replay the same run. The first real action starts the beat, one every 200 ms; in the terminal, enter `tick` for one beat. `H`/`[Hint]`/`help` gives a state-aware hint (critical health and food first, then drinking a potion on a crowded floor, then keys and doors, then the goal), and unknown inputs are answered with the controls — both are taped (`h`/`?`) so snapshots replay them, but neither starts the beat or the health drain; neither do a hero pick, player 2's joining press (blocked join presses alone never start it either), or `X`/`[Harder]` raising the difficulty tier. `T`/`wait` passes one beat once the run is going. Every blocked press says why — a wall, generator, monster or hero in the way, a locked door, a second step in one beat, a shot already in flight, no potion held, a locked hero pick, a blocked player-2 join, or a finished run — and a successful move or shot clears the stale message.

`R`/`[Reset]`/`retry`/`restart` retries the same seed and tier and `N`/`[Next]` deals the next seed (wrapping after 89), both keeping the picked hero and player 2's seat by replaying a short setup tape (hero digit, plus `j` when player 2 has joined, plus one `x` per difficulty tier), so their snapshots restore exactly. Mid-run, either press first only arms a confirmation — press it again to abandon the run, any other key keeps playing, and beats do not disarm it — while before the first action and after the run ends one press deals at once. Winning then pressing Next raises the difficulty tier (capped at 2: generators breed faster and tougher), losing then Next lowers it, and `X`/`[Harder]` raises it voluntarily at any point in a live run. A finished run is graded S/A/B/C/D from score, floors reached, health kept and tier, less beats spent, so farming against the drain and the clock cannot buy a better letter; only a win can grade S or A. The view always carries a `Goal:` line (reach each floor's exit and escape, with the seed and tier) and the state-aware `Buttons:` row, plus a `DANGER:` line while the run is live and a hero's health is at or below 50, a monster stands next to a hero, or at least 12 monsters crowd the floor. Saves replay at most 4,000 inputs, beats included (the view warns 400 inputs before the tape fills), legacy `GC1` snapshots still restore at tier 0, and records carry the run's `seed`, `tier` and `grade`.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `gauntlet-crawl` (`name = "Gauntlet Crawl"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/gauntlet-crawl`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/gauntlet-crawl-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(started(m) and m.phase == "in_progress", 200)`, subscribing to `time.tick:200` after the first real action (hint and unknown presses do not count) while `m.phase == "in_progress"`.

`game/Game.roc` includes 45 inline `expect` tests, and `test-web.mjs` provides the browser adapter smoke test. Run tests and build each target from `pkgs/id` inside the Nix development shell:

```sh
roc test apps/gauntlet-crawl/game/main.roc
bash apps/gauntlet-crawl/program/build.sh
bash apps/gauntlet-crawl/web/build.sh
bash apps/gauntlet-crawl/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` to the `roc-world` platform.
  - `web/main.roc` — binds `Game.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/gauntlet-crawl-web.wasm"`).
  - `stdio/main.roc` — binds `Inspect.stdio(Game.program)` (via `id-midway-kit`) to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "impure"`, `permissions = ["time.tick"]`.
  - `wants` (`game/Game.roc:792-793`) calls `RocCap.beat_subscription(started(m) and m.phase == "in_progress", 200)` (`time.tick:200` once started while in progress), matching `purity = "impure"` and `permissions = ["time.tick"]` with zero runtime ABI drift.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
