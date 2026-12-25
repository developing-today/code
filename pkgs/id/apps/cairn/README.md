# Cairn

A two-player hotseat game about height and control. Share the cursor and take six turns each. X starts. The board shows the top colour and height of every cairn. A height-three summit is permanent.

- **WASD** moves one square per key.
- **X** adds one stone to empty land or your own pile. To take an opponent's pile, use **X** with a friendly neighbour at least as high as the target. Only horizontal or vertical neighbours count. The new stone gives you the entire stack.
- **Z** adds two stones at once. Each side can do this once on an empty square or their own single stone. Doubles cannot capture.
- Send `reset` to start a new match. Each host sends one lower-case command per event.

You score the height of every pile you control. The tallest **total** in each row and column earns two more points. Markers on the right and bottom show who holds each line. Tied lines pay neither player. The higher score after twelve turns wins. Equal scores draw.

Try `zsxwxsxwdxsaxwdxsxwxsxwdxsax` for a complete match. X earns 11 and O earns 8. Snapshots replay at most 12 moves and preserve the shared cursor.

## Platforms and build

`app.toml` declares app ID `cairn` (`name = "Cairn"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cairn` (`mode = "adapter"`, `wasm_bundle = "web/cairn-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). `game/Game.roc` emits `wants = |_m| "{}"` and carries 14 inline `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Solo by default: the CPU plays O (best score-swing build, doubles included); `c` toggles 2P hotseat. Buttons/words (`[build]`, `[double]`, `[undo]`, `[cpu]`) canonicalise to keys; undo removes a full round vs the CPU; `next` rematches after a result. Snapshots are C2 with the CPU flag; C1 snapshots still restore as hotseat.
