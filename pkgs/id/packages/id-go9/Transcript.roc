import Go9
import GoText

## Pure record of a finished game plus an explicit scoring agreement:
## go9-v1|KOMI_HALF|MOVES|DEAD
## Unpadded decimal White komi in half-points, comma-separated uppercase
## board coordinates (A-H or J; ranks 1-9) and lowercase "pass"; "-" means
## no dead anchors. Anchor order is caller input and is preserved. The
## byte record stores neither board nor outcome and is not a signature.
Transcript := {}.{
    Trace := { komi_half : U64, moves : List(Str), dead : List(Str) }.{}
    Decoded := { trace : Trace, state : Go9.State, score : Str }.{}
    TurnIssue := [NonCanonical, Refused(GoText.Failure)].{}
    Failure := [
        TooLong, BadFrame, UnknownVersion, BadKomiText, TooManyMoves,
        Turn({ ordinal : U64, reason : TurnIssue }),
        NonCanonicalAnchor(U64), ScoreRefused(GoText.Failure),
    ].{}

    export : Trace -> Try(Str, Failure)
    export = |trace| match validate(trace) {
        Err(problem) => Err(problem)
        Ok(_) => Ok(wire_trace(trace))
    }

    TypedTrace := { komi_half : U64, moves : List(Go9.Action), dead : List(Go9.Position) }.{}
    TypedFailure := [TooManyMoves, Illegal(Go9.Rejection), Score(Go9.ScoreFailure), Coordinate(GoText.Failure)].{}

    ## Preserve the same canonical wire form from typed host history. Check
    ## declared players and scoring before encoding tokens that omit players.
    export_typed : TypedTrace -> Try(Str, TypedFailure)
    export_typed = |trace| {
        if List.len(trace.moves) > 512 { Err(TypedFailure.TooManyMoves) }
        else match Go9.replay(trace.moves) {
            Err(problem) => Err(TypedFailure.Illegal(problem))
            Ok(state) => match Go9.score(state, trace.dead, trace.komi_half) {
                Err(problem) => Err(TypedFailure.Score(problem))
                Ok(_) => match action_words(trace.moves) {
                    Err(problem) => Err(TypedFailure.Coordinate(problem))
                    Ok(moves) => match anchor_words(trace.dead) {
                        Err(problem) => Err(TypedFailure.Coordinate(problem))
                        Ok(dead) => Ok(wire_trace({ komi_half: trace.komi_half, moves, dead }))
                    }
                }
            }
        }
    }

    TypedDecoded := { trace : TypedTrace, state : Go9.State, score : Str }.{}

    ## Reconstruct typed turns from a verified wire record. The format
    ## carries no player strings, so accepted turns alternate from Black.
    decode_typed : Str -> Try(TypedDecoded, Failure)
    decode_typed = |wire| match decode(wire) {
        Err(problem) => Err(problem)
        Ok(decoded) => match recover_actions(decoded.trace.moves, 0, Go9.Player.Black, []) {
            Err(problem) => Err(problem)
            Ok(moves) => match recover_anchors(decoded.trace.dead, 0, []) {
                Err(problem) => Err(problem)
                Ok(dead) => Ok({
                    trace: { komi_half: decoded.trace.komi_half, moves, dead },
                    state: decoded.state,
                    score: decoded.score,
                })
            }
        }
    }

    Playback := {
        state : Go9.State,
        next : Try(Go9.Action, [AtEnd]),
        score : Try(Str, [NotAtEnd]),
    }.{}
    PlaybackFailure := [InvalidRecord(Failure), OutOfRange, Refused(Go9.Rejection)].{}

    ## Inspect the board just after the named count of completed turns.
    ## The full record is validated first. The final score is visible only
    ## at the end, so inspecting an earlier board does not imply a result.
    inspect_at : Str, U64 -> Try(Playback, PlaybackFailure)
    inspect_at = |wire, ply| match decode_typed(wire) {
        Err(problem) => Err(PlaybackFailure.InvalidRecord(problem))
        Ok(decoded) => {
            total = List.len(decoded.trace.moves)
            if ply > total {
                Err(PlaybackFailure.OutOfRange)
            } else if ply == total {
                Ok({ state: decoded.state, next: Err(AtEnd), score: Ok(decoded.score) })
            } else match replay_prefix(decoded.trace.moves, ply, 0, Go9.start) {
                Err(problem) => Err(problem)
                Ok(state) => match List.get(decoded.trace.moves, ply) {
                    Err(_) => Err(PlaybackFailure.OutOfRange)
                    Ok(next) => Ok({ state, next: Ok(next), score: Err(NotAtEnd) })
                }
            }
        }
    }

    CheckpointFailure := [Playback(PlaybackFailure), TooManyCheckpoints, NonIncreasing].{}

    ## Return up to 32 strictly increasing replay positions. Decode and
    ## validate the record once, then walk forward between checkpoints.
    ## Earlier boards never include the final score.
    inspect_ordered : Str, List(U64) -> Try(List(Playback), CheckpointFailure)
    inspect_ordered = |wire, positions| {
        if List.len(positions) > 32 { Err(CheckpointFailure.TooManyCheckpoints) }
        else match decode_typed(wire) {
            Err(problem) => Err(CheckpointFailure.Playback(PlaybackFailure.InvalidRecord(problem)))
            Ok(decoded) => checkpoint_walk(decoded, positions, 0, 0, Go9.start, [])
        }
    }

    ## Inclusive contiguous checkpoints for a playback scrubber. Check
    ## the span before adding one; even maximal U64 bounds cannot overflow.
    inspect_range : Str, U64, U64 -> Try(List(Playback), CheckpointFailure)
    inspect_range = |wire, first, last| {
        if last < first {
            Err(CheckpointFailure.NonIncreasing)
        } else if last - first >= 32 {
            Err(CheckpointFailure.TooManyCheckpoints)
        } else {
            positions = List.map_with_index(List.repeat(0.U8, last - first + 1), |_, offset| first + offset)
            inspect_ordered(wire, positions)
        }
    }

    HandicapTrace := {
        setup : List(Go9.Position), komi_half : U64,
        moves : List(Go9.Action), dead : List(Go9.Position),
    }.{}
    HandicapDecoded := { trace : HandicapTrace, state : Go9.State, score : Str }.{}
    HandicapWireFailure := [
        Record(Failure), BadSetupCoordinate(U64), BadSetup(Go9.HandicapFailure),
        IllegalTurn(Go9.Rejection), Score(Go9.ScoreFailure), Coordinate(GoText.Failure),
    ].{}

    ## An opt-in record for caller-selected Black setup stones:
    ## go9-handicap-v1|KOMI_HALF|SETUP|MOVES|DEAD.
    ## Existing go9-v1 APIs and bytes are unchanged. Setup order is preserved,
    ## and the move tape starts with White regardless of setup count.
    export_handicap : HandicapTrace -> Try(Str, HandicapWireFailure)
    export_handicap = |trace| match validate_handicap_trace(trace) {
        Err(problem) => Err(problem)
        Ok(_) => match (anchor_words(trace.setup), action_words(trace.moves), anchor_words(trace.dead)) {
            (Ok(setup), Ok(moves), Ok(dead)) => {
                anchors = if List.is_empty(dead) { "-" } else { Str.join_with(dead, ",") }
                Ok(Str.join_with(["go9-handicap-v1", trace.komi_half.to_str(),
                    Str.join_with(setup, ","), Str.join_with(moves, ","), anchors], "|"))
            }
            (Err(problem), _, _) => Err(HandicapWireFailure.Coordinate(problem))
            (_, Err(problem), _) => Err(HandicapWireFailure.Coordinate(problem))
            (_, _, Err(problem)) => Err(HandicapWireFailure.Coordinate(problem))
        }
    }

    decode_handicap : Str -> Try(HandicapDecoded, HandicapWireFailure)
    decode_handicap = |wire| {
        if Str.count_utf8_bytes(wire) > 3000 { Err(HandicapWireFailure.Record(Failure.TooLong)) }
        else {
            parts = Str.split_on(wire, "|")
            if List.len(parts) != 5 { Err(HandicapWireFailure.Record(Failure.BadFrame)) }
            else if field(parts, 0) != "go9-handicap-v1" { Err(HandicapWireFailure.Record(Failure.UnknownVersion)) }
            else match parse_komi(field(parts, 1)) {
                Err(problem) => Err(HandicapWireFailure.Record(problem))
                Ok(komi_half) => {
                    setup = Str.split_on(field(parts, 2), ",")
                    moves = Str.split_on(field(parts, 3), ",")
                    raw_dead = field(parts, 4)
                    dead = if raw_dead == "-" { [] } else { Str.split_on(raw_dead, ",") }
                    open_handicap(setup, moves, dead, komi_half)
                }
            }
        }
    }

    HandicapPlaybackFailure := [InvalidRecord(HandicapWireFailure), Playback(PlaybackFailure)].{}

    ## Inspect a handicap record after the requested number of actual turns.
    ## At ply zero the setup is visible and the next turn belongs to White.
    ## As with go9-v1, the validated score is exposed only on the last frame.
    inspect_handicap_at : Str, U64 -> Try(Playback, HandicapPlaybackFailure)
    inspect_handicap_at = |wire, ply| match decode_handicap(wire) {
        Err(problem) => Err(HandicapPlaybackFailure.InvalidRecord(problem))
        Ok(decoded) => {
            total = List.len(decoded.trace.moves)
            if ply > total { Err(HandicapPlaybackFailure.Playback(PlaybackFailure.OutOfRange)) }
            else if ply == total {
                Ok({ state: decoded.state, next: Err(AtEnd), score: Ok(decoded.score) })
            } else match Go9.start_with_handicap(decoded.trace.setup) {
                Err(problem) => Err(HandicapPlaybackFailure.InvalidRecord(HandicapWireFailure.BadSetup(problem)))
                Ok(initial) => match replay_prefix(decoded.trace.moves, ply, 0, initial) {
                    Err(problem) => Err(HandicapPlaybackFailure.Playback(problem))
                    Ok(state) => match List.get(decoded.trace.moves, ply) {
                        Err(_) => Err(HandicapPlaybackFailure.Playback(PlaybackFailure.OutOfRange))
                        Ok(next) => Ok({ state, next: Ok(next), score: Err(NotAtEnd) })
                    }
                }
            }
        }
    }

    HandicapCheckpointFailure := [InvalidRecord(HandicapWireFailure), Checkpoints(CheckpointFailure)].{}

    ## Walk a validated handicap tape once for up to 32 strictly increasing
    ## turn counts. The setup is present on the first board, not a move,
    ## and the final score appears only on the terminal checkpoint.
    inspect_handicap_ordered : Str, List(U64) -> Try(List(Playback), HandicapCheckpointFailure)
    inspect_handicap_ordered = |wire, positions| {
        if List.len(positions) > 32 {
            Err(HandicapCheckpointFailure.Checkpoints(CheckpointFailure.TooManyCheckpoints))
        } else match decode_handicap(wire) {
            Err(problem) => Err(HandicapCheckpointFailure.InvalidRecord(problem))
            Ok(decoded) => match Go9.start_with_handicap(decoded.trace.setup) {
                Err(problem) => Err(HandicapCheckpointFailure.InvalidRecord(HandicapWireFailure.BadSetup(problem)))
                Ok(initial) => {
                    normal = { trace: {
                        komi_half: decoded.trace.komi_half,
                        moves: decoded.trace.moves,
                        dead: decoded.trace.dead,
                    }, state: decoded.state, score: decoded.score }
                    match checkpoint_walk(normal, positions, 0, 0, initial, []) {
                        Err(problem) => Err(HandicapCheckpointFailure.Checkpoints(problem))
                        Ok(frames) => Ok(frames)
                    }
                }
            }
        }
    }

    decode : Str -> Try(Decoded, Failure)
    decode = |wire| {
        if Str.count_utf8_bytes(wire) > 3000 { Err(Failure.TooLong) }
        else {
            parts = Str.split_on(wire, "|")
            if List.len(parts) != 4 { Err(Failure.BadFrame) }
            else if field(parts, 0) != "go9-v1" { Err(Failure.UnknownVersion) }
            else match parse_komi(field(parts, 1)) {
                Err(problem) => Err(problem)
                Ok(komi_half) => {
                    moves = Str.split_on(field(parts, 2), ",")
                    raw_dead = field(parts, 3)
                    dead = if raw_dead == "-" { [] } else { Str.split_on(raw_dead, ",") }
                    validate({ komi_half, moves, dead })
                }
            }
        }
    }
}

