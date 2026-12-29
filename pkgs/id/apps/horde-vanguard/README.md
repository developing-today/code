# Horde Vanguard

A deterministic, pure-Roc bullet-heaven arena survivors-like inspired by
_Vampire Survivors_, _Brotato_, and _Risk of Rain_. Survive 10 escalating waves
in a 21×13 tactical arena with auto-attacking weapon builds, level-up drafts,
named **Weapon Evolutions**, Mini-Boss / Final Boss chest drops, **Endless**
mode, persistent **Meta-Shards & Run History**, and **Replay Overlay** export.

No wall-clock timer or host RNG is used: every run is 100% seed-deterministic
and round-trippable through `HV1:...` snapshots.

## Characters

| Character    |  HP | Shield | Armor | Thorns | Bonuses                       | Starter Weapon |
| ------------ | --: | -----: | ----: | -----: | ----------------------------- | -------------- |
| **Vanguard** | 100 |      0 |     0 |      0 | Balanced all-rounder          | Orbiting Blade |
| **Arcanist** |  80 |     10 |     0 |      0 | +1 Range, +25% XP             | Twin Bolt      |
| **Bulwark**  | 130 |     20 |     2 |      4 | Reflects melee contact damage | Nova Pulse     |

Switch characters at tick 0 (or after `reset`) with `char vanguard`,
`char arcanist`, or `char bulwark`.

## Weapons, Passives & Evolutions

Reach **Weapon Lv 3+** while owning its paired **Passive Lv 1+** to unlock the
named **Weapon Evolution** on your next level-up draft or Treasure Chest (`$`).
Chests always prioritize ready evolutions first.

