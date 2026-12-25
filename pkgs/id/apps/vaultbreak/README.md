# Vaultbreak

A dual-phase cyber-heist and counter-hack game over deterministic security vault graphs, written in pure Roc and built on three shared packages:

- `pkgs/id/packages/id-pathfinding/` (`GridPath`) — Architect Mode anti-cheat solvability verification (`GridPath.shortest`) rejecting sealed or unreachable custom vaults.
- `pkgs/id/packages/id-spatial/` (`GridLine`, `Visibility`, `FieldOfView`, `Fog`) — radial FOV visibility scans, `pulse` reveal (`r=6`), fog-of-war exploration memory, and ICE line-of-sight detection.
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — simultaneous multi-attempt ghost replay timeline, playhead seeking, and prior bust (`X`) marker projection.

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 columns) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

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
| `w/a/s/d/e` / `move <n\|s\|e\|w>`       | Move one cardinal cell (costs 1 trace; uncloaked active `S` costs 3 trace)                                                                          |
| `pulse` / `f`                               | Expand `id-spatial` FOV scan to radius 6 for this turn (+5 score, costs 1 trace)                                                                    |
| `hack` / `x`                                | Interact with adjacent/current target: `V` Core (extract & clear), `I` ICE (disable, +50), `S` Sensor (disable, +25), `R` Relay (+4 net trace, +35) |
| `cloak` / `z`                               | Engage 2-turn stealth (ignores sensors & ICE detection; 2 charges per vault)                                                                        |
| `wait` / `.`                          | Wait 1 turn while ICE patrols and trace counts down                                                                                                 |
| `overlay [on\|off\|<tick>]`           | Toggle multi-replay ghost overlay (`g`) and bust markers (`X`), or seek playhead                                                                    |
| `retry`                               | Record active/failed attempt to `id-replay-overlay` and restart vault with ghosts visible                                                           |
| `next` / `vault <1\|2\|3\|4\|custom>` | Advance to next vault or load a specific preset/custom vault                                                                                        |

Footer button rows are tappable/clickable in both modes:
`[<] [^] [v] [>] [Hack X] [Pulse F] [Cloak Z] [Wait] [Retry] [Next]`
in Breach, `[Validate] [Publish] [Breach]` in Architect. Button
clicks record on the snapshot tape as the equivalent typed command.

### Architect Mode (`mode build`)

| Command                                                      | Effect                                                          |
| ------------------------------------------------------------ | --------------------------------------------------------------- |
| `mode build` / `build`                                       | Enter Architect Mode to design the custom 11x7 security vault   |
| `set <x> <y> <wall\|floor\|sensor\|ice\|relay\|core\|entry>` | Place tile or patrol ICE (re-validates via `GridPath.shortest`) |
| `validate`                                                   | Run `id-pathfinding` solvability check and update `valid_vault` |
| `publish`                                                    | Publish custom vault (rejected if sealed/unsolvable!)           |
| `preset <1\|2\|3\|4>`                                        | Copy a preset vault blueprint into Architect Mode               |
| `mode breach` / `custom`                                     | Return to Breach Mode or launch the published custom vault      |

### System

| Command          | Effect                                                  |
| ---------------- | ------------------------------------------------------- |
| `seed <n>`       | Re-initialize deterministically with seed `n % 1000000` |
| `graph`          | Toggle `id.vaultbreak/v1:...` graph triples view        |
| `legend` / `map` | Toggle symbol legend                                    |
| `records`        | Toggle raw JSON export (`stdio_program` and `view`)     |
| `reset`          | Reset session for current seed                          |
| `help` / `?`     | Toggle command help                                     |

## Presets (4 Escalating Vaults + Custom)

1. **Cold Node** (`cold-node`, trace 20) — 1 patrol ICE, 1 sensor, 1 relay.
2. **Mirror Gate** (`mirror-gate`, trace 22) — 2 patrol ICE, 2 sensors, 1 relay.
3. **Ghost Ring** (`ghost-ring`, trace 24) — 2 patrol ICE, 2 sensors, 2 relays.
4. **Citadel Core** (`citadel-core`, trace 26) — 3 patrol ICE, 3 sensors, 2 relays.
5. **Custom Vault** (`custom`) — Player-designed via Architect Mode, validated by `id-pathfinding`.

## Export & Save Schemas

### `records` JSON

Emits a single compact JSON object containing:

- `app_id`: `"vaultbreak"`
- `seed`, `mode`, `phase`, `vault_index`, `vault_name`, `vaults_cleared`, `trace_left`, `valid_vault`, `path_len`, `visible_tiles`, `explored_tiles`, `cloak_turns`, `busts`, `score`
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples under `id.vaultbreak/v1:...` (`runner`, `vault:<slug>`, `custom`, `replay:<n>`, `event:<n>`)
- `app_result`: standard completion block (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` produces `VB1:<seed>:<count>:<tape>` (semicolon-separated command log).
`restore` strictly validates the `VB1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays from `init(seed)`, and confirms `snapshot(replayed) == raw`. Any malformed or tampered snapshot falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/vaultbreak/game/main.roc
roc check pkgs/id/apps/vaultbreak/program/main.roc
roc check pkgs/id/apps/vaultbreak/web/main.roc
roc check pkgs/id/apps/vaultbreak/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app vaultbreak
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/vaultbreak/app.toml` (`id = "vaultbreak"`, `version = "0.1.0"`, `route = "/vaultbreak"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/vaultbreak-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc` `wants` returns the empty v1 envelope `{"v":1,"subscribe":[],"requests":[]}`; graph triples are emitted passively in `records` JSON)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (34 `expect` checks via `roc test pkgs/id/apps/vaultbreak/game/main.roc`)
