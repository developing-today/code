# Volt Vault

Cross three vault towers in 100 turns — then press **N** or **C** to challenge bonus **Tower 4: Overload Core**! The prism (`*`) opens each exit: a locked exit shows as `h` and turns into `H` once you hold the prism (and once the Volt Core boss is cracked on Tower 4). Grab the optional spark (`+`) for a bonus and shield recharge. Three lives cover the run.

## AI Enemies & Tactics

- **Vertical Sentry (`!`, stunned `o`)** — patrols column 9 across difficulty-scaled heights (Easy 1–4, Normal 1–3, Hard 1–2) and telegraphs its next row (`Sentry 2->3`).
- **Spark-Drone AI (`d`, stunned `q`)** — hovers at `y=2` in patrol/alert (duck underneath or vault over!) and escalates from **patrol** to **alert** (on prism/proximity) to **chase** (actively tracking your column and swooping to `y=1` in Overload mode, Tower 4, or late Hard stages).
- **Arc-Turret AI (`T`, disabled `t`)** — guards Towers 3 and 4 at column 16, cycling through idle, telegraph, and vertical arc beam firing unless stunned by EMP or disabled via Breaker Switch.
- **Volt Core Boss (`C`)** — guards Tower 4 (`3 HP`); damage it by flipping the Breaker Switch (`B` on `=`) or firing EMP (`X`) near the Core (`x >= 11`, EMP recharges on Tower 4 after the stun window clears so the boss is clearable with 0 deaths).
- **Phase Shield (`Q`)** — arms a 1-hit barrier that parries any sentry/drone/turret zap for `+35` pts (recharges on grabbing `+` or clearing a tower with pulse saved).
- **Overload Mode (`E`)** — risk-reward toggle: doubles pickup bonuses (`2×`) while speeding up the clock and switching the Spark-Drone into chase mode.
- **Breaker Switch (`=`, press `B`)** — on Towers 2–4, shuts down the Spark-Drone and Arc-Turret (`+40` pts, and deals 1 damage to the Volt Core on Tower 4).

## Controls

- Move: **A**/`left`, **D**/`right`, **W**/`jump`/`up`/`space`, **S**/`wait`/`down`
- Tactics: **X**/`pulse`/`fire` (EMP stun, or mid-air **Pulse Jump**), **Q**/`shield`, **E**/`overload`, **B**/`breaker`
- UX & flow: **P**/`pause` and **Esc** toggle pause (freezing `time.tick`), **H**/`?`/`help` opens the controls & legend overlay (also freezing `time.tick`), **I**/`hint` shows a tactical tip, **V**/`skill` cycles Easy/Normal/Hard before play, **N**/`next` or **C**/`challenge` enters Tower 4 Overload Core, **R**/`restart`/`reset` restarts keeping chosen difficulty.

## Audio & Declarative Scene

- Emits adaptive `arcade` MML music (`records.mml` / `records.music`, scaling tempo across Towers 1–3, Overload, and Tower 4 Boss), JSON-escaped SFX cues (`records.audio_cues` / `records.cues`), and a declarative 18×5 tile/entity scene (`records.scene`) for `scene-canvas.mjs`.

## Snapshots

Supports both compact canonical `VV1...` replay snapshots (classic Tower 1–3 runs) and hardened JSON `{"v":1,...}` snapshots (Tower 4, Overload, shield, breaker, pause, best score) with overflow-safe bounded `restore()`.

## Platforms, build, and test

Per `app.toml` (`id = "volt-vault"`, `name = "Volt Vault"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "platform", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/volt-vault"`), this app declares `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/volt-vault-web.wasm"`, and targets `roc-world`, `roc-web-wasm`, and `roc-stdio` from the shared `game/Game.roc` package:

```sh
roc test pkgs/id/apps/volt-vault/game/main.roc   # 303 tests passed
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
