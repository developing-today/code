import mml.Track
import mml.Tempo
import mml.Source

Consumer := {}.{}

note : U64, U64, U64, Bool -> Track.Token
note = |oct, pc, n, dotted| Track.Token.Note({ octave: oct, pitch_class: pc, length: { denominator: n, dotted } })

rest : U64, Bool -> Track.Token
rest = |n, dotted| Track.Token.Rest({ denominator: n, dotted })

expect match Track.lower([note(4, 0, 4, Bool.False), rest(8, Bool.True), note(4, 9, 32, Bool.True), rest(2, Bool.False)]) {
    Ok(line) =>
        line.length_ticks == 63
        and List.map(line.events, |e| (e.start_tick, e.duration_ticks, e.midi)) == [(0, 16, 60), (28, 3, 69)]
    Err(_) => Bool.False
}

expect match (Track.lower([]), Track.lower([rest(1, Bool.True)]), Track.lower([note(0, 0, 1, Bool.False), note(8, 11, 2, Bool.False)])) {
    (Ok(empty), Ok(silent), Ok(pitches)) =>
        List.len(empty.events) == 0 and empty.length_ticks == 0
        and List.len(silent.events) == 0 and silent.length_ticks == 96
        and List.map(pitches.events, |e| e.midi) == [12, 119]
    _ => Bool.False
}

expect match (Track.lower([rest(0, Bool.False)]), Track.lower([note(4, 5, 3, Bool.True)]), Track.lower([note(9, 0, 4, Bool.False)]), Track.lower([note(4, 12, 4, Bool.False)])) {
    (Err(Track.Failure.InvalidLength), Err(Track.Failure.InvalidLength), Err(Track.Failure.InvalidPitch), Err(Track.Failure.InvalidPitch)) => Bool.True
    _ => Bool.False
}

expect match (Track.lower(List.repeat(note(4, 0, 1, Bool.True), 128)), Track.lower(List.repeat(rest(1, Bool.True), 129))) {
    (Ok(long), Err(Track.Failure.TooManyTokens)) =>
        long.length_ticks == 12_288 and List.len(long.events) == 128
    _ => Bool.False
}

matches_time : Try(U64, Tempo.Failure), U64 -> Bool
matches_time = |result, expected| match result {
    Ok(time) => time == expected
    Err(_) => Bool.False
}

expect
    matches_time(Tempo.at(120, 16), 500_000)
    and matches_time(Tempo.at(20, 12_288), 2_304_000_000)
    and matches_time(Tempo.at(400, 12_288), 115_200_000)
    and matches_time(Tempo.span(123, 9, 9), 0)

expect
    matches_time(Tempo.at(123, 3), 91_463)
    and matches_time(Tempo.span(123, 0, 1), 30_487)
    and matches_time(Tempo.span(123, 1, 2), 30_488)
    and matches_time(Tempo.span(123, 2, 3), 30_488)
    and matches_time(Tempo.span(123, 1, 3), 60_976)

expect match (Tempo.at(19, 0), Tempo.at(401, 0), Tempo.at(120, 12_289), Tempo.span(120, 2, 1)) {
    (Err(Tempo.Failure.InvalidTempo), Err(Tempo.Failure.InvalidTempo), Err(Tempo.Failure.OutsideTrackLimit), Err(Tempo.Failure.ReversedSpan)) => Bool.True
    _ => Bool.False
}

expect match Source.parse("C r8.\nd32.") {
    Ok(line) =>
        line.length_ticks == 31 and
        List.map(line.events, |e| (e.start_tick, e.duration_ticks, e.midi)) == [(0, 16, 60), (28, 3, 62)]
    Err(_) => Bool.False
}

expect match (Source.parse("c03"), Source.parse("c64"), Source.parse("c4#"), Source.parse("c.."), Source.parse("c✓")) {
    (Err(Source.Failure.BadLength(1)), Err(Source.Failure.BadLength(1)),
     Err(Source.Failure.UnexpectedByte(2)), Err(Source.Failure.UnexpectedByte(2)),
     Err(Source.Failure.UnexpectedByte(1))) => Bool.True
    _ => Bool.False
}

