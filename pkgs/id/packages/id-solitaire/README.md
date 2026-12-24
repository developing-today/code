# ID Solitaire: pure local package

A trusted local caller supplies a valid ordered 52-card deal to `Session.start`, then uses `Text.render(Session.shown(session))` for the initial board. Pass later text to `Session.submit`; on success replace the current session with `turn.next` and render `turn.shown`. On refusal retain the previous session and its accepted journal. The renderer takes only `View.Player`, never a raw game state, input deal or archive.

| Command            | Meaning                                                        |
| ------------------ | -------------------------------------------------------------- |
| `draw`             | Expose the next stock card.                                    |
| `recycle`          | Reuse remaining waste once when stock is empty.                |
| `waste-foundation` | Move the exposed waste card to its suit foundation.            |
| `waste-tableau 3`  | Move the exposed waste card onto tableau column 3.             |
| `foundation 2`     | Move the exposed card from tableau column 2 to its foundation. |
| `tableau 1 4 2`    | Move the two-card visible suffix from column 1 to column 4.    |

Columns are numbered 1–7. Text requires canonical lowercase command words and decimal labels, with spaces between them. The move engine decides legality. An in-memory checkpoint or local archive contains the original concealed deal and is not player-facing display data.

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
