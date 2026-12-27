# Domino Docks

Choose two edge-adjacent crates and claim them with a single domino. Each crate pays its face value. Matching colors earn four extra points. For example two fours pay 12. Screen brackets show the pair and the preview below the board gives its entire value, the richest pair still on the dock, and the best reply the next seat would get if you play the selection — flagged `DANGER` when that reply is worth 10 or more. The header names the phase (Opening, Mid-dock, Closing dock, Endgame) with the pairs and crates left, and the line under the scores names the leader and the last domino taken, so the squeeze tightens visibly as the dock empties.

W and S jump eight choices at a time. A and D wrap around the legal pairs one by one. Every move removes two crates. Isolated crates stay on the dock when the last pair disappears. The richest player wins, with a draw for a shared lead.

The seed shifts the cargo layout. Easy takes a seeded legal placement. Normal seeks the biggest immediate return. Hard also looks ahead to reduce the best pair available to the next player.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, W/S skip eight, X plays the selection, and H jumps to the richest pair. B (`auto`) and C (`cpu`) both let the computer play whichever seat is to move, on hosts without automatic play. Enter `reset` to replay the original seed, or `next` after a finished match for the next seed; both keep the configured seats and level. With one human the result is called as `YOU WIN`, `YOU LOSE` or `DRAW`.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Platforms and build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` at route `/domino-docks` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`), and `wasm_bundle = "web/domino-docks-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 13 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button controls (`left/right/up/down/play/hint/auto/cpu/humans/level/next/reset`) mirror WASD/X/B/C/U/V/N, in lower case, capitalised (`Play`, `Cpu`, `Reset`) or upper case, so the button deck, text box and Quake terminal all drive the same moves. The button row in the view only declares controls that work in the current state: setup adds `[Humans] [Level]`, a CPU turn offers `[Cpu] [Auto] [Reset]`, and a finished match offers `[Next] [Reset]`.
