# Vaultbreak

A dual-phase cyber-heist and counter-hack game over deterministic security vault graphs, written in pure Roc and built on three shared packages:

- `pkgs/id/packages/id-pathfinding/` (`GridPath`) — Architect Mode anti-cheat solvability verification (`GridPath.shortest`) rejecting sealed or unreachable custom vaults.
- `pkgs/id/packages/id-spatial/` (`GridLine`, `Visibility`, `FieldOfView`, `Fog`) — radial FOV visibility scans, `pulse` reveal (`r=6`), fog-of-war exploration memory, and ICE line-of-sight detection.
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — simultaneous multi-attempt ghost replay timeline, playhead seeking, and prior bust (`X`) marker projection.

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 columns) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Vault Symbols

```text
@ runner     C cloaked     # firewall wall   . floor    ? unseen fog
E entry      V core vault  S sensor (-3t)    s off-sensor
I patrol ICE               R relay (+4t)     r off-relay
g replay ghost path        X prior bust marker (id-replay-overlay)
```

## Controls

### Breach Mode (default)

| Command                               | Effect                                                                                                                                              |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `w/a/s/d/e` / `move <n\|s\|e\|w>`     | Move one cardinal cell (costs 1 trace; uncloaked active `S` costs 3 trace)                                                                          |
| `pulse` / `f`                         | Expand `id-spatial` FOV scan to radius 6 for this turn (costs 1 trace, no score)                                                                    |
| `hack` / `x`                          | Interact with adjacent/current target: `V` Core (extract & clear), `I` ICE (disable, +50), `S` Sensor (disable, +25), `R` Relay (+4 net trace, +35) |
| `cloak` / `z`                         | Engage 2-turn stealth (ignores sensors & ICE detection; 2 charges per vault)                                                                        |
| `wait` / `.`                          | Wait 1 turn while ICE patrols and trace counts down                                                                                                 |
| `overlay [on\|off\|<tick>]`           | Toggle multi-replay ghost overlay (`g`) and bust markers (`X`), or seek playhead                                                                    |
| `retry`                               | Record active/failed attempt to `id-replay-overlay` and restart vault with ghosts visible; after a bust, +2 trace relief (cap +6)                   |
| `next` / `vault <1\|2\|3\|4\|custom>` | Advance only after clearing; vaults unlock in order (locked vaults refuse). Clearing all 4 then `next` starts a tighter-trace cycle                 |

Every view ends with a state-aware `Buttons:` row listing exact commands
the default-controls deck can send verbatim, only actions valid right now
(e.g. `Buttons: s | d | pulse | cloak | wait | help` at spawn; `hack`
appears only beside a target, `publish` only for a valid vault, `next`
only after a clear). Pointer clicks on that row record on the snapshot
tape as the equivalent typed command. The header always shows `GOAL:`,
`DANGER:`, score and grade (F/E/D/C/B/A, S at 1050+ with the win).

### Architect Mode (`mode build`)

| Command                                                      | Effect                                                                                                                     |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| `mode build` / `build`                                       | Enter Architect Mode to design the custom 11x7 security vault                                                              |
| `set <x> <y> <wall\|floor\|sensor\|ice\|relay\|core\|entry>` | Place tile or patrol ICE (re-validates via `GridPath.shortest`)                                                            |
| `validate`                                                   | Run `id-pathfinding` solvability check and update `valid_vault`                                                            |
| `publish`                                                    | Publish custom vault (rejected if sealed/unsolvable or trivial: core path < 6 steps; +40 score only on first-ever publish) |
| `preset <1\|2\|3\|4>`                                        | Copy a preset vault blueprint into Architect Mode                                                                          |
| `mode breach` / `custom`                                     | Return to Breach Mode or launch the published custom vault                                                                 |

### System

| Command          | Effect                                                                                                   |
| ---------------- | -------------------------------------------------------------------------------------------------------- |
| `seed <n>`       | Re-initialize deterministically with seed `n % 1000000`; seed shifts ICE patrol phase (`seed % 3` steps) |
| `graph`          | Toggle `id.vaultbreak/v1:...` graph triples view                                                         |
| `legend` / `map` | Toggle symbol legend                                                                                     |
| `records`        | Toggle raw JSON export (`stdio_program` and `view`)                                                      |
| `reset`          | Reset session for current seed                                                                           |
| `help` / `?`     | Toggle command help                                                                                      |

## Presets (4 Escalating Vaults + Custom)

1. **Cold Node** (`cold-node`, trace 20) — 1 patrol ICE, 1 sensor, 1 relay.
2. **Mirror Gate** (`mirror-gate`, trace 22) — 2 patrol ICE, 2 sensors, 1 relay.
3. **Ghost Ring** (`ghost-ring`, trace 24) — 2 patrol ICE, 2 sensors, 2 relays.
4. **Citadel Core** (`citadel-core`, trace 26) — 3 patrol ICE, 3 sensors, 2 relays.
5. **Custom Vault** (`custom`) — Player-designed via Architect Mode, validated by `id-pathfinding`.

Scoring: core extract `100 + 10 x trace left` (custom flat 50, once per
vault), ICE +50 / sensor +25 / relay +35 — each node pays once ever, so
retry/next/reload cannot farm it. A bust costs 25 pts; retry after a bust
gains +2 trace relief (cap +6). Junk or extra-arg commands are loud
`ERROR:` notices with no state change.

## Export & Save Schemas

### `records` JSON

Emits a single compact JSON object containing:

- `app_id`: `"vaultbreak"`
- `seed`, `mode`, `phase`, `vault_index`, `vault_name`, `vaults_cleared`, `trace_left`, `valid_vault`, `path_len`, `visible_tiles`, `explored_tiles`, `cloak_turns`, `busts`, `score`, `grade`, `cycle`, `relief`
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples under `id.vaultbreak/v1:...` (`runner`, `vault:<slug>`, `custom`, `replay:<n>`, `event:<n>`)
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `VB1:<seed>:<count>:<tape>` (semicolon-separated command log).
`restore` strictly validates the `VB1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays from `init(seed)`, confirms `snapshot(replayed) == raw`, and checks the replayed state is within reachable bounds. Legacy `VB1` tapes replay under current rules (locked/farming moves in old tapes now refuse). Any malformed or tampered snapshot falls back cleanly to `init(0)`.

## Verification

From the repository root (remote CI is the supported verification path; `roc test` runs the 55 inline `expect` checks in `game/Game.roc`):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/vaultbreak/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/vaultbreak/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/vaultbreak/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/vaultbreak/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app vaultbreak
```

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/vaultbreak/app.toml` (`id = "vaultbreak"`, `name = "Vaultbreak"`, `version = "0.1.0"`, `primary_genre = "stealth-puzzle"`, `genres = ["stealth-puzzle", "strategy", "cyberpunk"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/vaultbreak"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/vaultbreak-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc:1704` emits `wants = |_m| "{}"` with zero runtime host subscriptions or capability requests, `layout` delegates directly to `view`, and graph triples are emitted passively in `records` JSON under `graph_records` — note the manifest contract tension between `purity = "pure"` + non-empty `permissions` and empty `wants`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (55 `expect` checks via `nix develop ./pkgs/id --command roc test pkgs/id/apps/vaultbreak/game/main.roc`)