checkpoint_walk : Transcript.TypedDecoded, List(U64), U64, U64, Go9.State, List(Transcript.Playback) -> Try(List(Transcript.Playback), Transcript.CheckpointFailure)
checkpoint_walk = |checked, positions, request_index, previous_ply, previous_state, snapshots| match List.get(positions, request_index) {
    Err(_) => Ok(snapshots)
    Ok(wanted_ply) => {
        total_moves = List.len(checked.trace.moves)
        if request_index > 0 and wanted_ply <= previous_ply {
            Err(Transcript.CheckpointFailure.NonIncreasing)
        } else if wanted_ply > total_moves {
            Err(Transcript.CheckpointFailure.Playback(Transcript.PlaybackFailure.OutOfRange))
        } else if wanted_ply == total_moves {
            complete = { state: checked.state, next: Err(AtEnd), score: Ok(checked.score) }
            checkpoint_walk(checked, positions, request_index + 1, wanted_ply, checked.state, List.append(snapshots, complete))
        } else match replay_prefix(checked.trace.moves, wanted_ply, previous_ply, previous_state) {
            Err(problem) => Err(Transcript.CheckpointFailure.Playback(problem))
            Ok(board_at_ply) => match List.get(checked.trace.moves, wanted_ply) {
                Err(_) => Err(Transcript.CheckpointFailure.Playback(Transcript.PlaybackFailure.OutOfRange))
                Ok(upcoming) => {
                    frame = { state: board_at_ply, next: Ok(upcoming), score: Err(NotAtEnd) }
                    checkpoint_walk(checked, positions, request_index + 1, wanted_ply, board_at_ply, List.append(snapshots, frame))
                }
            }
        }
    }
}

