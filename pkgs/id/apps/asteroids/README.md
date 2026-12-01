# Asteroids

A platform-agnostic Roc Asteroids arcade game built on deterministic fixed-point integer physics (zero floating-point state).
Features 16-heading integer thrust/rotation, toroidal arena wraparound (`4000x2000`), hyperspace jump (`h`), and large -> medium -> small asteroid splitting.

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`
