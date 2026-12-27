# Orbit Arcade

A platform-agnostic Roc deterministic arcade simulation with manual lockstep ticks, idempotent `QueueControls`/`Redeliver` folding, and presentation-only `RenderFrames`.

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`
- `roc-stdio` line target: `stdio/main.roc`

When a host serves Orbit as a shared session, the app manifest advises
WebSocket over polling for prompt tick updates. Its player-driven,
manual lockstep does not declare a fixed tick rate, RTT target, or
minimum carrier tier. The advisory does not change line-mode play.