expect match (
    Source.parse(Str.join_with(List.repeat("c", 128), "")),
    Source.parse(Str.join_with(List.repeat("c", 129), "")),
    Source.parse(Str.join_with(List.repeat(" ", 513), "")),
) {
    (Ok(line), Err(Source.Failure.TooManyTokens), Err(Source.Failure.TooManyBytes)) =>
        List.len(line.events) == 128 and line.length_ticks == 2048
    _ => Bool.False
}

expect match Source.parse("a O0c r O8b o4c") {
    Ok(line) =>
        line.length_ticks == 80 and
        List.map(line.events, |e| (e.start_tick, e.midi)) == [(0, 69), (16, 12), (48, 119), (64, 60)]
    Err(_) => Bool.False
}

expect match (Source.parse("o9"), Source.parse("o"), Source.parse("o08"), Source.parse("o 4")) {
    (Err(Source.Failure.BadOctave(1)), Err(Source.Failure.BadOctave(1)),
     Err(Source.Failure.BadOctave(1)), Err(Source.Failure.BadOctave(1))) => Bool.True
    _ => Bool.False
}

expect {
    full = Str.join_with(List.repeat("c", 128), "")
    trailing = Str.join_with([full, "o8"], "")
    too_many = Str.join_with([full, "o8c"], "")
    match (Source.parse(trailing), Source.parse(too_many)) {
        (Ok(line), Err(Source.Failure.TooManyTokens)) =>
            List.len(line.events) == 128 and line.length_ticks == 2048
        _ => Bool.False
    }
}

expect match Source.parse("c>r8d<<e") {
    Ok(line) => line.length_ticks == 56 and
        List.map(line.events, |e| (e.start_tick, e.midi)) == [(0, 60), (24, 74), (40, 52)]
    Err(_) => Bool.False
}

expect match (Source.parse("o0<"), Source.parse(" c O8 >")) {
    (Err(Source.Failure.BadOctave(2)), Err(Source.Failure.BadOctave(6))) => Bool.True
    _ => Bool.False
}

expect {
    full = Str.join_with(List.repeat("c", 128), "")
    match (Source.parse(Str.join_with([full, "><"], "")), Source.parse(Str.join_with([full, "><c"], ""))) {
        (Ok(line), Err(Source.Failure.TooManyTokens)) =>
            List.len(line.events) == 128 and line.length_ticks == 2048
        _ => Bool.False
    }
}

expect match Source.parse("c#8r8 d- b+ c") {
    Ok(line) => line.length_ticks == 64 and
        List.map(line.events, |event| (event.start_tick, event.duration_ticks, event.midi)) ==
            [(0, 8, 61), (16, 16, 61), (32, 16, 72), (48, 16, 60)]
    Err(_) => Bool.False
}

expect match Source.parse("o4c- o5b# A-") {
    Ok(line) => List.map(line.events, |event| event.midi) == [59, 84, 80]
    Err(_) => Bool.False
}

expect match (Source.parse("o0c-"), Source.parse("o8b+"), Source.parse("c##"), Source.parse("r-")) {
    (Err(Source.Failure.BadAccidental(3)), Err(Source.Failure.BadAccidental(3)),
        Err(Source.Failure.UnexpectedByte(2)), Err(Source.Failure.UnexpectedByte(1))) => Bool.True
    _ => Bool.False
}

expect {
    kept = Str.join_with(List.repeat("c#", 128), "")
    overflow = Str.join_with([kept, "c#"], "")
    match (Source.parse(kept), Source.parse(overflow)) {
        (Ok(line), Err(Source.Failure.TooManyTokens)) => List.len(line.events) == 128 and line.length_ticks == 2048
        _ => Bool.False
    }
}
