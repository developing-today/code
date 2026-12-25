# Knight's Tour

Move a knight in L-steps (two squares in one direction, one to the side) so it visits every square of the board exactly once. Boards are 8×8 by default, with 6×6 and 5×5 options.

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Route:** `knight-tour` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/knight-tour`)
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `text`, `line_mode = true`
- **WASM bundle:** `web/knight-tour-web.wasm`
- **Purity / Permissions:** `pure`, `permissions = []` (`game/Game.roc` returns `wants` as `{"v":1,"subscribe":[],"requests":[]}` and includes 25 inline `expect` checks)

## Play

Goal: visit every square exactly once. A dead end (no legal move before the board is full) loses that board's points.

- The knight starts on a seeded square (`seed % (size * size)`); visited squares show their move number, legal moves are starred and listed as `[rc]` buttons.
- Send two 0-based digits `rc` (row `0..size-1` and column `0..size-1`, e.g., `12` for row 1, col 2) to move. Illegal moves — not an L-step, already visited, off the board, or an unknown word — leave the board unchanged and explain themselves on the `Notice:` line. A `DANGER:` line warns when some (or all but one) legal moves strand the knight at once.
- Declared buttons, whose labels work as sent (case, spaces and brackets are ignored, so typed words and terminal input drive the same commands): `Buttons: [Go] [Hint] [Undo] [Next] [Reset] [Size5] [Size6] [Size8]`. Aliases include `auto`/`g`, `h`, `back`/`u`, `new`/`n`, `restart`/`r`, `small`/`medium`/`large`, `5x5`/`6x6`/`8x8`, `size 5` etc., plus `Help`.
- `Hint` toggles a Warnsdorff hint (the legal move with the fewest onward moves, ties to the lowest square); `Go` plays that move; `Undo` takes back a move. Each hint-on, `Go` and `Undo` is an assist costing 5 points, so autoplaying a tour scores less than riding it clean.
- Scoring: `10 + 5*(level-1)` points per visited square, a `250*level` completion bonus, and +100 for a tour with no assists, minus 5 per assist. `Next` after a win banks the board score, levels up and grows the board (5×5 → 6×6 → 8×8 → 8×8 at rising levels); `Next` after a dead end or mid-board (give up) starts a new square at the same level with nothing banked. `Reset` restarts the current board keeping level and banked score. `Size5`/`Size6`/`Size8` start a fresh run (level and banked score reset).

## State, Records & Portability

- This solo game has no timer or network seats.
- `records` emits JSON containing `visited`, `size`, `level`, `banked`, `assists`, `score` (banked + current board), and `app_result` (`app_id: "knight-tour"`, `result_kind: "completion"`, `players: ["rider"]`, `outcome: "in_progress" | "dead_end" | "tour_complete"`, and `summary`).
- `snapshot` encodes the state as `K3<size>:<seed>:<h?><moves>:<level>:<banked>:<assists>:<notice>`, where `<moves>` is a concatenation of zero-padded 2-digit decimal flat cell indices (`row * size + col`, 0-based) for each move after the start square, `h` marks the hint toggle, and notices never contain a colon.
- `restore` accepts K3 plus legacy `K1<size>:<seed>:<moves>` and `K2<size>:<seed>:<h?><moves>` saves (legacy boards restore at level 1 with nothing banked), validates board size (`5`, `6`, or `8`), seed and canonical numbers, replays every move, and verifies the canonical encoding; any invalid payload falls back to `init(0)` (seed `0` on an 8×8 board).

## Build and Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/knight-tour/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/stdio/build.sh
```

Arcade pass (lane RJ): board marks the knight (K) and legal moves (*), legal moves listed as buttons, `go` plays the Warnsdorff hint, score is 10 pts per square (in view and records), and `next` after a win/dead end starts a new seed at the same size. Snapshots are K2 and now preserve the hint toggle (K1 saves still restore).

Arcade pass (lane WD): declared `Buttons:` row whose capitalised labels actually work (input is normalised for case/spaces/brackets, with word aliases and `Help`), every invalid or finished-board command answers on a `Notice:` line instead of failing silently, `DANGER:` trap warnings, level ladder with banked score (win banks and grows 5→6→8, dead end/give-up banks nothing), assist penalties for Hint/Go/Undo so autoplay cannot farm a clean-tour score, and K3 snapshots carrying level/banked/assists/notice (K1/K2 saves still restore). Expects now play a full 5×5 win through `Next` and a dead-end loss through retry.
