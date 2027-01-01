# Well Plunge

A Downwell-inspired vertical shaft descent roguelike written in pure Roc (`pkgs/id/apps/well-plunge/`), integrating [`id-replay-overlay`](../../packages/id-replay-overlay/package.roc) for multi-attempt ghost timelines and failure marker export.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **Vertical Shaft & Depth Zones**: Descend a 9-column procedural shaft from `0m` to `100m` across four escalating zones:
  1. **Zone 1: Cavern (`0m–24m`)** — Bats (`B`), fragile sandstone (`#`), solid stone (`=`), wall gems (`*`), spikes (`^`).
  2. **Zone 2: Catacombs (`25m–49m`)** — Introduces Armored Turtles (`T`, 2 HP, spiky shell that hurts on stomp).
  3. **Zone 3: Aquifer (`50m–74m`)** — Introduces Floating Jellyfish (`J`, stompable floaters dropping extra gems).
  4. **Zone 4: Abyssal Core (`75m–99m`)** — Dense mixed hazards; reaching `100m` clears the well (`phase = "won"`, `+500` win bonus).
- **Recoil Gunboots & Ammo Refills**:
  - Firing gunboots (`shoot`/`f`/`space`) arrests your fall in midair (recoil hover) and blasts downward:
    - **Standard** (1 ammo): 4-row vertical shot, 1 dmg, shatters first sandstone block or hits first enemy.
    - **Shotgun** (2 ammo): 3-wide blast down 3 rows, 2 dmg (one-shots armored Turtles).
    - **Laser** (2 ammo): 6-row piercing beam, 2 dmg through all blocks and enemies until solid stone.
  - Ammo refills automatically to `max_ammo` whenever you land on solid ground or stomp a stompable enemy.
- **Aerial Combo Chains**:
  - Consecutive midair stomps and aerial gunboot kills without touching ground increment `combo` (`x1`, `x2`, `x3`, ...).
  - Landing on solid ground cashes out active combos: `x3+` (`+5` gems, `+25` pts), `x5+` (`+15` gems, `+50` pts), `x8+` (`+1` HP up to `max_hp`, `+100` pts).
- **Side Shop Caverns (`20m`, `40m`, `60m`, `80m`)**:
  - Enter with `shop` (or `enter`) to spend collected gems on upgrades:
    - `buy hp` (`15g`): Vitality Draught (`+1 HP`, or `+1 max HP` up to 8).
    - `buy ammo` (`20g`): Extended Mag (`+2 max ammo` up to 16 + full reload).
    - `buy shotgun` (`30g`): Shotgun Boots.
    - `buy laser` (`35g`): Laser Boots.
    - `buy magnet` (`25g`): Gem Magnet (`+1` pull radius up to 3, `+2` bonus gems per kill).

## Controls

Every view ends with a state-aware `Buttons:` row matching verbatim parser commands:

| Command                                 | Effect                                                        |
| --------------------------------------- | ------------------------------------------------------------- |
| `left` / `a` / `h`                      | Move left 1 column and descend 1 row (or land on ledge)       |
| `right` / `d` / `l`                     | Move right 1 column and descend 1 row (or land on ledge)      |
| `fall` / `down` / `s` / `j`             | Plunge straight down 1 row (stomps `B`/`J` directly below)    |
| `jump` / `up` / `w` / `k`               | Hop up 1 row from ground, or fire gunboots if airborne        |
| `shoot` / `fire` / `f` / `space`        | Fire gunboots downward and hover in midair                    |
| `shop` / `enter`                        | Enter Side Shop Cavern at depth `20m`, `40m`, `60m`, or `80m` |
| `buy <item>`                            | Buy `hp`, `ammo`, `shotgun`, `laser`, or `magnet` inside shop |
| `leave` / `back` / `exit`               | Exit shop cavern or close inspector                           |
| `reset` / `retry` / `r`                 | Archive run and retry same seed (keeps bests & history)       |
| `next` / `again` / `n`                  | Archive run and plunge a fresh seed                           |
| `seed <n>`                              | Start deterministic run on seed `n mod 1_000_000`             |
| `help` / `legend` / `trace` / `records` | Toggle reference, legend, replay trace, or raw JSON           |

## Export & Save Schemas

- **`records` JSON**: Emits canonical JSON containing `app_id: "well-plunge"`, run telemetry, persistent bests, `replay_overlay` (`id.replay-overlay/v1` with `attemptId`, `playerId`, `label`, `seed`, `frames: [{tick,x,y,state}]`, `outcome`), and `app_result`.
- **Canonical Snapshot / Restore**: `WP1:<base_seed>:<count>:<tape>` where `<tape>` is `;`-separated canonical commands. `restore` strictly validates prefix, canonical decimal integers, command count, allowlisted commands, and step-by-step replay logging; malformed or tampered inputs fall back cleanly to `init(0)`.

## Manifest (`app.toml`)

Verified line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh), and [`stdio/main.roc`](stdio/main.roc) (27 inline `expect` checks in `game/Game.roc`):

| Field                                       | Declared Value                                                                                            | Verified Against Source                                                                                    |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `[app].id`                                  | `"well-plunge"`                                                                                           | Matches `app_id` in `records` and `app_result` (`game/Game.roc:1588`, `1596`)                              |
| `[app].name` / `version`                    | `"Well Plunge"` / `"0.1.0"`                                                                               | Matches README title and initial release                                                                   |
| `[app].primary_genre` / `genres`            | `"roguelike"` / `["roguelike", "action", "arcade", "replay-overlay"]`                                     | Matches vertical shaft descent roguelike wrapping `id-replay-overlay`                                      |
| `[program]`                                 | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) binds `Game.program` (`game/Game.roc:99-109`)                       |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/well-plunge"`                                                              | [`web/main.roc`](web/main.roc) binds `Game.program`                                                        |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 line-mode hosts; [`stdio/main.roc`](stdio/main.roc) binds `Game.stdio_program` (`game/Game.roc:111-116`) |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                         | Escape-free line-mode text views                                                                           |
| `[platforms].wasm_bundle`                   | `"web/well-plunge-web.wasm"`                                                                              | Built via [`web/build.sh`](web/build.sh) -> [`build-midway.sh`](../../scripts/build-midway.sh)             |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `wants =                                                                                                   | _m  | "{}"` (`game/Game.roc:1355-1356`, verified by `expect`at`game/Game.roc:2036-2037`); conforms to [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol) |

## Verification

```sh
roc test pkgs/id/apps/well-plunge/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app well-plunge
```
