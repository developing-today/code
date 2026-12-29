# id-go9

Zero-dependency 9x9 Go rules, text renderer, and transcript codec for `id`.

`package.roc` exports three modules: `Go9`, `GoText`, and `Transcript`.

## Modules

### `Go9` (`Go9.roc`)

Pure 9x9 Go play phase with captures, suicide checks, simple ko, optional handicap setup, and separate area scoring after two consecutive passes.

- **Nominal types**:
  - `Player := [Black, White].{}`
  - `Position := { x : U64, y : U64 }.{}` (0-based top-left coordinates)
  - `Tile := [Empty, BlackStone, WhiteStone].{}`
  - `Status := [ToMove(Player), ScoringReady].{}`
  - `Action := [Place({ player : Player, at : Position }), Pass(Player)].{}`
  - `Failure := [Finished, WrongPlayer, OutOfBounds, Occupied, Suicide, Ko].{}`
  - `State := { board : List(U64), previous : List(U64), status : Status, consecutive_passes : U64, ply : U64 }.{}`
  - `Accepted := { state : State, captured : U64 }.{}`
  - `Rejection := { ordinal : U64, reason : Failure }.{}`
  - `ScoreFailure := [NotReady, InvalidKomi, AnchorOutOfBounds, NoStoneAtAnchor, DuplicateDeadGroup].{}`
  - `ScoreResult := [Won(Player), Draw].{}`
  - `Score := { black_stones : U64, white_stones : U64, black_territory : U64, white_territory : U64, neutral : U64, white_komi_half : U64, black_half : U64, white_half : U64, winner : ScoreResult }.{}`
  - `HandicapFailure := [WrongCount, OutOfBounds, Duplicate].{}`
  - `HandicapReplayFailure := [InvalidSetup(HandicapFailure), RefusedTurn(Rejection)].{}`
  - `PlacementPreview := { at : Position, captured : U64 }.{}`
- **Values and functions**:
  - `start : State`
  - `start_with_handicap : List(Position) -> Try(State, HandicapFailure)` (2 to 9 distinct Black setup stones; leaves White to play)
  - `replay_with_handicap : List(Position), List(Action) -> Try(State, HandicapReplayFailure)`
  - `tile : State, Position -> Try(Tile, Failure)`
  - `apply : State, Action -> Try(Accepted, Failure)`
  - `score : State, List(Position), U64 -> Try(Score, ScoreFailure)` (area count from agreed dead-group anchors; `white_komi_half` in `0..162`)
  - `placement_previews : State -> List(PlacementPreview)`
  - `legal_placements : State -> List(Position)`
  - `suggest_placement : State -> Try(PlacementPreview, [NoPlacement])`
  - `suggest_action : State -> Try(Action, Failure)`
  - `suggest_safer_action : State -> Try(Action, Failure)`
  - `center_gap : Position -> U64`
  - `replay : List(Action) -> Try(State, Rejection)`

### `GoText` (`GoText.roc`)

Pure text interface using conventional Go coordinates (`A`–`H` and `J`, skipping `I`; rank `1` at bottom through rank `9` at top) and exact ASCII `"pass"`/`"PASS"` commands.

- **Nominal types**:
  - `Failure := [BadCoordinate, Finished, TurnRefused(Go9.Failure), TooManyDeadAnchors, BadDeadAnchor(U64), ScoreRefused(Go9.ScoreFailure)].{}`
  - `ComputerTurn := { command : Str, accepted : Go9.Accepted }.{}`
- **Functions**:
  - `coordinate : Str -> Try(Go9.Position, Failure)`
  - `format_coordinate : Go9.Position -> Try(Str, Failure)`
  - `play : Go9.State, Str -> Try(Go9.Accepted, Failure)`
  - `computer_turn : Go9.State -> Try(ComputerTurn, Failure)`
  - `computer_turn_safer : Go9.State -> Try(ComputerTurn, Failure)`
  - `play_suggestion : Go9.State, Try(Go9.Action, Go9.Failure) -> Try(ComputerTurn, Failure)`
  - `render : Go9.State -> Str`
  - `score : Go9.State, List(Str), U64 -> Try(Str, Failure)`

### `Transcript` (`Transcript.roc`)

