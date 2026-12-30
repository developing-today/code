# Asteroids flight and collision model

The old fire command selected the largest object in the arena without checking
its position. Replace that shortcut with a simulation in the shared Roc game.
The host advances fixed steps every 33 ms and supplies key presses. Rendering
and input use the same records on the web and in Android's bundled edition.

Projectiles inherit ship velocity and expire. Test each against the relative
motion of the nearest wrapped copy of each rock, selecting the first contact.
A volley can only hit each original rock once. Fragments become targets on
the next tick. The ship uses the same collision rule. All geometry uses
integers so a replay or checkpoint restores the same score and motion.

**Verified when** the Roc expectations show that a sideways shot misses,
a direct shot splits its target, a fast shot cannot tunnel through a small rock,
wrapping and respawn work, and a checkpoint resumes an in-flight shot. The
browser scenario must also show continuous movement and aim-dependent results.

## Implementation Sync (`app.toml` & `game/Game.roc`)

- **Manifest & platforms ([`app.toml`](../../app.toml))**: `id = "asteroids"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/asteroids"`, `wasm_bundle = "web/asteroids-web.wasm"`, `default_surface = "screen"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`. Supports all 8 Roc platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), not only web and Android.
- **Host ABI & WANTS ([`game/Game.roc`](../../game/Game.roc))**: `wants` (`game/Game.roc:1287-1288`) subscribes to `time.tick:33` (`{"v":1,"subscribe":["time.tick:33"],"requests":[]}`), conforming to [`roc-world/ABI.md`](../../../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../../../crates/id-caps/WANTS_PROTOCOL.md).
- **UFO saucers & scoring ([`game/Game.roc`](../../game/Game.roc))**: In addition to rock splitting (`20`/`50`/`100` pts, extra ship every `10000` pts), UFO saucers (`large` `200` pts / `small` `1000` pts) spawn from `ticks >= 180`, leave after one arena crossing, and use the same integer `contact_circle` collision check (`game/Game.roc:642-648, 740-829, 1092`).
- **Scheduled CI & governance**: Tracked in [`doc/fleet-schedule-registry.md`](../../../../../../doc/fleet-schedule-registry.md) via [`.github/workflows/id-roc-game.yml`](../../../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`) and [`.github/workflows/id-check.yml`](../../../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`); patch-series handoff follows [`doc/living/patch-series-exchange.md`](../../../../../../doc/living/patch-series-exchange.md).
