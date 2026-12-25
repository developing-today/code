# Bellhop Peak

Ring five mountain bells before the surf takes your three lives. Aim the courier (`@`) at the next bell (`*`), then press **x** or **w** to launch. **a** and **d** set a persistent heading. **s** cuts horizontal motion even in midair. You can take your time aiming on a ledge.

Each 320 ms tick carries you one column in your heading. Rise three steps and then fall until you catch a roof. The first two bells accept a landing anywhere on their roofs. Upper spires are one column wide, so count steps and brake early. Missing the towers costs a life and returns you to your highest bell. A lower landing keeps your progress.

The line host can send `tick` manually. Try `d x tick tick tick tick` one command per line to reach the first roof. Use `reset` for a fresh run. The same Roc game package renders, scores, and restores mid-jump saves across hosts (`purity = "impure"`, `permissions = ["time.tick"]`).

## Manifest and hosts

Declared in [`app.toml`](app.toml):

- **App ID / version**: `bellhop-peak` (`0.1.0`)
- **Web route**: `/bellhop-peak` (`mode = "adapter"`, `wasm_bundle = "web/bellhop-peak-web.wasm"`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`)
- **Purity and permissions**: `purity = "impure"`, `permissions = ["time.tick"]`

## Commands and host contract

- **Gameplay**: `a` (aim `<`), `d` (aim `>`), `s` (brake `|`), `x` or `w` (launch when `frame == 0`), `p`/`pause`/`resume` (toggle pause), `help`/`?` (toggle controls help), `tick` (advance one 320 ms step), `reset` (reinitialize to `init(0)`). The game also accepts JSON capability events `{"cap":"time.tick",...}` up to 512 UTF-8 bytes.
- **Stdio inspection**: `records` in `stdio/main.roc` switches the view to `Game.program.records` JSON until the next input line.
- **Capabilities (`wants`)**: Returns `{"v":1,"subscribe":["time.tick:..."],"requests":[]}` while a run is active and unpaused, and `{}` when paused, won (`bells == 5`), or lost (`lives == 0`).
- **Records (`records`)**: Emits JSON with `bells`, `lives`, `paused`, and `app_result` (`app_id: "bellhop-peak"`, `result_kind: "completion"`, `players: ["courier"]`, `score`, `outcome` in `in_progress` | `won` | `lost`, and `summary`).
- **Snapshots (`snapshot` / `restore`)**: Serializes `v:2` JSON (with `"paused":true` when paused, at most 260 UTF-8 bytes) and still restores legacy `v:1` snapshots. `restore` strictly validates boolean `"paused"`, bounds, and canonical round-trip equality against `snapshot`, falling back to `init(0)` on invalid input.

## Build and test

Run from `pkgs/id/apps/bellhop-peak` in the pinned ID build environment (14 `expect` tests in `game/Game.roc`):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
