# Shogi

Japanese chess on a 9×9 board for two players at one screen, for
`roc-world`, `roc-web-wasm` and line-oriented `roc-stdio` (#26282).

Sente (uppercase, moves first, at the bottom) and gote (lowercase, at the
top) take turns. A captured piece changes sides and goes into the captor's
hand unpromoted; instead of moving, a turn can drop a piece from the hand
onto any empty square.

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

Every game starts from the standard setup; the seed only labels the game.

## Controls

Squares use USI coordinates: files 9 to 1 from left to right as sente sees
the board, ranks a to i from top to bottom. Commands are ASCII
case-insensitive.

| Surface     | Action                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `7g7f` moves, `8h2b+` promotes, `P*5e` drops (any case); a forced promotion may leave out the `+`                        |
| stdio, text | `resign`, `restart` (same seed; no-op when history is empty and nothing is selected), `new <seed>`                       |
| web, world  | Click a piece of the side to move, then a square. Row `y` 9 is sente's hand and 10 gote's, `x` 0 to 6 for P L N S G B R. |
| web, world  | On the target square a primary click promotes when promotion is allowed; a secondary click declines it.                  |

Clicking the selected piece again clears the selection. Anything illegal
(a malformed move, a move of the wrong side, a move into check, any move
after the game ends) leaves the state unchanged.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"shogi"`), `seed`, `sfen`, `turn`
  (`"sente"` or `"gote"`), `check`, `legal_moves` (USI list), `moves` (USI list
  and `"resign"`), `status`, `selected` (`""`, square name, or `<piece>*`),
  and `app_result` (`app_id: "shogi"`, `result_kind: "match"`,
  `players: ["sente", "gote"]`,
  `outcome` in `"sente_wins" | "gote_wins" | "draw" | "in_progress"`,
  `summary`). Shogi has no hidden information, so every viewer gets the same
  record.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "moves": [<USI moves / "resign">], "selected": <u64>, "sfen": "<sfen>"}`.
  `restore` validates `version == 1` and numeric `seed`/`selected`, replays
  `moves` from the standard setup (requiring history length to increment on
  each move), checks that `selected` is `no_selection` or a legal in-play
  board (`< 81`) or hand (`101..=107`) piece for the side to move, verifies
  `sfen`, and falls back to `init(0)` on any failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `shogi` (`version = "0.1.0"`,
  `[program] kind = "roc-world"`, `source = "program/"`, web adapter route
  `/shogi`, `wasm_bundle = "web/shogi-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/shogi/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/stdio/build.sh
node pkgs/id/apps/shogi/test-web.mjs
```

- `roc test pkgs/id/apps/shogi/game/main.roc` runs the 19 inline `expect`
  tests in `game/Game.roc`, checking the published move counts from the
  standard setup (30 moves, 900 two-ply sequences).
- `program/build.sh` outputs `program/shogi.wasm` and `web/build.sh` outputs
  `web/shogi-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/shogi-stdio` (`--target=x64musl`).
- `test-web.mjs` plays a long seeded game and a nine-ply checkmate and checks
  every position and legal move count against its own move generator.

All game rules live in `game/Game.roc`; the three entrypoints (`program/main.roc`,
`web/main.roc`, and `stdio/main.roc` exposing `Game.stdio_program`) only expose it.

Solo play: `cpu` (or `solo`) toggles a greedy material CPU playing gote;
it replies inside the same input. `undo` takes back a full round against
the CPU, `next` starts the next seed after a result, and the view shows
material scores plus a declared button row for the default-controls deck.
