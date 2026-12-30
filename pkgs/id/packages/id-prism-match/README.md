# id-prism-match

`Runs.matched` finds simultaneous horizontal and vertical runs of at least
three equal nonzero tiles on a 1–8 by 1–8 row-major board. It returns the
distinct zero-based indices in ascending order; for example, the center of
a plus-shaped match is returned once. Runs never wrap between rows, diagonals
do not count, and zero always represents empty space. Wrong dimensions or a
wrong tile count are errors rather than empty matches.

Use `Runs.clear_and_drop` for one resolution step. It returns the original
matched indices alongside a board with those cells cleared and surviving
tiles compacted downward in their original column order. No match leaves
the input unchanged. Swaps, cascades, refills, scoring, and app hosts are
separate rules.

Turn.swap takes a settled board and two row-major indices. A nonempty orthogonal swap commits only if it makes a match, then applies one clear and gravity step. No refill or scoring.

Cascade.settle clears all no-refill waves and returns the cleared indices of each wave in order. Cascade.swap also validates and applies the original swap. No scoring, refill, host, or deployment.

Refill.fill fills only empty cells, walking the board in row-major order
with a deterministic six-colour generator. The result records the filled
count and next seed. Nonempty cells never consume a draw. Refill may form
new runs; this helper does not resolve them.

Round.play validates a swap, clears and refills up to the requested wave budget, and returns exact wave indices, board and next seed. If matches remain, Round.resolve can continue from that state without re-drawing any prior tiles.

Shuffle.recover can recover a full board with no legal swaps by trying
up to 16 seeded permutations of its existing tiles. It accepts only a
settled arrangement with a legal swap. A playable board and its seed are
returned unchanged; failure leaves the original board with its caller.

`Hint.all` lists each legal adjacent swap once, visiting row-major cells
and trying right before down. Invalid boards or boards with a pending
match are refused. It does not consume a refill seed or apply any move.
Use `Hint.first` for a short-circuit suggestion when you only need one.
`Checkpoint.encode` and `Checkpoint.decode` serialize local-only state for the
6x6 practice game (`Checkpoint.Local`: `board`, `seed`, `start_seed`, `cleared`,
`pending`) in `PM1:<start_seed>:<seed>:<cleared>:<pending>:<36 tiles>` format.
Tokens are bounded to 45–105 UTF-8 bytes, require 36 tile digits `1`–`6`, and
verify that the `pending` flag (`0` or `1`) matches `Runs.matched` on the 6x6
board, returning `BadFormat` or `BadBoard` on invalid input.

## Exported modules and API

- **`Runs`** (`Runs.roc`)
  - Types: `Bounds := { columns : U64, rows : U64 }`, `Failure := [InvalidBounds, InvalidTiles]`, `Step := { cleared : List(U64), tiles : List(U8) }`.
  - Functions: `matched`, `clear_and_drop`.
- **`Turn`** (`Turn.roc`)
  - Types: `Failure := [InvalidBoard(Runs.Failure), PendingMatches, Outside, NotAdjacent, EmptyTile, NoMatch]`.
  - Functions: `swap`.
- **`Cascade`** (`Cascade.roc`)
  - Types: `Finish := { tiles : List(U8), waves : List(List(U64)) }`.
  - Functions: `settle`, `swap`.
- **`Refill`** (`Refill.roc`)
  - Types: `Fill := { tiles : List(U8), next_seed : U64, filled : U64 }`.
  - Functions: `fill`.
- **`Round`** (`Round.roc`)
  - Types: `Result := { tiles : List(U8), seed : U64, waves : List(List(U64)), pending : Bool }`, `Failure := [BadBudget, BadBoard(Runs.Failure), BadSwap(Turn.Failure)]`.
  - Functions: `resolve`, `play`.
- **`Hint`** (`Hint.roc`)
  - Types: `Move := { from_cell : U64, to_cell : U64 }`, `Choice := [NoMove, Found(Move)]`, `Failure := [BadBoard(Runs.Failure), PendingMatches]`.
  - Functions: `first`, `all`.
- **`Shuffle`** (`Shuffle.roc`)
  - Types: `Layout := { tiles : List(U8), seed : U64, attempts : U64 }`, `Failure := [BadBudget, BadBoard(Hint.Failure), NotFull, Exhausted]`.
  - Functions: `recover`.
- **`Checkpoint`** (`Checkpoint.roc`)
  - Types: `Local := { board : List(U8), seed : U64, start_seed : U64, cleared : U64, pending : Bool }`, `Failure := [BadFormat, BadBoard]`.
  - Functions: `encode`, `decode`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-prism-match/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-prism-match/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-prism-match/tests/package.roc
```

- [package.roc](package.roc) exports `[Runs, Turn, Cascade, Refill, Round, Hint, Shuffle, Checkpoint]` with zero package dependencies (`0` inline `expect` assertions in library modules).
- [tests/package.roc](tests/package.roc) imports this package via the `prism` alias (`package [Consumer] { prism: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) exercises the exported modules with `40` `expect` assertions.
- Companion consumers: [prism-match-stdio](../../examples/prism-match-stdio/README.md) and [prism-match](../../apps/prism-match/README.md).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Runs, Turn, Cascade, Refill, Round, Hint, Shuffle, Checkpoint] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [doc/living/patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
