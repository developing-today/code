# Rogue FOV Dungeon (`rogue-fov-dungeon`)

Pure turn-based 5-floor roguelike built for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (Refs `#26009`).

## Features

- **Seeded Procedural Dungeon (`24×14`, 5 Floors):** Carves 4–6 rectangular rooms connected by spanning-tree L-corridors so stairs (`>`) and the Floor 5 Amulet (`*`) are reachable on every seed (including seed `0`).
- **Pure Integer Symmetric Shadowcast FOV (Radius 5) + Fog Memory:** Walls (`#`) block sightlines; explored tiles remain dimmed (`,`) while monsters remain hidden in fog of war.
- **5 Initiative-Ordered Monster Archetypes:** Rat (`r`), Goblin (`g`), Skeleton Archer (`a`, cardinal LOS arrow up to range 4), Mimic (`m`, disguised as `$` until Manhattan distance `<= 2`), and the Floor 5 Depth Warden (`W`) boss guarding the Amulet (`*`).
- **Items, Shrines, Traps & Leveling:** Gold (`$`), Healing Potions (`!`, `z`), Reveal/Blink Scrolls (`?`, `f`), ATK/DEF Shrines (`+`), hidden Traps (`^`), XP level-ups, difficulty toggle (`v` before tick 1), and permadeath scoring. Guard (`g`, +2 DEF for one foe phase) and `take` (collect loot a scroll blink landed you on) round out the verbs; wasting a full-HP potion or re-revealing a known floor is called out in the notice, never silent. Victory and permadeath both award a grade (S–F, bars scaled by Depth and difficulty), and DANGER warnings flag low HP, being surrounded, archer line-of-sight, and a next hit that could kill you.
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` on Floor 1, `"pinned_permanent"` on Floor `>= 2`), and verified `< 2048` B `RFD1|...` replay snapshots (an additive `|h<n>` suffix carries hint debt; no-hint legacy snapshots are byte-identical and still restore).

## Controls

- `w` / `a` / `s` / `d` (or `move n|w|s|e`): Move or bump-attack adjacent monsters.
- `x`: Use the stairs (`>`) / Amulet (`*`) underfoot, otherwise wait 1 tick. `wait` / `.` only waits (never descends); `descend` / `claim` only work on the goal and explain themselves for free when mistimed.
- `z` (or `potion`): Drink a healing potion (`+8 HP` up to `max_hp`).
- `f` (or `scroll`): Read a scroll to reveal the full floor and blink to safety if surrounded.
- `g` (or `guard` / `defend`): Brace for +2 DEF against this turn's foe phase.
- `take` (or `t` / `collect`): Collect loot underfoot (e.g. after a scroll blink lands on it); a `[take Take]` button appears when loot is underfoot.
- `hint` (or `guide` / `where`): Guidance for 25 score debt, capped at 8 hints — the debt survives `reset` / `new` / difficulty changes and is carried in snapshots, so it cannot be refunded. No turn spent; survival first (low HP, adjacent foe, archer line), then navigation to the stairs/Amulet once explored, otherwise toward the nearest dark edge without leaking the goal through fog.
- `help` (or `?`): Free full controls/goal summary, in any phase including after victory/permadeath. Empty, unknown, extra-word, and mistimed commands also spend no turn and explain what to type instead.
- `v` (or `difficulty 1|2|3` / `easy|normal|hard`): Cycle/set difficulty before turn 1.
- `reset` / `restart`: Restart on the current seed at the chosen difficulty (hint debt preserved). `new`: fresh seed (seed + 1) at the chosen difficulty (hint debt preserved).
- `n` / `next` (after claiming the Amulet): Bank the win bonus and start the next, harder Depth.

The view always declares its actions as a verbatim `Buttons:` row (e.g. `Buttons: [W Up] … [G Guard] [hint Hint] [reset] [help Help]`, `Buttons: [N Next Depth] [reset Replay] [new Fresh Seed] [hint Hint] [help Help]` after a win) plus a `GOAL:` line. Only actions valid in the current state are declared (no `[Z Potion]`/`[F Scroll]` with empty stock, no `[hint Hint]` once the hint budget is spent, no difficulty button after moving), and every label typed exactly as shown — brackets and case included — works in the text box / Quake terminal; keyboard play is unchanged.

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and [`game/Game.roc`](game/Game.roc):

- **Identity:** `id = "rogue-fov-dungeon"`, `name = "Rogue FOV Dungeon"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/rogue-fov-dungeon"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/rogue-fov-dungeon-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; `game/Game.roc:1382-1383` declares `wants = |_m| "{}"`; 48 inline `expect` checks in `game/Game.roc`)
- **Build & test:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`. From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/rogue-fov-dungeon/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/rogue-fov-dungeon/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rogue-fov-dungeon/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rogue-fov-dungeon/stdio/build.sh
node pkgs/id/apps/rogue-fov-dungeon/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app rogue-fov-dungeon
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio_full(Game.program, "rogue-fov-dungeon")` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `app.toml:22-23` declares `purity = "pure"` and
  `permissions = []`, matching `game/Game.roc:1382-1383` (`wants = |_m| "{}"`,
  wired into `Game.program` at `game/Game.roc:73-83`) per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  — no host capability requests or runtime subscriptions.

## Manifest (`app.toml`) Audit

Line-by-line audit of `app.toml` against `game/Game.roc`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` at `84e8413a79490391728ac4649736b21891a39e64` (`2027-01-01T09:00:37Z`): **zero drift**.

| Manifest Field                              | Declared Value                                                                                                        | Source Verification                                                                                                     | Status |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id` / `name` / `version`             | `"rogue-fov-dungeon"` / `"Rogue FOV Dungeon"` / `"0.1.0"`                                                             | `game/Game.roc:1560`, `L1598` emit `"app_id":"rogue-fov-dungeon"`                                                       | Match  |
| `[app].primary_genre` / `genres`            | `"roguelike"` / `["roguelike", "adventure"]`                                                                          | Matches 5-floor shadowcast FOV roguelike in `game/Game.roc`                                                             | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                          | `program/main.roc:10` binds `Game.program` (`game/Game.roc:73-83`)                                                      | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/rogue-fov-dungeon"`                                                                                  | `web/main.roc:10` binds `Game.program`; route matches `app.id`                                                          | Match  |
| `[platforms].supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio_full(Game.program, "rogue-fov-dungeon")`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                                     | Text-first dungeon view and line commands in `game/Game.roc` (2,437 lines, 48 `expect` tests)                           | Match  |
| `[platforms].wasm_bundle`                   | `"web/rogue-fov-dungeon-web.wasm"`                                                                                    | `web/build.sh:9` invokes `build-midway.sh` emitting `web/rogue-fov-dungeon-web.wasm`                                    | Match  |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                                       | `game/Game.roc:1382-1383` `wants` returns `"{}"` (no host capabilities requested)                                       | Match  |
