# Core Arena

Programmable Bot-Wars & Network Intrusion Arena inspired by Core War, Screeps,
Hacknet, and EXAPUNKS. Program a compact bot script, deploy it into a `13x9`
firewalled grid with three contested network relay nodes, fight five
progressive AI rival tiers, and inspect simultaneous multi-bot battle replays
and persistent match history.

Built as a pure Roc game targeting `roc-world`, `roc-web-wasm`, `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`,
using:

- `pkgs/id/packages/id-replay-overlay` (`Overlay.Timeline` & `id.replay-overlay/v1` JSON)
- `pkgs/id/packages/id-roguelike` (`RunHistory.Ledger` & stats / nemesis tracking)

## Arena Legend

| Glyph           | Meaning                                              |
| --------------- | ---------------------------------------------------- |
| `#`             | Firewall wall or server rack pillar                  |
| `.`             | Open packet lane                                     |
| `*`             | Neutral network relay node                           |
| `+`             | Player-captured relay node                           |
| `x`             | Rival-captured relay node                            |
| `@`             | Player bot (unshielded)                              |
| `O`             | Player bot (shield active)                           |
| `R` / `1`–`3`   | Rival AI bot (lower/upper or numbered when multiple) |
| `s`             | Rival AI bot (shield active)                         |
| `^` `v` `<` `>` | In-flight packet projectile (N/S/W/E)                |

## Bot Instruction Set (Deterministic Tick VM)

Each bot runs a cyclic script (up to `16` instructions). On every tick, each
living bot executes the instruction at `pc % len(script)` and increments `pc`.

| Instruction       | Effect                                                                              |
| ----------------- | ----------------------------------------------------------------------------------- |
| `MOVE N\|E\|S\|W` | Move 1 tile if walkable and not occupied by another living bot                      |
| `SCAN`            | Sweep N/E/S/W line-of-sight up to `#`; sets `seen` flag and `seen_dir`              |
| `FIRE N\|E\|S\|W` | Emit a packet projectile 1 tile ahead (2 dmg unshielded, 1 dmg shielded)            |
| `SHIELD`          | Raise firewall barrier for 2 ticks (halves incoming packet damage)                  |
| `HACK`            | Capture a neutral/enemy relay node within Manhattan distance `1` (+2 bonus control) |
| `NOP`             | Hold position for 1 cycle                                                           |
| `IF_SEEN <op>`    | Execute `<op>` (any base instruction) if the bot's `seen` flag is true              |

Relay nodes grant `+1` control point per owned node at the end of every tick.
Matches run up to `40` ticks or until either side is eliminated or hits `25`
control points with a lead.

## Commands

- `prog clear` — clear your bot script
- `prog add <op>` — append one instruction (e.g. `prog add IF_SEEN FIRE E`)
- `prog preset <hunter|fortress|hacker|swarmer>` — load a built-in script preset
- `prog load <op1;op2;...>` — import a shareable semicolon-separated script
- `prog export` — display the shareable plain-text script and graph record label
- `rival <1-5>` — switch AI rival tier (1–5) and reset the arena
- `step` / `step <n>` — execute 1 (or `n`, up to 50) simulation ticks
- `run` — execute the battle to completion
- `reset` / `new` — restart the current rival tier keeping script, overlay, and history
- `replay` — toggle the simultaneous multi-bot replay overlay view
- `replay tick <n>` — seek the overlay playhead to tick `n`
- `history` — display match ledger summary (win rate, nemesis bot, best clear ticks)
- `arena` — switch back to the live arena view
- `records` — (stdio) print full JSON record (`app_result`, `overlay`, `history`)
- `help` / `?` — show command summary
- `wipe` — hard reset to `init(seed)`

## Example Bot Scripts

**Hunter** (balanced scan-and-fire push):

```text
SCAN;IF_SEEN FIRE E;MOVE E;SCAN;IF_SEEN FIRE E;SHIELD;HACK;FIRE E
```

**Fortress** (shield-heavy turret):

```text
SHIELD;SCAN;IF_SEEN FIRE E;HACK;SHIELD;FIRE E;SCAN;IF_SEEN FIRE S
```

**Hacker** (relay rush):

```text
MOVE E;MOVE E;MOVE E;HACK;SHIELD;SCAN;IF_SEEN FIRE E;MOVE N;HACK;MOVE S;MOVE S;HACK
```

**Swarmer** (aggressive rapid fire):

```text
MOVE E;FIRE E;MOVE E;FIRE E;HACK;MOVE N;FIRE E;MOVE S;FIRE E
```

## AI Rival Tiers

1. **Tier 1 — RelayScout** (1 bot, HP 6)
2. **Tier 2 — Gatekeeper** (1 bot, HP 8)
3. **Tier 3 — CipherNode** (2 bots, HP 7 each)
4. **Tier 4 — SentinelPair** (2 bots, HP 9 each)
5. **Tier 5 — ApexCluster** (3 bots, HP 8 each)

## Verification

```sh
# Run the 42 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash web/build.sh
python3 -I ../../scripts/roc_app_census.py --check --app core-arena
```
## Manifest contract (`app.toml`)
- **ID / Version / Genres**: `core-arena` (`0.1.0`) — *Core Arena* (`primary_genre = "programming"`, `genres = ["programming", "bot-wars", "cybersecurity"]`)
- **Program entrypoint**: `kind = "roc-world"`, `source = "program/"`
- **Web interface**: `mode = "adapter"`, `route = "/core-arena"`, `wasm_bundle = "web/core-arena-web.wasm"`
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & mode**: `default_surface = "text"`, `line_mode = true`
- **Purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (note: `game/Game.roc` `wants` currently returns empty subscriptions and requests; graph overlay/record labels are serialized purely in `records`)
- **Snapshots**: `snapshot` / `restore` serialize and replay pipe-delimited `CA1|<seed>[|<cmd>...]` command logs
## Build and test
From `pkgs/id/apps/core-arena` inside `nix develop ./pkgs/id`:
Note: `program/main.roc` and `stdio/main.roc` are present, while only `web/build.sh` is currently checked in (`program/build.sh` and `stdio/build.sh` are not yet present).

## Engine Limits, Wants & Manifest

`game/Game.roc` gives the player bot `10` HP (`player_max_hp = 10`), caps scripts at `16` instructions (`max_script_len = 16`), caps matches at `40` ticks (`max_ticks = 40`), clamps `replay tick <n>` to the overlay duration, and returns `{"v":1,"subscribe":[],"requests":[]}` from `wants` (no live subscriptions or runtime capability requests).

`app.toml` declares app ID `core-arena` (`version = "0.1.0"`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/core-arena` (`mode = "adapter"`, `wasm_bundle = "web/core-arena-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Source layout: `game/` (`Game.roc`, `main.roc`), `program/` (`main.roc`), `stdio/` (`main.roc`), and `web/` (`main.roc`, `build.sh`).
