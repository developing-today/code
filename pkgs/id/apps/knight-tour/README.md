# Knight's Tour

Move a knight in L-steps (two squares in one direction, one to the side) so it visits every square of the board exactly once. Boards are 8×8 by default, with 6×6 and 5×5 options.

## Host ABI & Platform Contracts

From `app.toml` and `game/Game.roc`:

- **App metadata:** `id = "knight-tour"`, `name = "Knight's Tour"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/knight-tour"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/knight-tour-web.wasm"`
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []`; `game/Game.roc` (33 inline `expect` checks) exports `program = { init, update, view, layout, records, wants, snapshot, restore }` with `wants = |_m| "{}"` at `game/Game.roc:78`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/knight-tour-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Inspect.stdio(Game.program)` via `id-midway-kit`
- **Build scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`.

## Play

Goal: visit every square exactly once. A dead end (no legal move before the board is full) loses that board's points at once and grades F.

- The knight starts on a seeded square (`seed % (size * size)`); visited squares show their move number and legal moves are starred. The next board's seed is mixed from the current one rather than incremented, so start squares do not walk predictably across the board.
- Send two 0-based digits `rc` (row `0..size-1` and column `0..size-1`, e.g., `12` for row 1, col 2) to move. Illegal moves — not an L-step, already visited, off the board, or an unknown word — leave the board unchanged and explain themselves on the `Notice:` line. Junk input, single letters included, never mutates the board.
- The `Buttons:` row is state-aware and every bracketed word is a command that works right now, verbatim (case, spaces and brackets are ignored, so typed words and terminal input drive the same commands): legal-move buttons first, then `[Go] [Hint]` only while a move exists and `[Undo]` only once a move can be taken back, plus `[Next] [Reset] [Size5] [Size6] [Size8]`. Word aliases include `auto`, `back`, `new`, `restart`, `small`/`medium`/`large`, `5x5`/`6x6`/`8x8`, `size 5` etc., plus `Help`.
- `Hint` reveals a suggested move (and any trap warning) for the current position only — moving or undoing spends it. `Go` plays the suggested move; `Undo` takes back a move. Each hint, `Go`, `Undo` and `Reset` of a touched board is an assist costing 5 points, and unpaid assists carry across `Reset` and an unbanked `Next` (giving up adds five more), so a tour learned with help cannot be replayed as a clean one and an assist debt cannot be shed at zero score.
- Scoring: `10 + 5*(level-1)` points per visited square, a `250*level` completion bonus, and +100 for a tour with no assists, minus 5 per assist. A finished board grades S (clean win), A–E (assisted win, by assist count) or F (dead end). `Next` after a win banks the board score, clears the assists, levels up and grows the board (5×5 → 6×6 → 8×8 → 8×8 at rising levels); `Next` after a dead end or mid-board (give up) starts a new square at the same level with nothing banked. `Reset` restarts the current board keeping level and banked score. `Size5`/`Size6`/`Size8` start a fresh run (level and banked score reset); pressed before the run is touched they only choose the size and keep the seed, so they cannot be used to shop for a start square.

## State, Records & Portability

- This solo game has no timer or network seats.
- `records` emits JSON containing `visited`, `size`, `level`, `banked`, `assists`, `grade` (`"-"` in progress, S–F once finished), `score` (banked + current board, banked only after a dead end), and `app_result` (`app_id: "knight-tour"`, `result_kind: "completion"`, `players: ["rider"]`, `outcome: "in_progress" | "dead_end" | "tour_complete"`, and `summary`).
- `snapshot` encodes the state as `K3<size>:<seed>:<h?><moves>:<level>:<banked>:<assists>:<notice>`, where `<moves>` is a concatenation of zero-padded 2-digit decimal flat cell indices (`row * size + col`, 0-based) for each move after the start square, `h` marks the hint toggle, and notices never contain a colon.
- `restore` accepts K3 plus legacy `K1<size>:<seed>:<moves>` and `K2<size>:<seed>:<h?><moves>` saves (legacy boards restore at level 1 with nothing banked), validates board size (`5`, `6`, or `8`), seed and canonical numbers, replays every move, and verifies the canonical encoding. K3 payloads must also be reachable states: the level must fit the board size on the level ladder, banked points are capped by the wins that could have produced them (level 1 has banked nothing), a lit hint must have been paid for, and the notice must be short printable text with no brackets, so it cannot smuggle a fake buttons row into the view. Any invalid payload falls back to `init(0)` (seed `0` on an 8×8 board). A snapshot still cannot authenticate a state that is reachable in principle; it only rejects states the game could never produce.

## Build and Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/knight-tour/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/knight-tour/stdio/build.sh
```

Arcade pass (lane RJ): board marks the knight (K) and legal moves (*), legal moves listed as buttons, `go` plays the hinted move, score is 10 pts per square (in view and records), and `next` after a win/dead end starts a new seed at the same size. Snapshots are K2 and now preserve the hint toggle (K1 saves still restore).

Arcade pass (lane WD): declared `Buttons:` row whose capitalised labels actually work (input is normalised for case/spaces/brackets, with word aliases and `Help`), every invalid or finished-board command answers on a `Notice:` line instead of failing silently, `DANGER:` trap warnings, level ladder with banked score (win banks and grows 5→6→8, dead end/give-up banks nothing), assist penalties for Hint/Go/Undo so autoplay cannot farm a clean-tour score, and K3 snapshots carrying level/banked/assists/notice (K1/K2 saves still restore). Expects now play a full 5×5 win through `Next` and a dead-end loss through retry.

Arcade pass (lane ZD, second pass): a paid hint now covers one position instead of the whole tour and trap warnings come with it, assists carry across Reset/dead-end/give-up (Reset itself is an assist, giving up adds five) so helped tours cannot be replayed clean or debts shed at zero score, dead-end points leave the score immediately, seeds are mixed instead of incremented and untouched Size presses cannot shop for a start, single-letter aliases are gone so junk cannot mutate a board, the Buttons row is state-aware with legal-move buttons verbatim and no dead Go/Hint/Undo, finished boards grade S-F in view and records, and K3 restore validates reachable level/size/banked/hint/notice states (K1/K2/K3 saves still restore). Expects add hint-expiry, assist-carry, junk, grade-band and forged-snapshot regressions alongside the full win and dead-end loss lines.

### Manifest (`app.toml`) Audit

- **Run:** `20270102-015524z` (2027-01-02T01:55:24Z / 2027-01-01T19:55:24-06:00)
- **Model:** `Gemini` (executing runtime exposes only the generic name `Gemini`)
- **Selection seed:** `Gemini|2027-01-02T01:55:24Z|2027-01-01T19:55:24-06:00`
- **Base SHA:** `ea7bb8d0daa70d9afed5f5ccc9a93abbf9f8d199`
- **Parity:** `id = "knight-tour"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` at `game/Game.roc:78`, `33` inline `expect` checks in `game/Game.roc`.
- **Notes:** No semantic or schema drift found between app.toml and game/Game.roc.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