Canonical wire codec for finished games plus explicit scoring agreements:

- Standard wire format: `go9-v1|KOMI_HALF|MOVES|DEAD` (up to 512 moves; `"-"` denotes no dead anchors)
- Handicap wire format: `go9-handicap-v1|KOMI_HALF|SETUP|MOVES|DEAD` (move tape starts with White)

- **Nominal types**:
  - `Trace := { komi_half : U64, moves : List(Str), dead : List(Str) }.{}`
  - `Decoded := { trace : Trace, state : Go9.State, score : Str }.{}`
  - `TurnIssue := [NonCanonical, Refused(GoText.Failure)].{}`
  - `Failure := [TooLong, BadFrame, UnknownVersion, BadKomiText, TooManyMoves, Turn({ ordinal : U64, reason : TurnIssue }), NonCanonicalAnchor(U64), ScoreRefused(GoText.Failure)].{}`
  - `TypedTrace := { komi_half : U64, moves : List(Go9.Action), dead : List(Go9.Position) }.{}`
  - `TypedFailure := [TooManyMoves, Illegal(Go9.Rejection), Score(Go9.ScoreFailure), Coordinate(GoText.Failure)].{}`
  - `TypedDecoded := { trace : TypedTrace, state : Go9.State, score : Str }.{}`
  - `Playback := { state : Go9.State, next : Try(Go9.Action, [AtEnd]), score : Try(Str, [NotAtEnd]) }.{}`
  - `PlaybackFailure := [InvalidRecord(Failure), OutOfRange, Refused(Go9.Rejection)].{}`
  - `CheckpointFailure := [Playback(PlaybackFailure), TooManyCheckpoints, NonIncreasing].{}`
  - `HandicapTrace := { setup : List(Go9.Position), komi_half : U64, moves : List(Go9.Action), dead : List(Go9.Position) }.{}`
  - `HandicapDecoded := { trace : HandicapTrace, state : Go9.State, score : Str }.{}`
  - `HandicapWireFailure := [Record(Failure), BadSetupCoordinate(U64), BadSetup(Go9.HandicapFailure), IllegalTurn(Go9.Rejection), Score(Go9.ScoreFailure), Coordinate(GoText.Failure)].{}`
  - `HandicapPlaybackFailure := [InvalidRecord(HandicapWireFailure), Playback(PlaybackFailure)].{}`
  - `HandicapCheckpointFailure := [InvalidRecord(HandicapWireFailure), Checkpoints(CheckpointFailure)].{}`
- **Functions**:
  - `export : Trace -> Try(Str, Failure)`
  - `decode : Str -> Try(Decoded, Failure)`
  - `export_typed : TypedTrace -> Try(Str, TypedFailure)`
  - `decode_typed : Str -> Try(TypedDecoded, Failure)`
  - `inspect_at : Str, U64 -> Try(Playback, PlaybackFailure)`
  - `inspect_ordered : Str, List(U64) -> Try(List(Playback), CheckpointFailure)` (up to 32 strictly increasing checkpoints)
  - `inspect_range : Str, U64, U64 -> Try(List(Playback), CheckpointFailure)`
  - `export_handicap : HandicapTrace -> Try(Str, HandicapWireFailure)`
  - `decode_handicap : Str -> Try(HandicapDecoded, HandicapWireFailure)`
  - `inspect_handicap_at : Str, U64 -> Try(Playback, HandicapPlaybackFailure)`
  - `inspect_handicap_ordered : Str, List(U64) -> Try(List(Playback), HandicapCheckpointFailure)`

## Verification

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-go9/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-go9/tests/package.roc
```

- [package.roc](package.roc) exports `[Go9, GoText, Transcript]` with `98` inline `expect` assertions (`44` in [Go9.roc](Go9.roc), `18` in [GoText.roc](GoText.roc), and `36` in [Transcript.roc](Transcript.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `game` alias (`package [Consumer, TextConsumer] { game: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) exercises the `Go9` rules API with `8` `expect` assertions.
- [tests/TextConsumer.roc](tests/TextConsumer.roc) exercises `GoText` and `Transcript` with `3` `expect` assertions (`11` consumer / `109` total across package and consumer tests).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC.
