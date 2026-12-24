# Orbit Arcade

A platform-agnostic Roc deterministic arcade simulation with manual lockstep ticks, idempotent `QueueControls`/`Redeliver` folding, and presentation-only `RenderFrames`.

- Pure game logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/orbit-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

When a host serves Orbit as a shared session, the app manifest advises
WebSocket over polling for prompt tick updates. Its player-driven,
manual lockstep does not declare a fixed tick rate, RTT target, or
minimum carrier tier. The advisory does not change line-mode play.
