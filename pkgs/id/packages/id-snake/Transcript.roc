import Snake
import SnakeText

## Canonical portable local replay: snake-v1|WIDTH|HEIGHT|SEED|COMMANDS
## Unsigned unpadded decimal fields and comma-separated exact lowercase
## SnakeText commands. A single "-" denotes the empty trace. No newline,
## state, score, clock, signature, or integrity claim is part of the format.
Transcript := {}.{
    Trace := { width : I64, height : I64, seed : U64, commands : List(Str) }.{}
    Decoded := { trace : Trace, state : Snake.State }.{}
    Failure := [TooLong, BadFrame, UnknownVersion, BadDecimal(U64), ReplayRefused(SnakeText.ReplayFailure)].{}

    export : Trace -> Try(Str, Failure)
    export = |trace| match SnakeText.replay(trace.width, trace.height, trace.seed, trace.commands) {
        Err(problem) => Err(Failure.ReplayRefused(problem))
        Ok(_) => {
            commands = if List.is_empty(trace.commands) { "-" } else { Str.join_with(trace.commands, ",") }
            Ok(Str.join_with([
                "snake-v1", trace.width.to_str(), trace.height.to_str(), trace.seed.to_str(), commands,
            ], "|"))
        }
    }

    decode : Str -> Try(Decoded, Failure)
    decode = |wire| {
        if Str.count_utf8_bytes(wire) > 1600 { Err(Failure.TooLong) }
        else {
            fields = Str.split_on(wire, "|")
            if List.len(fields) != 5 { Err(Failure.BadFrame) }
            else if field(fields, 0) != "snake-v1" { Err(Failure.UnknownVersion) }
            else match decimal(field(fields, 1), 1) {
                Err(problem) => Err(problem)
                Ok(width) => match decimal(field(fields, 2), 2) {
                    Err(problem) => Err(problem)
                    Ok(height) => match decimal(field(fields, 3), 3) {
                        Err(problem) => Err(problem)
                        Ok(seed) => {
                            body = field(fields, 4)
                            commands = if body == "-" { [] } else { Str.split_on(body, ",") }
                            replay_decoded({ width: width.to_i64_wrap(), height: height.to_i64_wrap(), seed, commands })
                        }
                    }
                }
            }
        }
    }
}

field : List(Str), U64 -> Str
field = |fields, index| List.get(fields, index) ?? ""

decimal : Str, U64 -> Try(U64, Transcript.Failure)
decimal = |text, ordinal| {
    bytes = Str.to_utf8(text)
    width = List.len(bytes)
    # Canonical fields fit ten decimal digits, which safely accumulate in
    # U64/I64 before the core checks the board and explicit seed bounds.
    if width == 0 or width > 10 or (width > 1 and (List.first(bytes) ?? 0) == 48) {
        Err(Transcript.Failure.BadDecimal(ordinal))
    } else {
        List.fold(bytes, Ok(0), |acc, byte|
            if byte < 48 or byte > 57 { Err(Transcript.Failure.BadDecimal(ordinal)) }
            else match acc {
                Err(problem) => Err(problem)
                Ok(value) => Ok(value * 10 + (byte - 48).to_u64())
            })
    }
}

replay_decoded : Transcript.Trace -> Try(Transcript.Decoded, Transcript.Failure)
replay_decoded = |trace| match SnakeText.replay(trace.width, trace.height, trace.seed, trace.commands) {
    Err(problem) => Err(Transcript.Failure.ReplayRefused(problem))
    Ok(state) => Ok({ trace, state })
}

roundtrip : Transcript.Trace, Str -> Bool
roundtrip = |trace, expected| match Transcript.export(trace) {
    Err(_) => Bool.False
    Ok(wire) => if wire != expected { Bool.False } else match Transcript.decode(wire) {
        Err(_) => Bool.False
        Ok(replayed) => match (replayed.state.status, Transcript.export(replayed.trace)) {
            (Snake.Status.Wall, Ok(again)) =>
                again == expected and replayed.trace.width == 4 and replayed.trace.height == 4 and
                replayed.trace.seed == 1 and replayed.trace.commands == ["keep", "east"] and
                replayed.state.ticks == 2 and List.len(replayed.state.body) == 4 and
                SnakeText.render(replayed.state) == "Snake 4x4\n.*..\noooH\n....\n....\nTicks: 2 | Length: 4 | Growth: 1 | Facing: east | Wall collision"
            _ => Bool.False
        }
    }
}
expect roundtrip({ width: 4, height: 4, seed: 1, commands: ["keep", "east"] }, "snake-v1|4|4|1|keep,east")

expect match Transcript.decode("snake-v1|32|4|2147483646|-") {
    Ok(decoded) => decoded.trace.width == 32 and decoded.trace.seed == 2147483646 and
        List.is_empty(decoded.trace.commands) and decoded.state.ticks == 0
    _ => Bool.False
}

expect match Transcript.decode("snake-v2|4|4|1|keep") {
    Err(Transcript.Failure.UnknownVersion) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("snake-v1|4|4|1|keep|") {
    Err(Transcript.Failure.BadFrame) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("snake-v1|04|4|1|keep") {
    Err(Transcript.Failure.BadDecimal(1)) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("snake-v1|4|4|+1|keep") {
    Err(Transcript.Failure.BadDecimal(3)) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("snake-v1|4|33|1|keep") {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.InvalidStart(Snake.Failure.BoardOutOfRange))) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode("snake-v1|4|4|2147483647|-") {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.InvalidStart(Snake.Failure.InvalidSeed))) => Bool.True
    _ => Bool.False
}

malformed_at : Str, U64 -> Bool
malformed_at = |wire, expected| match Transcript.decode(wire) {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.RejectedInput(problem))) =>
        match problem.reason {
            SnakeText.Failure.Input(SnakeText.InputFailure.UnknownCommand) => problem.ordinal == expected
            _ => Bool.False
        }
    _ => Bool.False
}
expect malformed_at("snake-v1|4|4|1|keep,East", 2)
expect malformed_at("snake-v1|4|4|1|keep,,east", 2)
expect malformed_at("snake-v1|4|4|1|keep,", 2)
expect malformed_at("snake-v1|4|4|1|keep\n", 1)

is_terminal_rejection : Try(Str, Transcript.Failure) -> Bool
is_terminal_rejection = |result| match result {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.RejectedInput(problem))) =>
        match problem.reason {
            SnakeText.Failure.Rejected(Snake.Failure.Finished) => problem.ordinal == 3
            _ => Bool.False
        }
    _ => Bool.False
}
expect is_terminal_rejection(Transcript.export({ width: 4, height: 4, seed: 1, commands: ["keep", "keep", "east"] }))
expect match Transcript.decode("snake-v1|4|4|1|keep,keep,east") {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.RejectedInput(problem))) =>
        match problem.reason {
            SnakeText.Failure.Rejected(Snake.Failure.Finished) => problem.ordinal == 3
            _ => Bool.False
        }
    _ => Bool.False
}
expect match Transcript.decode(Str.concat("snake-v1|4|4|1|", Str.join_with(List.repeat("keep", 257), ","))) {
    Err(Transcript.Failure.ReplayRefused(SnakeText.ReplayFailure.TooManyCommands)) => Bool.True
    _ => Bool.False
}
expect match Transcript.decode(Str.join_with(List.repeat("north", 400), ",")) {
    Err(Transcript.Failure.TooLong) => Bool.True
    _ => Bool.False
}
