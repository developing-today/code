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
        Ok(_) => {
            dead = if List.is_empty(trace.dead) { "-" } else { Str.join_with(trace.dead, ",") }
            Ok(Str.join_with(["go9-v1", trace.komi_half.to_str(), Str.join_with(trace.moves, ","), dead], "|"))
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
