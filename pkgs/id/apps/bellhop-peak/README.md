# Bellhop Peak

Ring five mountain bells before the surf takes your three lives. Aim the courier (`@`) at the next bell (`*`), then **Jump** to launch. **Left** and **Right** set a persistent heading. **Brake** cuts horizontal motion even in midair. You can take your time aiming on a ledge — the view always shows the goal, a hint naming the next bell's direction and distance, and the exact brake timing for a centre landing.

Each tick carries you one column in your heading, and every bell rung makes the tick faster (320 ms at the start, 20 ms faster per bell). Rise three steps and then fall until you catch a roof: a jump to the next roof lasts four horizontal steps, so head toward `*` for that many steps and then brake. The first two bells accept a landing anywhere on their roofs, but landing off-centre can leave the next bell more than four columns away — the hint then tells you to re-centre with a jump that lands back on the same ledge. Upper spires are one column wide. Centre landings are PERFECT and score 100 + 50 × your perfect streak (1250 points and grade S for a flawless climb; winning grades run S/A/B/C, losing grades D/F). Missing every roof costs a life and returns you to your highest bell. A lower landing keeps your bells but loses the streak.

The line host can send `tick` (or `step`) manually. Try `Right Jump tick tick tick tick` one command per line to reach the first roof. Use `Reset` (or `again`/`retry`/`replay`) for a fresh run. Unknown or inapplicable commands explain themselves in the notice line instead of going silent. The same Roc game package renders, scores, and restores mid-jump saves across hosts (`purity = "impure"`, `permissions = ["time.tick"]`).

## Manifest and hosts

Declared in [`app.toml`](app.toml):

- **App ID / name / version**: `id = "bellhop-peak"`, `name = "Bellhop Peak"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`
- **Program (`[program]`)**: `kind = "roc-world"`, `source = "program/"`
- **Web route**: `/bellhop-peak` (`mode = "adapter"`, `wasm_bundle = "web/bellhop-peak-web.wasm"`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`)
- **Purity and permissions**: `purity = "impure"`, `permissions = ["time.tick"]`

## Commands and host contract

- **Gameplay**: the view declares `GOAL:` and state-aware `DANGER:` lines plus a `Buttons: [...]` row — `Buttons: [Left] [Right] [Brake] [Jump] [Pause] [Help] [Reset]` in play, `Buttons: [Resume] [Reset] [Help]` while paused, `Buttons: [Reset] [Help]` when won/lost — and every label works verbatim as a command. Commands are case- and bracket-insensitive and trimmed (so `[Left]`, `left`, and `LEFT` are one command), and the same words typed in a text box or terminal work identically: `a`/`left`/`west`/`<`/`arrowleft` (aim `<`), `d`/`right`/`east`/`>`/`arrowright` (aim `>`), `s`/`brake`/`stop`/`straight`/`|`/`arrowdown` (brake), `x`/`w`/`jump`/`launch`/`leap`/`up`/`arrowup` (launch from a ledge; midair it reports you are already airborne), `p` (toggle pause), `pause`, `resume`/`unpause`, `help`/`?`/`h`/`commands` (toggle controls help), `tick`/`step` (advance one flight step; on a ledge it reports to Jump first), `reset`/`restart`/`again`/`retry`/`replay` (reinitialize to `init(0)`). Unknown commands get an explanatory notice. The game also accepts JSON capability events `{"cap":"time.tick",...}` up to 512 UTF-8 bytes.
- **Stdio inspection**: `records` in `stdio/main.roc` switches the view to `Game.program.records` JSON until the next input line.
- **Capabilities (`wants`)**: Returns `{"v":1,"subscribe":["time.tick:..."],"requests":[]}` only while airborne and unpaused, with the interval shrinking 20 ms per bell rung (320 ms down to 240 ms at four bells); `{}` on a ledge (where a tick does nothing), when paused, won (`bells == 5`), or lost (`lives == 0`).
- **Records (`records`)**: Emits JSON with `bells`, `lives`, `paused`, `grade` (`S`/`A`/`B`/`C` for a win by score, `D`/`F` for a loss, `-` in progress), and `app_result` (`app_id: "bellhop-peak"`, `result_kind: "completion"`, `players: ["courier"]`, `score`, `outcome` in `in_progress` | `won` | `lost`, and `summary`, which includes the grade once the run ends).
- **Snapshots (`snapshot` / `restore`)**: Serializes `v:2` JSON (with `"paused":true` when paused, at most 260 UTF-8 bytes) and still restores legacy `v:1` snapshots. `restore` strictly validates boolean `"paused"`, bounds, reachable score/streak for the bells rung (a win must score 800–1250 with streak ≥ 1; legacy v1 saves carry neither field and restore as before), a game-generated notice, and canonical round-trip equality against `snapshot`, falling back to `init(0)` on invalid or forged input.

## Host ABI & Platform Contracts

- **Host ABI specifications:** `program/main.roc` (`line 10`: `program = Game.program`, exporting the 8-field record at `game/Game.roc:23-33`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md), [`platform.roc`](../../examples/roc-world/platform.roc)); `web/main.roc` (`line 10`: `program = Game.program`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md), [`platform.roc`](../../examples/roc-web-wasm/platform.roc)); `stdio/main.roc` (`line 12`: `program = Inspect.stdio(Game.program)`) wraps `Game.program` via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) for the native 3-callback `roc-stdio` host ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Capability wants contract:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — `game/Game.roc:331-333` returns `{"v":1,"subscribe":["time.tick:${tick_ms(m).to_str()}"],"requests":[]}` only while airborne and unpaused (and `"{}"` on a ledge, paused, won, or lost), matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are zero-argument wrappers (exiting with status `2` on unexpected arguments) that delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Build and test

Run from `pkgs/id/apps/bellhop-peak` in the pinned ID build environment (26 `expect` tests in `game/Game.roc`, including button-label/word-alias play to both a win and a loss, invalid-input feedback, hint/grade checks, and legacy snapshot restore):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T16:21:59Z` (`2027-01-01T10:21:59-06:00`)
- **Base commit:** `ff902bcb0a818d2a952c8e611d06f28dddc0c4eb`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T16:21:59Z|2027-01-01T10:21:59-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "bellhop-peak"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/bellhop-peak"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bellhop-peak-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Static source verification:** 26 inline `expect` declarations in `game/Game.roc`; `wants` at lines `332-333` matches `wants = |m|` returning `{"v":1,"subscribe":["time.tick:..."],"requests":[]}` only while airborne and unpaused (`"{}"` otherwise). Not compiled by producer (`compiled_by_producer: false`).
