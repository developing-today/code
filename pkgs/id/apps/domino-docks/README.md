# Domino Docks

Choose two edge-adjacent crates and claim them with a single domino. Each crate pays its face value. Matching colors earn four extra points. For example two fours pay 12. Screen brackets show the pair and the preview below the board gives its entire value.

W and S jump eight choices at a time. A and D wrap around the legal pairs one by one. Every move removes two crates. Isolated crates stay on the dock when the last pair disappears. The richest player wins, with a draw for a shared lead.

The seed shifts the cargo layout. Easy takes a seeded legal placement. Normal seeks the biggest immediate return. Hard also looks ahead to reduce the best pair available to the next player.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. Enter `reset` to start over with the original seed.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Platforms and build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` at route `/domino-docks` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`), and `wasm_bundle = "web/domino-docks-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 7 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button controls (`left/right/up/down/play/hint/auto/next`) mirror WASD/X; `hint` jumps to the richest pair and `next` starts a fresh match keeping seats and level.
