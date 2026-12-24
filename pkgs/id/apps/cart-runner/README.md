# Cart Runner

A deterministic, pure integer fixed-tick fantasy-console runner built on `id-rng`, `RocJson`, `Screen`, `id-midway-kit` (`HistorySave`), and `id-graph` (`RunGraph` + `Backup` `id.backup/v2`).

## Controls

- `jump` (`j` / `w` / `x`) — leap over low (`#`) and double obstacles.
- `slide` (`s`) — duck under high obstacles.
- `tick` (or `{"cap":"time.tick"}`) — advance one deterministic tick. The clock asks for one every 120 ms at speed level 1, and 15 ms sooner at each level up to 75 ms.
- `reset` (`r` / `restart`) — start a fresh run while preserving `best_score`.

## Features

- 4-color fantasy-console palette HUD showing score, coins (`*`), speed level (`1–4`), boost shield (`+`), and high score.
- Low, high, and double obstacles with collision shielding when a boost is active.
- Replay-hash-verified JSON snapshots (`v:1` with `h`), `HistorySave` compatibility, and `RunGraph`/`id.backup/v2` records.

## Hosts and checks

Supports the eight platforms declared in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cart-runner-web.wasm"`, `purity = "pure"`, and `permissions = []`.

From `pkgs/id/apps/cart-runner`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
