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
the board, ranks a to i from top to bottom.

| Surface     | Action                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `7g7f` moves, `8h2b+` promotes, `P*5e` drops (any case); a forced promotion may leave out the `+`                        |
| stdio, text | `resign`, `restart` (same seed), `new <seed>`                                                                            |
| web, world  | Click a piece of the side to move, then a square. Row `y` 9 is sente's hand and 10 gote's, `x` 0 to 6 for P L N S G B R. |
| web, world  | On the target square a primary click promotes when promotion is allowed; a secondary click declines it.                  |

Clicking the selected piece again clears the selection. Anything illegal
(a malformed move, a move of the wrong side, a move into check, any move
after the game ends) leaves the state unchanged.

## State

`snapshot` holds the seed, the move list (USI text and `resign`), the
selection and the SFEN of the position; `restore` replays the moves from
the standard setup and restores a fresh seed-zero game if a move does not
apply or the SFEN disagrees. `records` holds the SFEN, whose turn it is,
check, the number of legal moves, the move list and the result. Shogi has
no hidden information, so every viewer gets the same record.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/shogi/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/shogi/stdio/build.sh
node pkgs/id/apps/shogi/test-web.mjs
```

The Roc tests check the published move counts from the standard setup (30
moves, 900 two-ply sequences). The browser test plays a long seeded game
and a nine-ply checkmate and checks every position and legal move count
against its own move generator. All game rules live in `game/Game.roc`; the
three entrypoints only expose it.