| Weapon             | Map VFX          | Role                                   | Paired Passive | Evolution                                        |
| ------------------ | ---------------- | -------------------------------------- | -------------- | ------------------------------------------------ |
| **Orbiting Blade** | `\|` `-` `/` `\` | Rotating melee ring around `@`         | **Haste**      | **Cyclone Reaver** (dual radius-2 ring `(` `)`)  |
| **Twin Bolt**      | `~` (`^`)        | Auto-aimed multi-bolts at nearest foes | **Magnet**     | **Homing Volley** (4 fast bolts)                 |
| **Nova Pulse**     | `=` (`*`)        | Expanding radius-2 shockwave ring      | **Might**      | **Solar Cataclysm** (radius-3 high-dmg ring)     |
| **Chain Arc**      | `z`              | Lightning jump across nearest foes     | **Luck**       | **Storm Conductor** (up to 6 chained arcs)       |
| **Mortar Lob**     | `%`              | Explosive AoE shell on enemy clusters  | **Might**      | **Meteor Barrage** (twin meteors per volley)     |
| **Frost Aura**     | `;`              | Chill zone that slows enemy movement   | **Armor**      | **Glacial Bastion** (radius-3 + restores shield) |

**Passives (Lv 1–5):** `Might` (+20% weapon dmg), `Haste` (faster cooldowns),
`Magnet` (+1 pickup radius), `Armor` (-1 dmg taken, +10 max shield), `Luck`
(+10% crit chance & better gem/heart/magnet drops).

## Wave Timeline

Each wave lasts **12 ticks** (`max_waves = 10`, plus infinite **Endless** mode):

| Wave    | Ticks   | Threats                                                                       |
| ------- | ------- | ----------------------------------------------------------------------------- |
| **1**   | 1–12    | Shamblers (`s`), Swarmers (`w`)                                               |
| **2**   | 13–24   | + Runners (`r`, move every tick)                                              |
| **3**   | 25–36   | + Chargers (`c`, telegraph & lunge 2 tiles) & periodic Elites (`E`, drop `$`) |
| **4**   | 37–48   | + Shooters (`x`, kite & fire enemy bolts `:`)                                 |
| **5**   | 49–60   | **Mini-Boss `B`: Iron Juggernaut** (drops `$` + `*`) + escort swarm           |
| **6–9** | 61–108  | Dense escalating hordes, double pressure & recurring Elites                   |
| **10**  | 109+    | **Final Boss `B`: Warden of Ash** — defeat to unlock **Victory Extraction**   |
| **11+** | Endless | Type `endless` after Victory to push indefinitely                             |

## Arena Legend

- `@` Player (`[I]` shown in HUD during Dash i-frames)
- `s` Shambler · `r` Runner · `c` Charger · `x` Shooter · `w` Swarmer · `E` Elite · `B` Boss
- `:` Enemy bolt · `X` Ghost marker from a previous failed run on this wave
- `o` Small XP gem · `O` Big XP gem · `+` Healing heart (+25% HP) · `*` Magnet orb · `$` Treasure chest

## Controls

| Command                                    | Action                                                                                                                                                                                    |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `w`/`a`/`s`/`d` or `h`/`j`/`k`/`l`         | Move 1 tile & advance 1 survival tick                                                                                                                                                     |
| `.` / `wait` / `x`                         | Hold position & advance 1 tick                                                                                                                                                            |
| `dash [dir]` / `space`                     | Dash 3 tiles with 2 ticks of i-frames (4-tick cd, 3 with `swift_dash`); a bad direction spends no tick                                                                                    |
| `step N`                                   | Auto-advance `1..50` ticks (stops early on draft, death, or victory; bad/out-of-range N spends no tick)                                                                                   |
| `pick 1` / `2` / `3` (or bare `1`/`2`/`3`) | Choose level-up or chest draft option                                                                                                                                                     |
| `char <vanguard\|arcanist\|bulwark>`       | Select character at tick 0                                                                                                                                                                |
| `heat <0..20>`                             | Set ascension/heat multiplier at tick 0                                                                                                                                                   |
| `shop` / `buy <perk_id>`                   | Spend Meta-Shards on permanent perks (`might_core`, `vitality`, `swift_dash`, `lucky_star`, `shard_magnet`)                                                                               |
| `hint` / `tip`                             | One concrete next action for the current phase (draft pick, dash-out, loot/heart heading, boss range); costs 5 pts while a run is live, free after it ends so the final grade cannot move |
| `pause` / `resume`                         | Freeze a live run (movement answers with `[resume]`); drafts already freeze time                                                                                                          |
| `next`                                     | At run end: Victory → Endless Wave 11+ (boss every 5 waves), Death → fresh run on seed+1 at **heat+1** (cap 20)                                                                           |
| `endless`                                  | Continue beyond Wave 10 after Victory                                                                                                                                                     |
| `reset` / `new <seed>`                     | Start a fresh run preserving character, heat, Meta-Shards, Run History & ghost markers (`reset` keeps the seed)                                                                           |

## Meta-Progression, Replay Overlay & Graph Records

Integrates:

- `pkgs/id/packages/id-rpg-core` (`Health` — HP, shield, invulnerability frames, ticks)
- `pkgs/id/packages/id-roguelike` (`RunHistory` & `Progression` — ledger, ghosts, meta-shards, unlocks, heat scaling, xorshift64 RNG)
- `pkgs/id/packages/id-replay-overlay` (`Overlay` — simultaneous ghost replay timeline)

`records` returns canonical JSON preserving `app_result` plus:

- `replay_trace`: `id.replay-overlay/v1` timeline compatible with `replay-overlay.mjs`
- `graph_records`: JSON array of ID-graph document operation lines for attempts and death ghosts
- `meta`, `stats`, `history`, `evolutions`, `wave`, `kills`, `level`, `score`, `best_wave`, `best_kills`

The view always shows the goal/score/wave-progress line with a live
**Grade S/A/B/C/D/F** (score + kills/level/heat, +1000 for winning; also in
`records` and on the VICTORY/GAME OVER footer), a `! DANGER:` banner
(low HP, boss HP, winding charger, surround, enrage), and a declared
`Buttons: [...]` row whose every bracket is a verbatim real command for the
current state — other characters only at tick 0, the heat button advances
heat, draft picks match the options dealt, and affordable unowned perks
appear as `[buy <perk_id>]` — for the default-controls deck, text box, and
Quake terminal alike. Text/terminal commands are case-insensitive, tab- and
extra-space-tolerant, aliases canonicalise before the snapshot tape, and
extra words / empty input answer with usage instead of silently no-oping
(`tick` remains the host heartbeat no-op).

Snapshots use strict canonical format `HV1:<init_seed>:<char_idx>:<heat>:<ops>`
(ops: `I` hint, `P` pause, `U` resume; victory `next` canonicalizes to the
legacy `E` token, death `next` to legacy `N<seed>` plus `H<heat>` for the
heat escalation, so pre-existing snapshots — including old `N`-only and
same-char/heat `C0,H0` tapes — restore exactly as before). Any malformed,
truncated, out-of-range, leading-zero, unaffordable-buy, or otherwise
tampered snapshot safely falls back to `init(0)`; the header must match the
replayed tape, so state cannot be forged by editing the header.

## Verified Seed-0 Run

Input sequence on `init(0)`: `d`, `d`, `dash d`, `step 10`

- **Snapshot:** `HV1:0:0:0:d,d,Dd,T10`
- **Outcome at T11:** `Wave 1/10`, `HP 96/100`, `Lv 2 (5/9)`, `Kills 4`, `Pts 132`, `phase: "draft"` (`step 10` halts cleanly on level-up)

```text
HORDE VANGUARD  Vanguard  Wave 1/10  Heat 0  T11
HP 96/100  Lv 2 (5/9)  Kills 4  Pts 132  Sh 0
#####################
#...................#
#...................#
#...................#
#...................#
#.............\./...#
#.......ss.....@.s..#
#....s......../.\...#
#...................#
#.s.................#
#...................#
#w...w..............#
#####################
W: Blade1  |  P: none
Level 2! Choose an upgrade (pick 1/2/3).
DRAFT:
  [1] Might Lv 1 — +20% weapon dmg
  [2] Armor Lv 1 — -1 dmg taken, +10 shield
  [3] Haste Lv 1 — faster cooldowns