replay_prefix : List(Go9.Action), U64, U64, Go9.State -> Try(Go9.State, Transcript.PlaybackFailure)
replay_prefix = |moves, wanted, index, state| {
    if index == wanted {
        Ok(state)
    } else match List.get(moves, index) {
        Err(_) => Err(Transcript.PlaybackFailure.OutOfRange)
        Ok(turn) => match Go9.apply(state, turn) {
            Err(reason) => Err(Transcript.PlaybackFailure.Refused({ ordinal: index + 1, reason }))
            Ok(entry) => replay_prefix(moves, wanted, index + 1, entry.state)
        }
    }
}

typed_action : Str, Go9.Player -> Try(Go9.Action, GoText.Failure)
typed_action = |word, player| {
    if word == "pass" { Ok(Go9.Action.Pass(player)) }
    else match GoText.coordinate(word) {
        Err(problem) => Err(problem)
        Ok(at) => Ok(Go9.Action.Place({ player, at }))
    }
}

recover_actions : List(Str), U64, Go9.Player, List(Go9.Action) -> Try(List(Go9.Action), Transcript.Failure)
recover_actions = |words, index, player, found| match List.get(words, index) {
    Err(_) => Ok(found)
    Ok(word) => match typed_action(word, player) {
        Err(problem) => Err(Transcript.Failure.Turn({ ordinal: index + 1, reason: Transcript.TurnIssue.Refused(problem) }))
        Ok(action) => {
            next = match player {
                Go9.Player.Black => Go9.Player.White
                Go9.Player.White => Go9.Player.Black
            }
            recover_actions(words, index + 1, next, List.append(found, action))
        }
    }
}

