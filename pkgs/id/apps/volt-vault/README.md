# Volt Vault

Cross three vault towers in 100 turns — then take **next** to escalate to bonus **Tower 4: Overload Core** (winning there offers a harder rematch). The prism (`*`) opens each exit: a locked exit shows as `h` and turns into `H` once you hold the prism (and once the Volt Core boss is cracked on Tower 4). Grab the optional spark (`+`) for a bonus and shield recharge. Three lives cover the run. Every view shows explicit **GOAL**/**DANGER** lines, a difficulty-adjusted **S–F grade** (S requires a win; losses grade too), and a state-aware `Buttons:` row whose `[labels]` are exact parser commands — only currently legal/useful actions are offered, and the game is winnable and losable by buttons alone.

## AI Enemies & Tactics

- **Vertical Sentry (`!`, stunned `o`)** — patrols across difficulty-scaled heights and telegraphs its next row in the DANGER line.
- **Spark-Drone AI (`d`, stunned `q`)** — hovers at `y=2` in patrol/alert (duck underneath or vault over!) and escalates from **patrol** to **alert** (on prism/proximity) to **chase** (actively tracking your column and swooping to `y=1` in Overload mode, Tower 4, or late Hard stages).
- **Arc-Turret AI (`T`, disabled `t`)** — guards Towers 3 and 4 at column 16, cycling through idle, telegraph, and vertical arc beam firing unless stunned by EMP or disabled via Breaker Switch.
- **Volt Core Boss (`C`)** — guards Tower 4 (`3 HP`); damage it by flipping the Breaker Switch (`breaker` on `=`) or firing EMP (`pulse`) near the Core (EMP recharges on Tower 4 after the stun window clears so the boss is clearable with 0 deaths).
- **Phase Shield (`Q`)** — arms a 1-hit barrier that parries any sentry/drone/turret zap for `+35` pts (recharges on grabbing `+` or clearing a tower with pulse saved).
- **Overload Mode (`overload`)** — risk-reward toggle: doubles pickup bonuses (`2×`) while speeding up the clock and switching the Spark-Drone into chase mode. Each toggle costs 25 debt (see below), so flipping it on only for a pickup nets nothing.
- **Breaker Switch (`=`, press `breaker`)** — on Towers 2–4, shuts down the Spark-Drone and Arc-Turret (`+40` pts and 1 Volt Core damage on Tower 4, first flip per tower only). Pickups likewise bank once per tower: dying and re-grabbing reopens the exit but pays nothing and adds no combo.

## Controls

- Move: **A**/`left`, **D**/`right`, **W**/`jump`/`up`/`space`, **S**/`wait`/`down`
- Tactics: **X**/`pulse`/`fire` (EMP stun, or mid-air **Pulse Jump**), **Q**/`shield`, **E**/`overload`, **B**/`breaker`
- UX & flow: **P**/`pause` and **Esc** toggle pause (freezing `time.tick`), **H**/`?`/`help` opens the controls & legend overlay (also freezing `time.tick`), **I**/`hint` shows a tactical tip, **V**/`skill` cycles Easy/Normal/Hard before play, **N**/`next` escalates after a win, **C**/`challenge` skips to Tower 4, **R**/`restart`/`reset` restarts, `quit` forfeits. Bracketed button labels (e.g. `[left]`) are accepted verbatim. Junk, extra-arg, and currently-illegal commands get a loud `ERROR:` notice and change no game state.

## Debt, grade, escalation

Hints (+10), Overload toggles (+25 each), restarting a started/finished run (+50), and skipping to Tower 4 via `challenge` (+300; free via `next` after a classic win) accrue **debt**, capped at 400, deducted from score, and **kept across restart/quit** — clearing a tower pays 25 back. Restarting after a loss eases difficulty one step; winning escalates (Tower 4, then harder rematches). Grades run S–F, difficulty-adjusted so Easy cannot S on a Normal line and Hard is rewarded.

## Audio & Declarative Scene

- Emits adaptive `arcade` MML music (`records.mml` / `records.music`, scaling tempo across Towers 1–3, Overload, and Tower 4 Boss), JSON-escaped SFX cues (`records.audio_cues` / `records.cues`), and a declarative 18×5 tile/entity scene (`records.scene`) for `scene-canvas.mjs`.

## Snapshots

Supports both compact canonical `VV1...` replay snapshots (classic Tower 1–3 runs with no debt) and hardened JSON `{"v":1,...}` snapshots (Tower 4, Overload, shield, breaker, pause, best score, debt, banked-pickup flags). New JSON fields are optional/defaulted, so legacy snapshots still restore; `restore()` clamps to reachable states (lives/bank/combo/parries/breaker caps, tower-gated boss/circuit/turret state, plausible-win and path-vs-turns consistency, no bank/pickups/position on a 0-turn state).

## Platforms, build, and test

Per `app.toml` (`id = "volt-vault"`, `name = "Volt Vault"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "platform", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/volt-vault"`), this app declares `purity = "impure"`, `permissions = ["time.tick"]` (`wants` at `game/Game.roc:119-129` via `RocCap.beat_subscription(active, raw_ms)`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/volt-vault-web.wasm"`, and targets `roc-world`, `roc-web-wasm`, and `roc-stdio` from the shared `game/Game.roc` package (120 inline `expect` checks):

```sh
roc test pkgs/id/apps/volt-vault/game/main.roc
bash pkgs/id/apps/volt-vault/program/build.sh
bash pkgs/id/apps/volt-vault/web/build.sh
bash pkgs/id/apps/volt-vault/stdio/build.sh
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
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`wants`, `game/Game.roc:119-129`)**: calls
  `RocCap.beat_subscription(active, raw_ms)` (`time.tick:<raw_ms>` starting
  at 600/420/300 ms for Easy/Normal/Hard, −60 ms per tower stage, −40 ms
  in Overload, 120 ms floor; `{}` when idle, paused, help open, or finished),
  conforming to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.

## Manifest Drift Audit

- **Audit Anchor:** `80265d82966c` (`origin/main`)
- **Manifest (`app.toml`):** `id = "volt-vault"`, `name = "Volt Vault"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres` = [`arcade`, `platform`, `action`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/volt-vault"`), `[platforms]` (3 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/volt-vault-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`).
- **Source Verification:** `game/Game.roc` (1837 lines) exports `program` (`L75-85`), defines `wants` (`L119-129`, `RocCap.beat_subscription(active, raw_ms)` emitting `time.tick:<raw_ms>`), and contains 120 inline `expect` assertions (`L1549-1837`). Entrypoints `program/main.roc:L10` (`Game.program`), `web/main.roc:L10` (`Game.program`), and `stdio/main.roc:L12` (`Inspect.stdio(Game.program)`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
