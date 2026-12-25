# Knight's Tour

Move a knight in L-steps (two squares in one direction, one to the side) so it visits every square of the board exactly once. Boards are 8×8 by default, with 6×6 and 5×5 options.

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Route:** `knight-tour` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/knight-tour`)
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `text`, `line_mode = true`
- **WASM bundle:** `web/knight-tour-web.wasm`
- **Purity / Permissions:** `pure`, `permissions = []` (`game/Game.roc` returns `wants` as `{"v":1,"subscribe":[],"requests":[]}` and includes 13 inline `expect` checks)

## Play

- The knight starts on a seeded square (`seed % (size * size)`); visited squares show their move number.
- Send two 0-based digits `rc` (row `0..size-1` and column `0..size-1`, e.g., `00` for top-left or `12` for row 1, col 2) to move the knight there. Moves that are not an L-step away, or that land on a visited square, are rejected without changing the state.
- `hint` toggles a Warnsdorff hint: the legal move with the fewest onward moves (ties go to the lowest square index).
- If no legal move remains before the board is full, the position is a dead end — `undo` takes back the last move (no-op at the starting square), and `reset` restarts from the current board size and seed.
- `size 5`, `size 6`, or `size 8` starts a fresh tour on that board. Visiting every square wins.

## State, Records & Portability

- This solo game has no timer or network seats.
- `records` emits JSON containing `visited`, `size`, and `app_result` (`app_id: "knight-tour"`, `result_kind: "completion"`, `players: ["rider"]`, `outcome: "in_progress" | "dead_end" | "tour_complete"`, and `summary`).
- `snapshot` encodes the state as `K1<size>:<seed>:<moves>`, where `<moves>` is a concatenation of zero-padded 2-digit decimal flat cell indices (`row * size + col`, 0-based) for each move after the start square.
- `restore` validates the `K1` prefix, board size (`5`, `6`, or `8`) and seed, replays every move, and verifies the canonical encoding; any invalid payload falls back to `init(0)` (seed `0` on an 8×8 board).

## Build and Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/knight-tour/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/stdio/build.sh
```

Arcade pass (lane RJ): board marks the knight (K) and legal moves (*), legal moves listed as buttons, `go` plays the Warnsdorff hint, score is 10 pts per square (in view and records), and `next` after a win/dead end starts a new seed at the same size. Snapshots are K2 and now preserve the hint toggle (K1 saves still restore).
