# Shogi

Japanese chess on a 9×9 board, for `roc-world`, `roc-web-wasm` and
line-oriented `roc-stdio` (#26282). Two players at one screen, or solo
against a greedy CPU playing gote (`cpu`).

Sente (uppercase, moves first, at the bottom) and gote (lowercase, at the
top) take turns. A captured piece changes sides and goes into the captor's
hand unpromoted; instead of moving, a turn can drop a piece from the hand
onto any empty square.

**Goal:** checkmate gote (or leave gote with no legal move) before your
king falls. The view shows a GOAL line, a DANGER warning when the side to
move is in check or sente is down 700+ material, a score and grade
(S–F, from sente's side; provisional during play), and the win/loss/draw
record. Winning and pressing `next` raises the level — the CPU blunders
less and gote starts with a growing hand handicap (level 2 pawn, 3 gold,
4 bishop, 5 rook, 6 rook and bishop; level 1 is the standard setup).
Losing eases the level (level 0 gives sente a pawn in hand); a draw holds
it. The seed varies the CPU's choice among near-best moves, so rematches
are not identical.

## Rules

- King, rook, bishop, gold, silver, knight, lance and pawn move as usual;
  the dragon (promoted rook) adds diagonal king steps, the horse (promoted
  bishop) adds orthogonal king steps, and promoted silver, knight, lance and
  pawn move like a gold.
- Promotion is optional for a move that starts or ends in the far three
  ranks, and forced when the piece could never move again: a pawn or lance
  on the last rank, a knight on the last two.
- Drops never go where the piece could never move, never put a second
  unpromoted pawn on a file (nifu), and a pawn drop may not give immediate
  checkmate (uchifuzume).
- No move may leave your own king in check. A side with no legal move loses
  (checkmate when in check). The fourth appearance of the same position is
  a draw (sennichite); the rule that a perpetual checker loses instead is
  not implemented. Either player may resign on their turn.

## Controls

Squares use USI coordinates: files 9 to 1 from left to right as sente sees
the board, ranks a to i from top to bottom. Commands are ASCII
case-insensitive.

| Surface     | Action                                                                                                                                              |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `7g7f` moves, `8h2b+` promotes, `P*5e` drops (any case; the drop `*` may be omitted, e.g. `p5e`); a forced promotion may leave out the `+`          |
| stdio, text | `hint` suggests a move (3 per game, 150 points each, charged even if you then undo; the score can go into debt)                                     |
| stdio, text | `undo` / `takeback` takes back a move (a full round vs the CPU; 3 per game, 100 points each; never after the game ends)                             |
| stdio, text | `moves` / `legal` lists legal moves; `help` / `?` lists commands                                                                                    |
| stdio, text | `cpu` / `solo` toggles the solo opponent — only before the first move or between games, so a losing side cannot be taken over mid-game              |
| stdio, text | `resign` / `concede` / `surrender`; `restart` / `reset` retries the same level with the same setup and record                                       |
| stdio, text | `new <seed>` starts a seeded game at the same level; `next` / `rematch` after a result moves to the next level (win raises, loss eases, draw holds) |
| web, world  | Click a piece of the side to move, then a square. Row `y` 9 is sente's hand and 10 gote's, `x` 0 to 6 for P L N S G B R.                            |
| web, world  | On the target square a primary click promotes when promotion is allowed; a secondary click declines it.                                             |

Restarting or starting a new seed while a game is in progress (moves
played, or hint/undo budget spent) abandons it and counts as a loss, so a
losing position — or a spent hint — cannot be wiped for free. Restart,
`new`, and `next` all preserve the cpu setting and the record.

Anything illegal (a malformed move, a move of the wrong side, a move into
check, any move after the game ends, a dead command for the current
state) leaves the position unchanged, consumes no turn, and explains
itself in a `NOTICE:` line. The view ends with a state-aware
`Buttons: [...] [...]` row listing exactly the commands that work
verbatim right now (for example `Buttons: [cpu] [hint] [moves] [resign]
[restart] [help]` at the start, `[next] [restart] [cpu] [help]` after a
result).

Clicking the selected piece again clears the selection.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"shogi"`), `seed`, `sfen`, `turn`
  (`"sente"` or `"gote"`), `check`, `legal_moves` (USI list; empty once the
  game is over), `moves` (USI list and `"resign"`), `status`, `level`,
  `cpu`, `score`, `grade`, `hints_left`, `undos_left`, `wins`, `losses`,
  `draws`, `notice`, `selected` (`""`, square name, or `<piece>*`), and
  `app_result` (`app_id: "shogi"`, `result_kind: "match"`,
  `players: ["sente", "gote"]`,
  `outcome` in `"sente_wins" | "gote_wins" | "draw" | "in_progress"`,
  `summary`). Shogi has no hidden information, so every viewer gets the same
  record.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "moves": [<USI moves / "resign">], "selected": <u64>, "cpu": 0|1, "level": <0-6>, "hints": <u64>, "undos": <u64>, "wins": <u64>, "losses": <u64>, "draws": <u64>, "notice": "<text>", "sfen": "<sfen>"}`.
  The arcade fields are additive: a legacy snapshot without them restores
  at level 1 with zeroed budgets and record, exactly the state it
  described. `restore` validates `version == 1` and numeric
  `seed`/`selected`, rejects arcade fields outside their reachable ranges
  (level 0–6, hint/undo budgets within their caps of 3, `cpu` 0/1, record
  entries ≤ 10000, at most 2000 moves), replays `moves` from the level's
  setup (requiring history length to increment on each move, which also
  rejects smuggled `hint`/`undo`/`cpu`/`restart` entries), checks that
  `selected` is `no_selection` or a legal in-play board (`< 81`) or hand
  (`101..=107`) piece for the side to move, rejects a cpu game left on
  gote's turn mid-play (unreachable, since the CPU replies inside the same
  input), verifies `sfen`, drops an over-long notice, and falls back to
  `init(0)` on any other failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `shogi` (`version = "0.1.0"`, `primary_genre = "board"`,
  `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`,
  `source = "program/"`, `[interfaces.web]` `mode = "adapter"`,
  `route = "/shogi"`, `wasm_bundle = "web/shogi-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc:1003-1004`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/shogi/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/stdio/build.sh
node pkgs/id/apps/shogi/test-web.mjs
```

- `roc test pkgs/id/apps/shogi/game/main.roc` runs the 29 inline `expect`
  tests in `game/Game.roc`, checking the published move counts from the
  standard setup (30 moves, 900 two-ply sequences), a checkmate win and a
  mirrored checkmate loss played through typed input, hint/undo caps and
  costs, level escalation/easing, the state-aware Buttons row, and legacy
  and forged snapshot handling.
- `program/build.sh` outputs `program/shogi.wasm` and `web/build.sh` outputs
  `web/shogi-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/shogi-stdio` (`--target=x64musl`).
- `test-web.mjs` plays a long seeded game and a nine-ply checkmate and checks
  every position and legal move count against its own move generator. Note:
  it is a JS port of the pre-arcade rules/view, so it will diverge from the
  current `Game.roc` view text, Buttons row, notice/score/level behavior,
  and snapshot fields until it is updated — follow-up needed; the Roc
  `expect` tests are the source of truth for the new behavior.

All game rules live in `game/Game.roc`; the three entrypoints (`program/main.roc`,
`web/main.roc`, and `stdio/main.roc` exposing `Game.stdio_program`) only expose it.

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)):** `program/main.roc` exposes `Game.program` (`game/Game.roc:89`; `[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)):** `web/main.roc` exposes `Game.program` (`game/Game.roc:89`; `wasm_bundle = "web/shogi-web.wasm"`, web adapter route `/shogi`).
- **`roc-stdio` target:** `stdio/main.roc` exposes `Game.stdio_program` (`game/Game.roc:95`; `default_surface = "text"`, `line_mode = true`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability & purity contract:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `wants = |_model| "{}"` at `game/Game.roc:1003-1004` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); zero runtime ABI drift).