recover_anchors : List(Str), U64, List(Go9.Position) -> Try(List(Go9.Position), Transcript.Failure)
recover_anchors = |words, index, found| match List.get(words, index) {
    Err(_) => Ok(found)
    Ok(word) => match GoText.coordinate(word) {
        Err(_) => Err(Transcript.Failure.NonCanonicalAnchor(index + 1))
        Ok(at) => recover_anchors(words, index + 1, List.append(found, at))
    }
}

validate_handicap_trace : Transcript.HandicapTrace -> Try(Go9.State, Transcript.HandicapWireFailure)
validate_handicap_trace = |trace| {
    if List.len(trace.moves) > 512 { Err(Transcript.HandicapWireFailure.Record(Transcript.Failure.TooManyMoves)) }
    else match Go9.replay_with_handicap(trace.setup, trace.moves) {
        Err(Go9.HandicapReplayFailure.InvalidSetup(reason)) => Err(Transcript.HandicapWireFailure.BadSetup(reason))
        Err(Go9.HandicapReplayFailure.RefusedTurn(rejected)) => Err(Transcript.HandicapWireFailure.IllegalTurn(rejected))
        Ok(state) => match Go9.score(state, trace.dead, trace.komi_half) {
            Err(problem) => Err(Transcript.HandicapWireFailure.Score(problem))
            Ok(_) => Ok(state)
        }
    }
}

open_handicap : List(Str), List(Str), List(Str), U64 -> Try(Transcript.HandicapDecoded, Transcript.HandicapWireFailure)
open_handicap = |setup_words, move_words, dead_words, komi_half| {
    if List.len(setup_words) < 2 or List.len(setup_words) > 9 {
        Err(Transcript.HandicapWireFailure.BadSetup(Go9.HandicapFailure.WrongCount))
    } else if List.len(move_words) > 512 {
        Err(Transcript.HandicapWireFailure.Record(Transcript.Failure.TooManyMoves))
    } else match read_setup(setup_words, 0, []) {
        Err(problem) => Err(problem)
        Ok(setup) => match Go9.start_with_handicap(setup) {
            Err(problem) => Err(Transcript.HandicapWireFailure.BadSetup(problem))
            Ok(initial) => match play(initial, move_words, 0) {
                Err(problem) => Err(Transcript.HandicapWireFailure.Record(problem))
                Ok(state) => match GoText.score(state, dead_words, komi_half) {
                    Err(problem) => Err(Transcript.HandicapWireFailure.Record(Transcript.Failure.ScoreRefused(problem)))
                    Ok(score) => match validate_anchors(dead_words, 0) {
                        Err(problem) => Err(Transcript.HandicapWireFailure.Record(problem))
                        Ok(_) => match (recover_actions(move_words, 0, Go9.Player.White, []), recover_anchors(dead_words, 0, [])) {
                            (Ok(moves), Ok(dead)) => Ok({ trace: { setup, komi_half, moves, dead }, state, score })
                            (Err(problem), _) => Err(Transcript.HandicapWireFailure.Record(problem))
                            (_, Err(problem)) => Err(Transcript.HandicapWireFailure.Record(problem))
                        }
                    }
                }
            }
        }
    }
}

