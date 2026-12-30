# ID Solitaire: pure local package

A trusted local caller supplies a valid ordered 52-card deal to `Session.start`, then uses `Text.render(Session.shown(session))` for the initial board. Pass later text to `Session.submit`; on success replace the current session with `turn.next` and render `turn.shown`. On refusal retain the previous session and its accepted journal. The renderer takes only `View.Player`, never a raw game state, input deal or archive.

## Exposed modules

`package.roc` exports 10 zero-dependency modules:

| Module       | Key entry points                                                                 | Role                                                                                           |
| ------------ | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `Deal`       | `open : List(Str) -> Try(Opening, Failure)`                                      | Validate and deal an ordered 52-card deck (`BadSize`, `UnknownCard`, `DuplicateCard`).         |
| `Stock`      | `from_deal`, `draw`, `recycle`                                                   | Draw-one stock/waste transitions (`EmptyStock`, `StockNotEmpty`, `EmptyWaste`, `RecycleUsed`). |
| `Game`       | `start`, `play`                                                                  | Pure Klondike turn engine (`Won`, `InvalidMove`, `Supply(Stock.Failure)`).                     |
| `View`       | `player : Game.State -> Player`                                                  | Redacted player-facing projection (`View.Player`) hiding concealed cards.                      |
| `Checkpoint` | `rules_version` (`1`), `restore : List(Str), Record -> Try(Game.State, Failure)` | In-memory replay boundary from deal plus accepted moves.                                       |
| `Command`    | `parse`, `format`, `turn`                                                        | Local text command codec (64-byte UTF-8 cap) and single-turn adapter.                          |
| `Session`    | `start`, `shown`, `submit`, `saved`, `resume`                                    | Stateful session wrapper pairing `Game.State` with its `Checkpoint.Record` journal.            |
| `Archive`    | `encode`, `decode`                                                               | Trusted local text framing (`ID-SOLITAIRE-REPLAY 1`, up to 2048 commands / 65536 bytes).       |
| `Text`       | `render : View.Player -> Str`                                                    | Plain-text board renderer consuming only `View.Player`.                                        |
| `Hints`      | `commands : Session.State -> List(Str)`                                          | Immediate legal commands filtered through the move engine (no lookahead or solver).            |

## Commands

| Command            | Meaning                                                        |
| ------------------ | -------------------------------------------------------------- |
| `draw`             | Expose the next stock card.                                    |
| `recycle`          | Reuse remaining waste once when stock is empty.                |
| `waste-foundation` | Move the exposed waste card to its suit foundation.            |
| `waste-tableau 3`  | Move the exposed waste card onto tableau column 3.             |
| `foundation 2`     | Move the exposed card from tableau column 2 to its foundation. |
| `tableau 1 4 2`    | Move the two-card visible suffix from column 1 to column 4.    |

Columns are numbered 1–7. `Command.parse` requires canonical lowercase command words and decimal labels separated by spaces (at most 64 UTF-8 bytes). The move engine decides legality. Call `Session.saved` and `Session.resume` for in-memory checkpoints, or `Archive.encode` and `Archive.decode` for local replay text; both contain the original concealed deal and are not player-facing display data.

This package is not a registered app or host protocol. The [starter design](../../../../doc/2026-12-04_design_id-solitaire-witness.md) records the separate catalogue gate.

## Exported modules and API

`package.roc` exports 10 pure modules:

- **`Deal`** (`Deal.roc`): `Column`, `Opening`, `Failure` (`BadSize(U64)`, `UnknownCard(Str)`, `DuplicateCard(Str)`), and `open : List(Str) -> Try(Opening, Failure)` to validate a 52-card deal.
- **`Stock`** (`Stock.roc`): `State`, `Failure` (`EmptyStock`, `StockNotEmpty`, `EmptyWaste`, `RecycleUsed`), `from_deal : Deal.Opening -> State`, `draw`, and `recycle`.
- **`Game`** (`Game.roc`): `Column`, `State`, `Move`, `Failure` (`Won`, `InvalidMove`, `Supply(Stock.Failure)`), `start`, and `play : State, Move -> Try(State, Failure)`.
- **`View`** (`View.roc`): `Column`, `Player`, and `player` to project a redacted player-facing board view.
- **`Checkpoint`** (`Checkpoint.roc`): `Record`, `Failure`, `rules_version : U64`, and `restore : List(Str), Record -> Try(Game.State, Failure)`.
- **`Command`** (`Command.roc`): `ParseFailure` (`TooLong`, `Syntax`, `BadColumn`, `BadCount`), `Failure` (`Input(ParseFailure)`, `Refused(Game.Failure)`), `Accepted`, `parse : Str -> Try(Game.Move, ParseFailure)`, `format : Game.Move -> Try(Str, {})`, and `turn`.
- **`Session`** (`Session.roc`): `State`, `Turn`, `start`, `shown`, `submit`, `saved : State -> Checkpoint.Record`, and `resume : List(Str), Checkpoint.Record -> Try(State, Checkpoint.Failure)`.
- **`Archive`** (`Archive.roc`): `Failure` (`TooLarge`, `BadFrame`, `BadVersion`, `BadDeal`, `BadCommand(U64)`), `encode : Checkpoint.Record -> Try(Str, Failure)`, and `decode : Str -> Try(Checkpoint.Record, Failure)`.
- **`Text`** (`Text.roc`): `render` to format a `View.Player` board as text.
- **`Hints`** (`Hints.roc`): `commands : Session.State -> List(Str)` to enumerate legal command strings for the current session state.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-solitaire/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-solitaire/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-solitaire/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-solitaire/tests/package.roc
```

- [package.roc](package.roc) exports 10 pure modules with zero package dependencies and `54` inline `expect` assertions (`8` in [Archive.roc](Archive.roc), `5` in [Checkpoint.roc](Checkpoint.roc), `13` in [Command.roc](Command.roc), `4` in [Deal.roc](Deal.roc), `6` in [Game.roc](Game.roc), `3` in [Hints.roc](Hints.roc), `2` in [Session.roc](Session.roc), `8` in [Stock.roc](Stock.roc), `2` in [Text.roc](Text.roc), and `3` in [View.roc](View.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `sol` alias (`package [Consumer, Replay] { sol: "../package.roc" }`).
- Consumer test modules (`12` `expect` assertions; `66` total across package and consumer tests):
  - [tests/Consumer.roc](tests/Consumer.roc) — `10` `expect` assertions.
  - [tests/Replay.roc](tests/Replay.roc) — `2` `expect` assertions.

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC and on `workflow_dispatch`.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC and on `workflow_dispatch`.
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
