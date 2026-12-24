# Hnefatafl

The Viking siege game on the 11 by 11 Fetlar board, for two players on one board. The attackers (`A`, 24 pieces) move first and try to capture the king (`K`). The defenders (`D`, 12 pieces) try to bring the king to one of the four corners. Empty squares are `.`.

Every piece moves like a rook, any clear number of squares along a row or a column. Only the king may stop on the throne (the centre square) or a corner.

- **Captures:** moving a piece so that an enemy soldier sits between it and another piece of its own side, a corner or the empty throne captures that soldier. A piece that moves between two enemies is safe. The king can help the defenders capture.
- **The king:** he is captured when attackers close all four sides, or three sides and the empty throne. He cannot be captured on the board's edge.
- **Winning:** the defenders win when the king reaches a corner, and the attackers win by capturing him. A side left with no legal move loses.

Type a move as two squares, with files `a` to `k` (case-insensitive) and ranks `1` to `11` counted from the bottom, such as `f10 e10` or `f10-e10` (spaces and hyphens are ignored). The board shows the ranks on the left and the files underneath. JSON events of the form `{"kind":"move","from":16,"to":15}` with row-major indices also work, and `reset` starts again.

## Wants, records, and snapshots

Implemented in `game/Game.roc`:

- **`wants`**: returns `"{}"` (no host subscriptions or capability requests).
- **`records`**: emits JSON with `board` (121-cell string), `turn` (`"attackers"` | `"defenders"`), `phase` (`"playing"` | `"finished"`), `winner` (`""` | `"attackers"` | `"defenders"`), `plies`, `attackers` (count), `defenders` (count), and `king` (square name such as `"f6"`).
- **`snapshot` / `restore`**: emits version-1 JSON with `version` (`1`), `board`, `seed`, `turn`, `phase`, `winner`, and `plies`. `restore` validates board length/cells, single king, `turn`, and legal `playing` / `finished` invariants, falling back to `init(0)` on invalid input.

## Manifest and build

Declared in `app.toml`:

- **App metadata:** `id = "hnefatafl"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`
- **Program & web adapter:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/hnefatafl"`, `wasm_bundle = "web/hnefatafl-web.wasm"`
- **Platforms & capabilities:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

The game runs on `roc-world` (`program/main.roc`), in the browser (`roc-web-wasm`, `web/main.roc`), in the terminal (`roc-stdio`, `stdio/main.roc`, where `records` prints the state), and through the gateway targets (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). Run the 29 inline `expect` rules oracles, builds, and the browser check with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hnefatafl/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hnefatafl/stdio/build.sh
node pkgs/id/apps/hnefatafl/test-web.mjs   # after bash pkgs/id/apps/hnefatafl/web/build.sh
```