read_setup : List(Str), U64, List(Go9.Position) -> Try(List(Go9.Position), Transcript.HandicapWireFailure)
read_setup = |words, index, found| match List.get(words, index) {
    Err(_) => Ok(found)
    Ok(word) => match GoText.coordinate(word) {
        Err(_) => Err(Transcript.HandicapWireFailure.BadSetupCoordinate(index + 1))
        Ok(point) => match GoText.format_coordinate(point) {
            Ok(canonical) => if canonical == word { read_setup(words, index + 1, List.append(found, point)) }
                else { Err(Transcript.HandicapWireFailure.BadSetupCoordinate(index + 1)) }
            Err(_) => Err(Transcript.HandicapWireFailure.BadSetupCoordinate(index + 1))
        }
    }
}

wire_trace : Transcript.Trace -> Str
wire_trace = |trace| {
    dead = if List.is_empty(trace.dead) { "-" } else { Str.join_with(trace.dead, ",") }
    Str.join_with(["go9-v1", trace.komi_half.to_str(), Str.join_with(trace.moves, ","), dead], "|")
}

action_words : List(Go9.Action) -> Try(List(Str), GoText.Failure)
action_words = |moves| List.fold(moves, Ok([]), |previous, action| match previous {
    Err(problem) => Err(problem)
    Ok(words) => match action {
        Go9.Action.Pass(_) => Ok(List.append(words, "pass"))
        Go9.Action.Place(stone) => match GoText.format_coordinate(stone.at) {
            Err(problem) => Err(problem)
            Ok(word) => Ok(List.append(words, word))
        }
    }
})

anchor_words : List(Go9.Position) -> Try(List(Str), GoText.Failure)
anchor_words = |dead| List.fold(dead, Ok([]), |previous, at| match previous {
    Err(problem) => Err(problem)
    Ok(words) => match GoText.format_coordinate(at) {
        Err(problem) => Err(problem)
        Ok(word) => Ok(List.append(words, word))
    }
})

field : List(Str), U64 -> Str
field = |parts, index| List.get(parts, index) ?? ""

parse_komi : Str -> Try(U64, Transcript.Failure)
parse_komi = |word| {
    bytes = Str.to_utf8(word)
    width = List.len(bytes)
    if width == 0 or width > 3 or (width > 1 and (List.first(bytes) ?? 0) == 48) {
        Err(Transcript.Failure.BadKomiText)
    } else List.fold(bytes, Ok(0), |acc, byte|
        if byte < 48 or byte > 57 { Err(Transcript.Failure.BadKomiText) }
        else match acc {
            Err(problem) => Err(problem)
            Ok(value) => Ok(value * 10 + (byte - 48).to_u64())
        })
}

canonical_coordinate : Str -> Bool
canonical_coordinate = |word| {
    # Called only after GoText validates coordinate shape and rank.
    first = List.first(Str.to_utf8(word)) ?? 0
    first >= 65 and first <= 74
}

play : Go9.State, List(Str), U64 -> Try(Go9.State, Transcript.Failure)
play = |state, moves, index| match List.get(moves, index) {
    Err(_) => Ok(state)
    Ok(word) => match GoText.play(state, word) {
        Err(problem) => Err(Transcript.Failure.Turn({ ordinal: index + 1, reason: Transcript.TurnIssue.Refused(problem) }))
        Ok(entry) => if word == "pass" or (word != "PASS" and canonical_coordinate(word)) {
            play(entry.state, moves, index + 1)
        } else {
            Err(Transcript.Failure.Turn({ ordinal: index + 1, reason: Transcript.TurnIssue.NonCanonical }))
        }
    }
}

validate_anchors : List(Str), U64 -> Try({}, Transcript.Failure)
validate_anchors = |anchors, cursor| match List.get(anchors, cursor) {
    Err(_) => Ok({})
    Ok(anchor) => if canonical_coordinate(anchor) { validate_anchors(anchors, cursor + 1) }
        else { Err(Transcript.Failure.NonCanonicalAnchor(cursor + 1)) }
}

validate : Transcript.Trace -> Try(Transcript.Decoded, Transcript.Failure)
validate = |trace| {
    if List.len(trace.moves) > 512 { Err(Transcript.Failure.TooManyMoves) }
    else match play(Go9.start, trace.moves, 0) {
        Err(problem) => Err(problem)
        Ok(state) => match GoText.score(state, trace.dead, trace.komi_half) {
            Err(problem) => Err(Transcript.Failure.ScoreRefused(problem))
            Ok(score) => match validate_anchors(trace.dead, 0) {
                Err(problem) => Err(problem)
                Ok(_) => Ok({ trace, state, score })
            }
        }
    }
}