```

## Platforms & Manifest

Declared in `app.toml` (`id = "horde-vanguard"`, `version = "0.1.0"`, `primary_genre = "bullet-heaven"`, `genres = ["bullet-heaven", "survivors-like", "action-roguelike"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/horde-vanguard`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/horde-vanguard-web.wasm"`
- **Purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` at `game/Game.roc:2406-2407`)
- **Build scripts**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh` (delegating to `pkgs/id/scripts/build-midway.sh`)

## Verification

From the repository root inside the `pkgs/id` Nix development shell (with `roc` on `PATH`):

```sh
roc test pkgs/id/apps/horde-vanguard/game/main.roc   # 53 inline expect checks in game/Game.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app horde-vanguard
```

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza ABI v1), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [roc-stdio/README.md](../../examples/roc-stdio/README.md) (line-oriented `roc-stdio` host), [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md), and [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol) (`wants` capability envelope protocol).
- **Platform bindings**:
  - `program/main.roc` (`line 10`: `program = Game.program`, `game/Game.roc:21-31`) — binds to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` (`line 10`: `program = Game.program`, `game/Game.roc:21-31`) — binds to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/horde-vanguard-web.wasm"`).
  - `stdio/main.roc` (`line 12`: `program = Inspect.stdio(Game.program)`) — binds via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the native 3-callback host ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `app.toml` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, while `game/Game.roc:2406-2407` returns the empty v1 `wants` envelope `{"v":1,"subscribe":[],"requests":[]}` unconditionally (graph records are emitted passively in `records()` JSON as `graph_records`; manifest-vs-`wants` reconciliation is tracked under `#20792`).