scored : Str -> Bool
scored = |wire| match Transcript.decode(wire) {
    Err(_) => Bool.False
    Ok(decoded) => match (decoded.state.status, Transcript.export(decoded.trace)) {
        (Go9.Status.ScoringReady, Ok(again)) =>
            again == wire and decoded.state.ply == 4 and decoded.trace.komi_half == 15 and
            decoded.trace.moves == ["A9", "J1", "pass", "pass"] and decoded.trace.dead == ["J1"] and
            decoded.score == "Black: 81 | White: 7.5 (komi 7.5)\nStones B1/W0 | Territory B80/W0 | Neutral 0\nBlack wins."
        _ => Bool.False
    }
}
expect scored("go9-v1|15|A9,J1,pass,pass|J1")

expect match Transcript.decode("go9-v1|15|A9,J1,pass,pass|-") {
    Ok(decoded) => List.is_empty(decoded.trace.dead) and
        decoded.score == "Black: 1 | White: 8.5 (komi 7.5)\nStones B1/W1 | Territory B0/W0 | Neutral 79\nWhite wins."
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,A9,pass,pass|-") {
    Err(Transcript.Failure.Turn({ ordinal: 2, reason: Transcript.TurnIssue.Refused(GoText.Failure.TurnRefused(Go9.Failure.Occupied)) })) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,j1,pass,pass|-") {
    Err(Transcript.Failure.Turn({ ordinal: 2, reason: Transcript.TurnIssue.NonCanonical })) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,I1,pass,pass|-") {
    Err(Transcript.Failure.Turn({ ordinal: 2, reason: Transcript.TurnIssue.Refused(GoText.Failure.BadCoordinate) })) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,J1,pass,pass,A8|-") {
    Err(Transcript.Failure.Turn({ ordinal: 5, reason: Transcript.TurnIssue.Refused(GoText.Failure.Finished) })) => Bool.True
    _ => Bool.False
}
expect match Transcript.export({ komi_half: 15, moves: ["A9", "J1", "pass"], dead: [] }) {
    Err(Transcript.Failure.ScoreRefused(GoText.Failure.ScoreRefused(Go9.ScoreFailure.NotReady))) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|163|pass,pass|-") {
    Err(Transcript.Failure.ScoreRefused(GoText.Failure.ScoreRefused(Go9.ScoreFailure.InvalidKomi))) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,J1,pass,pass|J2") {
    Err(Transcript.Failure.ScoreRefused(GoText.Failure.ScoreRefused(Go9.ScoreFailure.NoStoneAtAnchor))) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,J1,pass,pass|J1,I2") {
    Err(Transcript.Failure.ScoreRefused(GoText.Failure.BadDeadAnchor(2))) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|A9,J1,pass,pass|j1") {
    Err(Transcript.Failure.NonCanonicalAnchor(1)) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v2|15|pass,pass|-") {
    Err(Transcript.Failure.UnknownVersion) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|015|pass,pass|-") {
    Err(Transcript.Failure.BadKomiText) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("go9-v1|15|pass,pass|-|White wins") {
    Err(Transcript.Failure.BadFrame) => Bool.True
    _ => Bool.False
}
expect match Transcript.export({ komi_half: 15, moves: List.repeat("pass", 513), dead: [] }) {
    Err(Transcript.Failure.TooManyMoves) => Bool.True
    _ => Bool.False
}

typed_moves = [
    Go9.Action.Place({ player: Go9.Player.Black, at: { x: 0, y: 0 } }),
    Go9.Action.Place({ player: Go9.Player.White, at: { x: 8, y: 8 } }),
    Go9.Action.Pass(Go9.Player.Black),
    Go9.Action.Pass(Go9.Player.White),
]

expect match Transcript.export_typed({ komi_half: 15, moves: typed_moves, dead: [{ x: 8, y: 8 }] }) {
    Ok(wire) => wire == "go9-v1|15|A9,J1,pass,pass|J1" and scored(wire)
    Err(_) => Bool.False
}

expect match Transcript.export_typed({ komi_half: 15, moves: [Go9.Action.Pass(Go9.Player.White)], dead: [] }) {
    Err(Transcript.TypedFailure.Illegal(problem)) => match problem.reason {
        Go9.Failure.WrongPlayer => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Transcript.export_typed({ komi_half: 15, moves: typed_moves, dead: [{ x: 8, y: 9 }] }) {
    Err(Transcript.TypedFailure.Score(Go9.ScoreFailure.AnchorOutOfBounds)) => Bool.True
    _ => Bool.False
}

expect match Transcript.decode_typed("go9-v1|15|A9,J1,pass,pass|J1") {
    Err(_) => Bool.False
    Ok(decoded) => match (List.get(decoded.trace.moves, 1), List.get(decoded.trace.moves, 3), List.first(decoded.trace.dead)) {
        (Ok(Go9.Action.Place(stone)), Ok(Go9.Action.Pass(Go9.Player.White)), Ok(anchor)) =>
            match (stone.player, Transcript.export_typed(decoded.trace)) {
                (Go9.Player.White, Ok(wire)) =>
                    stone.at.x == 8 and stone.at.y == 8 and anchor.x == 8 and anchor.y == 8 and
                    wire == "go9-v1|15|A9,J1,pass,pass|J1" and List.len(decoded.trace.moves) == 4 and decoded.state.ply == 4
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect match Transcript.decode_typed("go9-v1|15|pass,pass|-") {
    Ok(decoded) => match List.first(decoded.trace.moves) {
        Ok(Go9.Action.Pass(Go9.Player.Black)) => List.is_empty(decoded.trace.dead) and decoded.state.ply == 2
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match Transcript.decode_typed("go9-v1|15|A9,A9,pass,pass|-") {
    Err(Transcript.Failure.Turn(problem)) => problem.ordinal == 2
    _ => Bool.False
}

expect match Transcript.inspect_at("go9-v1|15|A9,J1,pass,pass|J1", 1) {
    Ok(playback) => match (playback.next, playback.score, Go9.tile(playback.state, { x: 0, y: 0 }), Go9.tile(playback.state, { x: 8, y: 8 })) {
        (Ok(Go9.Action.Place(stone)), Err(NotAtEnd), Ok(Go9.Tile.BlackStone), Ok(Go9.Tile.Empty)) =>
            match stone.player {
                Go9.Player.White => stone.at.x == 8 and stone.at.y == 8 and playback.state.ply == 1
                _ => Bool.False
            }
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match Transcript.inspect_at("go9-v1|15|pass,pass|-", 0) {
    Ok(playback) => match (playback.next, playback.score) {
        (Ok(Go9.Action.Pass(Go9.Player.Black)), Err(NotAtEnd)) => playback.state.ply == 0
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match Transcript.inspect_at("go9-v1|15|pass,pass|-", 2) {
    Ok(playback) => match (playback.next, playback.score) {
        (Err(AtEnd), Ok(score)) => score != "" and playback.state.ply == 2
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect {
    beyond = match Transcript.inspect_at("go9-v1|15|pass,pass|-", 3) {
        Err(Transcript.PlaybackFailure.OutOfRange) => Bool.True
        _ => Bool.False
    }
    invalid = match Transcript.inspect_at("go9-v1|15|A9,A9,pass,pass|-", 0) {
        Err(Transcript.PlaybackFailure.InvalidRecord(Transcript.Failure.Turn(problem))) => problem.ordinal == 2
        _ => Bool.False
    }
    beyond and invalid
}

expect match Transcript.inspect_ordered("go9-v1|15|A9,J1,pass,pass|J1", [0, 1, 2, 4]) {
    Ok([initial, first, second, final]) => match (initial.score, first.score, second.score, final.score, final.next) {
        (Err(NotAtEnd), Err(NotAtEnd), Err(NotAtEnd), Ok(points), Err(AtEnd)) =>
            initial.state.ply == 0 and first.state.ply == 1 and second.state.ply == 2 and final.state.ply == 4 and
            points != "" and
            match (Go9.tile(first.state, { x: 8, y: 8 }), Go9.tile(second.state, { x: 8, y: 8 })) {
                (Ok(Go9.Tile.Empty), Ok(Go9.Tile.WhiteStone)) => Bool.True
                _ => Bool.False
            }
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    repeated = match Transcript.inspect_ordered("go9-v1|15|pass,pass|-", [0, 0]) {
        Err(Transcript.CheckpointFailure.NonIncreasing) => Bool.True
        _ => Bool.False
    }
    after_end = match Transcript.inspect_ordered("go9-v1|15|pass,pass|-", [2, 3]) {
        Err(Transcript.CheckpointFailure.Playback(Transcript.PlaybackFailure.OutOfRange)) => Bool.True
        _ => Bool.False
    }
    repeated and after_end
}

expect {
    empty_but_invalid = match Transcript.inspect_ordered("go9-v1|15|A9,A9,pass,pass|-", []) {
        Err(Transcript.CheckpointFailure.Playback(Transcript.PlaybackFailure.InvalidRecord(Transcript.Failure.Turn(problem)))) => problem.ordinal == 2
        _ => Bool.False
    }
    too_many = match Transcript.inspect_ordered("go9-v1|15|pass,pass|-", [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
        17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
    ]) {
        Err(Transcript.CheckpointFailure.TooManyCheckpoints) => Bool.True
        _ => Bool.False
    }
    empty_but_invalid and too_many
}

handicap_wire : Str
handicap_wire = "go9-handicap-v1|15|C7,G3|pass,pass|-"

expect match Transcript.decode_handicap(handicap_wire) {
    Err(_) => Bool.False
    Ok(decoded) => match (List.first(decoded.trace.moves), Transcript.export_handicap(decoded.trace), Go9.tile(decoded.state, { x: 2, y: 2 })) {
        (Ok(Go9.Action.Pass(Go9.Player.White)), Ok(wire), Ok(Go9.Tile.BlackStone)) =>
            wire == handicap_wire and decoded.state.ply == 2 and Str.contains(decoded.score, "Black: 81")
        _ => Bool.False
    }
}

expect match (
    Transcript.decode_handicap("go9-handicap-v1|0|c7,G3|pass,pass|-"),
    Transcript.decode_handicap("go9-handicap-v1|0|C7,C7|pass,pass|-"),
    Transcript.decode_handicap("go9-handicap-v1|0|C7,G3|C7,pass,pass|-"),
) {
    (Err(Transcript.HandicapWireFailure.BadSetupCoordinate(first)),
        Err(Transcript.HandicapWireFailure.BadSetup(Go9.HandicapFailure.Duplicate)),
        Err(Transcript.HandicapWireFailure.Record(Transcript.Failure.Turn(rejected)))) =>
        first == 1 and rejected.ordinal == 1
    _ => Bool.False
}

expect match Transcript.export_handicap({
    setup: [{ x: 2, y: 2 }, { x: 6, y: 6 }],
    komi_half: 0,
    moves: [Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)],
    dead: [],
}) {
    Err(Transcript.HandicapWireFailure.IllegalTurn(rejected)) => match rejected.reason {
        Go9.Failure.WrongPlayer => rejected.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Transcript.inspect_handicap_at(handicap_wire, 0) {
    Err(_) => Bool.False
    Ok(opening) => match (opening.next, opening.score, Go9.tile(opening.state, { x: 6, y: 6 })) {
        (Ok(Go9.Action.Pass(Go9.Player.White)), Err(NotAtEnd), Ok(Go9.Tile.BlackStone)) =>
            opening.state.ply == 0
        _ => Bool.False
    }
}

expect match (Transcript.inspect_handicap_at(handicap_wire, 1),
    Transcript.inspect_handicap_at(handicap_wire, 2), Transcript.inspect_handicap_at(handicap_wire, 3)) {
    (Ok(mid), Ok(closed), Err(Transcript.HandicapPlaybackFailure.Playback(Transcript.PlaybackFailure.OutOfRange))) =>
        match (mid.next, mid.score, closed.next, closed.score) {
            (Ok(Go9.Action.Pass(Go9.Player.Black)), Err(NotAtEnd), Err(AtEnd), Ok(summary)) =>
                mid.state.ply == 1 and closed.state.ply == 2 and Str.contains(summary, "Black: 81")
            _ => Bool.False
        }
    _ => Bool.False
}

expect match Transcript.inspect_handicap_ordered(handicap_wire, [0, 1, 2]) {
    Err(_) => Bool.False
    Ok(frames) => match (List.get(frames, 0), List.get(frames, 1), List.get(frames, 2)) {
        (Ok(first), Ok(second), Ok(last)) => match (
            first.next, first.score, second.next, second.score, last.next, last.score,
            Go9.tile(first.state, { x: 2, y: 2 }),
        ) {
            (Ok(Go9.Action.Pass(Go9.Player.White)), Err(NotAtEnd),
                Ok(Go9.Action.Pass(Go9.Player.Black)), Err(NotAtEnd),
                Err(AtEnd), Ok(score), Ok(Go9.Tile.BlackStone)) =>
                List.len(frames) == 3 and first.state.ply == 0 and second.state.ply == 1
                    and last.state.ply == 2 and Str.contains(score, "Black: 81")
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (Transcript.inspect_handicap_ordered(handicap_wire, [1, 1]),
    Transcript.inspect_handicap_ordered(handicap_wire, [0, 3])) {
    (Err(Transcript.HandicapCheckpointFailure.Checkpoints(Transcript.CheckpointFailure.NonIncreasing)),
        Err(Transcript.HandicapCheckpointFailure.Checkpoints(Transcript.CheckpointFailure.Playback(Transcript.PlaybackFailure.OutOfRange)))) => Bool.True
    _ => Bool.False
}

expect match (Transcript.inspect_handicap_ordered("no record", []),
    Transcript.inspect_handicap_ordered(handicap_wire, List.repeat(0, 33))) {
    (Err(Transcript.HandicapCheckpointFailure.InvalidRecord(Transcript.HandicapWireFailure.Record(Transcript.Failure.BadFrame))),
        Err(Transcript.HandicapCheckpointFailure.Checkpoints(Transcript.CheckpointFailure.TooManyCheckpoints))) => Bool.True
    _ => Bool.False
}
