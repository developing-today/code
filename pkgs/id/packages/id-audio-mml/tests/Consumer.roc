import mml.Track
import mml.Tempo
import mml.Source
import mml.Midi
import mml.TempoMap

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

expect match Source.parse("r8 c4 r8") {
    Err(_) => Bool.False
    Ok(line) => match Midi.encode(line, 120) {
        Ok(bytes) => bytes == [77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 16,
            77, 84, 114, 107, 0, 0, 0, 19, 0, 255, 81, 3, 7, 161, 32,
            8, 144, 60, 80, 16, 128, 60, 0, 8, 255, 47, 0]
        Err(_) => Bool.False
    }
}

expect match Source.parse("r1.r1.") {
    Err(_) => Bool.False
    Ok(line) => match Midi.encode(line, 120) {
        Ok(bytes) => bytes == [77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 16,
            77, 84, 114, 107, 0, 0, 0, 12, 0, 255, 81, 3, 7, 161, 32, 129, 64, 255, 47, 0]
        Err(_) => Bool.False
    }
}

midi_note : U64, U64, U64 -> Track.NoteEvent
midi_note = |start_tick, duration_ticks, midi| { start_tick, duration_ticks, midi }

expect {
    overlap : Track.Timeline
    overlap = { events: [midi_note(0, 8, 60), midi_note(7, 4, 62)], length_ticks: 16 }
    zero : Track.Timeline
    zero = { events: [midi_note(0, 0, 60)], length_ticks: 16 }
    high : Track.Timeline
    high = { events: [midi_note(0, 1, 128)], length_ticks: 16 }
    match (Midi.encode(overlap, 120), Midi.encode(zero, 120), Midi.encode(high, 120)) {
        (Err(Midi.Failure.BadEvent(1)), Err(Midi.Failure.BadEvent(0)), Err(Midi.Failure.BadEvent(0))) => Bool.True
        _ => Bool.False
    }
}

expect {
    huge : Track.Timeline
    huge = { events: [], length_ticks: 12289 }
    empty : Track.Timeline
    empty = { events: [], length_ticks: 0 }
    too_many : Track.Timeline
    too_many = { events: List.repeat(midi_note(0, 1, 60), 129), length_ticks: 128 }
    match (Midi.encode(huge, 120), Midi.encode(empty, 19), Midi.encode(too_many, 120)) {
        (Err(Midi.Failure.BadTimeline), Err(Midi.Failure.BadTempo), Err(Midi.Failure.BadTimeline)) => Bool.True
        _ => Bool.False
    }
}

expect match Source.parse("l8 c r d4 e") {
    Ok(line) => line.length_ticks == 40 and
        List.map(line.events, |event| (event.start_tick, event.duration_ticks)) == [(0, 8), (16, 16), (32, 8)]
    Err(_) => Bool.False
}

expect match Source.parse("L8. c r4 d. l16 e") {
    Ok(line) => line.length_ticks == 44 and
        List.map(line.events, |event| (event.start_tick, event.duration_ticks)) == [(0, 12), (28, 12), (40, 4)]
    Err(_) => Bool.False
}

expect match (Source.parse("l"), Source.parse("l0"), Source.parse("l 8"), Source.parse("c l64")) {
    (Err(Source.Failure.BadLength(1)), Err(Source.Failure.BadLength(1)),
        Err(Source.Failure.BadLength(1)), Err(Source.Failure.BadLength(3))) => Bool.True
    _ => Bool.False
}

expect {
    full = Str.join_with(List.repeat("c", 128), "")
    match (Source.parse(Str.join_with([full, "l32"], "")), Source.parse(Str.join_with([full, "l32c"], ""))) {
        (Ok(line), Err(Source.Failure.TooManyTokens)) =>
            List.len(line.events) == 128 and line.length_ticks == 2048
        _ => Bool.False
    }
}

change : U64, U64 -> TempoMap.Change
change = |tick, bpm| { tick, bpm }

expect {
    map = [change(0, 120), change(16, 60)]
    match (TempoMap.at(map, 0), TempoMap.at(map, 16), TempoMap.at(map, 24), TempoMap.span(map, 8, 24)) {
        (Ok(0), Ok(500_000), Ok(1_000_000), Ok(750_000)) => Bool.True
        _ => Bool.False
    }
}

expect {
    map = [change(0, 123), change(1, 117)]
    match (TempoMap.at(map, 1), TempoMap.at(map, 2), TempoMap.span(map, 0, 1), TempoMap.span(map, 1, 2)) {
        (Ok(30_487), Ok(62_539), Ok(left), Ok(right)) => left + right == 62_539
        _ => Bool.False
    }
}

expect match (
    TempoMap.at([], 0),
    TempoMap.at([change(1, 120)], 0),
    TempoMap.at([change(0, 120), change(0, 60)], 0),
    TempoMap.at([change(0, 120), change(90, 401)], 10),
    TempoMap.at([change(0, 120), change(12289, 60)], 0),
    TempoMap.at(List.repeat(change(0, 120), 129), 0),
) {
    (Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.InvalidMap),
        Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.InvalidMap),
        Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.InvalidMap)) => Bool.True
    _ => Bool.False
}

expect {
    map = [change(0, 20)]
    match (TempoMap.at(map, 12288), TempoMap.at(map, 12289), TempoMap.span(map, 4, 3)) {
        (Ok(2_304_000_000), Err(TempoMap.Failure.Outside), Err(TempoMap.Failure.Reversed)) => Bool.True
        _ => Bool.False
    }
}

expect match Source.parse("r8 c8 d8 r8") {
    Err(_) => Bool.False
    Ok(line) => match Midi.encode_with_tempos(line, [
        change(0, 120), change(4, 60), change(12, 240), change(16, 120), change(28, 60), change(32, 120),
    ]) {
        Ok(bytes) => bytes == [
            77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 16,
            77, 84, 114, 107, 0, 0, 0, 62,
            0, 255, 81, 3, 7, 161, 32,
            4, 255, 81, 3, 15, 66, 64,
            4, 144, 60, 80,
            4, 255, 81, 3, 3, 208, 144,
            4, 128, 60, 0,
            0, 255, 81, 3, 7, 161, 32,
            0, 144, 62, 80,
            8, 128, 62, 0,
            4, 255, 81, 3, 15, 66, 64,
            4, 255, 81, 3, 7, 161, 32,
            0, 255, 47, 0,
        ]
        Err(_) => Bool.False
    }
}

expect {
    empty : Track.Timeline
    empty = { events: [], length_ticks: 0 }
    match (Midi.encode(empty, 120), Midi.encode_with_tempos(empty, [change(0, 120)])) {
        (Ok(old), Ok(new)) => old == new and List.len(new) == 33
        _ => Bool.False
    }
}

expect {
    line : Track.Timeline
    line = { events: [midi_note(0, 8, 60), midi_note(7, 4, 62)], length_ticks: 16 }
    match (Midi.encode_with_tempos(line, [change(0, 120), change(4, 60)]),
        Midi.encode_with_tempos(line, [change(0, 120), change(17, 60)]),
        Midi.encode_with_tempos(line, [change(0, 120), change(4, 0)]),
        Midi.encode_with_tempos(line, [])) {
        (Err(Midi.Failure.BadEvent(1)), Err(Midi.Failure.BadTempo),
            Err(Midi.Failure.BadTempo), Err(Midi.Failure.BadTempo)) => Bool.True
        _ => Bool.False
    }
}

expect {
    line : Track.Timeline
    line = { events: [], length_ticks: 127 }
    map = List.map_with_index(List.repeat(120.U64, 128), |bpm, index| change(index, bpm))
    match Midi.encode_with_tempos(line, map) {
        Ok(bytes) => List.len(bytes) == 922 and List.get(bytes, 20) == Ok(3) and List.get(bytes, 21) == Ok(132)
        Err(_) => Bool.False
    }
}

tempo_pairs : List(TempoMap.Change) -> List((U64, U64))
tempo_pairs = |entries| List.map(entries, |entry| (entry.tick, entry.bpm))

expect match Source.parse_with_tempos("t90 r8 T60 c8 t240 r8 t120", 100) {
    Ok(score) => score.timeline.length_ticks == 24 and
        List.map(score.timeline.events, |event| (event.start_tick, event.duration_ticks, event.midi)) == [(8, 8, 60)] and
        tempo_pairs(score.tempos) == [(0, 90), (8, 60), (16, 240), (24, 120)]
    Err(_) => Bool.False
}

expect match Source.parse_with_tempos("l8. r t180t240 c4 t100", 120) {
    Ok(score) => score.timeline.length_ticks == 28 and tempo_pairs(score.tempos) == [(0, 120), (12, 240), (28, 100)]
    Err(_) => Bool.False
}

expect match (Source.parse("t120c"), Source.parse_with_tempos("t120c", 19),
    Source.parse_with_tempos("c T401", 120), Source.parse_with_tempos("r t020", 120),
    Source.parse_with_tempos("t4000c", 120), Source.parse_with_tempos("t", 120)) {
    (Err(Source.Failure.UnexpectedByte(0)), Err(Source.TempoFailure.InvalidInitialTempo),
        Err(Source.TempoFailure.BadTempo(3)), Err(Source.TempoFailure.BadTempo(3)),
        Err(Source.TempoFailure.BadTempo(1)), Err(Source.TempoFailure.BadTempo(1))) => Bool.True
    _ => Bool.False
}

expect {
    full = Str.join_with(List.repeat("rt20", 127), "")
    match (Source.parse_with_tempos(full, 120), Source.parse_with_tempos(Str.join_with([full, "rt20"], ""), 120)) {
        (Ok(score), Err(Source.TempoFailure.TooManyTempos(509))) =>
            List.len(score.tempos) == 128 and score.timeline.length_ticks == 2032
        _ => Bool.False
    }
}

expect match (Source.parse("o6 l8. c# r d4"), Source.parse_with_tempos("o6 l8. c# r d4", 123)) {
    (Ok(before), Ok(after)) => before.length_ticks == after.timeline.length_ticks and
        List.map(before.events, |e| (e.start_tick, e.duration_ticks, e.midi)) ==
            List.map(after.timeline.events, |e| (e.start_tick, e.duration_ticks, e.midi)) and
        tempo_pairs(after.tempos) == [(0, 123)]
    _ => Bool.False
}

expect match Source.parse_with_tempos("c8&c8&c4 r4 d8", 120) {
    Ok(score) => score.timeline.length_ticks == 56 and
        List.map(score.timeline.events, |e| (e.start_tick, e.duration_ticks, e.midi)) == [(0, 32, 60), (48, 8, 62)]
    Err(_) => Bool.False
}

expect match Source.parse_with_tempos("o4b+8&t60 >c8", 120) {
    Ok(score) => tempo_pairs(score.tempos) == [(0, 120), (8, 60)] and
        List.map(score.timeline.events, |e| (e.start_tick, e.duration_ticks, e.midi)) == [(0, 16, 72)]
    Err(_) => Bool.False
}

expect match (Source.parse("c&c"), Source.parse_with_tempos("c&d", 120), Source.parse_with_tempos("c&r c", 120),
    Source.parse_with_tempos("&c", 120), Source.parse_with_tempos("c&", 120), Source.parse_with_tempos("c&&c", 120)) {
    (Err(Source.Failure.UnexpectedByte(1)), Err(Source.TempoFailure.BadTie(1)), Err(Source.TempoFailure.BadTie(1)),
        Err(Source.TempoFailure.BadTie(0)), Err(Source.TempoFailure.BadTie(1)), Err(Source.TempoFailure.BadTie(2))) => Bool.True
    _ => Bool.False
}

expect {
    legal = Str.join_with(List.repeat("c32", 128), "&")
    match Source.parse_with_tempos(legal, 120) {
        Ok(score) => List.map(score.timeline.events, |e| e.duration_ticks) == [256] and score.timeline.length_ticks == 256
        Err(_) => Bool.False
    }
}

expect {
    bpm_fixture = [change(0, 120), change(4, 90), change(12, 200)]
    match (
        TempoMap.bpm_at(bpm_fixture, 0), TempoMap.bpm_at(bpm_fixture, 3),
        TempoMap.bpm_at(bpm_fixture, 4), TempoMap.bpm_at(bpm_fixture, 11),
        TempoMap.bpm_at(bpm_fixture, 12), TempoMap.bpm_at(bpm_fixture, 12288),
    ) {
        (Ok(120), Ok(120), Ok(90), Ok(90), Ok(200), Ok(200)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    TempoMap.bpm_at([change(0, 120), change(4, 120), change(4, 90)], 0),
    TempoMap.bpm_at([change(0, 120), change(10, 401)], 0),
    TempoMap.bpm_at([change(0, 120)], 12289),
) {
    (Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.Outside)) => Bool.True
    _ => Bool.False
}

expect {
    seek_map_fixture = [change(0, 120), change(4, 60)]
    match (
        TempoMap.tick_at(seek_map_fixture, 0, 6),
        TempoMap.tick_at(seek_map_fixture, 124999, 6),
        TempoMap.tick_at(seek_map_fixture, 125000, 6),
        TempoMap.tick_at(seek_map_fixture, 187499, 6),
        TempoMap.tick_at(seek_map_fixture, 187500, 6),
        TempoMap.tick_at(seek_map_fixture, 250000, 6),
        TempoMap.tick_at(seek_map_fixture, 250001, 6),
    ) {
        (Ok(0), Ok(3), Ok(4), Ok(4), Ok(5), Ok(6), Err(TempoMap.Failure.Outside)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    TempoMap.tick_at([change(0, 120)], 0, 0),
    TempoMap.tick_at([change(1, 120)], 0, 0),
    TempoMap.tick_at([change(0, 120)], 0, 12289),
) {
    (Ok(0), Err(TempoMap.Failure.InvalidMap), Err(TempoMap.Failure.Outside)) => Bool.True
    _ => Bool.False
}

seek_boundary_round_trip : List(TempoMap.Change), U64, U64 -> Bool
seek_boundary_round_trip = |seek_check_map, seek_check_tick, seek_check_last|
    match TempoMap.at(seek_check_map, seek_check_tick) {
        Err(_) => Bool.False
        Ok(boundary_us) => match TempoMap.tick_at(seek_check_map, boundary_us, seek_check_last) {
            Err(_) => Bool.False
            Ok(exact_tick) => exact_tick == seek_check_tick and if seek_check_tick == 0 {
                boundary_us == 0
            } else { match TempoMap.tick_at(seek_check_map, boundary_us - 1, seek_check_last) {
                Ok(prior_tick) => prior_tick == seek_check_tick - 1
                Err(_) => Bool.False
            } }
        }
    }

expect {
    representative_seek_maps = [
        [change(0, 20)],
        [change(0, 400)],
        [change(0, 137), change(1, 59), change(132, 333), change(512, 173)],
        [change(0, 283), change(128, 20), change(255, 400), change(511, 121)],
    ]
    List.all(representative_seek_maps, |seek_check_map| {
        all_seek_ticks = List.map_with_index(List.repeat(Bool.True, 513), |_, index| index)
        List.all(all_seek_ticks, |tick_index| seek_boundary_round_trip(seek_check_map, tick_index, 512))
    })
}

expect {
    dense_seek_map = List.map_with_index(List.repeat(Bool.True, 128), |_, i|
        change(i * 24, if i % 2 == 0 { 137 } else { 293 }))
    match (TempoMap.at(dense_seek_map, 12288), TempoMap.at(dense_seek_map, 3048)) {
        (Ok(last_us), Ok(last_change_us)) => match (
            TempoMap.tick_at(dense_seek_map, last_us, 12288),
            TempoMap.tick_at(dense_seek_map, last_change_us - 1, 12288),
            TempoMap.tick_at(dense_seek_map, last_change_us, 12288),
        ) {
            (Ok(12288), Ok(3047), Ok(3048)) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    preview_changes = [change(0, 120), change(4, 80), change(8, 80), change(12, 170)]
    match (
        TempoMap.spans(preview_changes, 2, 12), TempoMap.spans(preview_changes, 4, 4),
        TempoMap.spans(preview_changes, 12, 13), TempoMap.spans(preview_changes, 14, 13),
        TempoMap.spans(preview_changes, 0, 12289), TempoMap.spans([change(0, 120), change(9, 0)], 0, 0),
    ) {
        (Ok(rows), Ok([]), Ok(last), Err(TempoMap.Failure.Reversed),
            Err(TempoMap.Failure.Outside), Err(TempoMap.Failure.InvalidMap)) =>
                List.map(rows, |row| (row.start, row.stop, row.bpm)) == [(2, 4, 120), (4, 8, 80), (8, 12, 80)]
                and List.map(last, |row| (row.start, row.stop, row.bpm)) == [(12, 13, 170)]
        _ => Bool.False
    }
}

tempo_preview_partitions : List(TempoMap.Change), U64, U64 -> Bool
tempo_preview_partitions = |changes, lo, hi| match TempoMap.spans(changes, lo, hi) {
    Err(_) => Bool.False
    Ok(rows) => {
        final = List.fold(rows, { cursor: lo, valid: Bool.True }, |state, row| {
            if row.stop <= row.start { { ..state, valid: Bool.False } }
            else {
                agrees = match (TempoMap.bpm_at(changes, row.start), TempoMap.bpm_at(changes, row.stop - 1)) {
                    (Ok(first), Ok(last)) => first == row.bpm and last == row.bpm
                    _ => Bool.False
                }
                { cursor: row.stop, valid: state.valid and agrees and row.start == state.cursor }
            }
        })
        final.valid and final.cursor == hi
    }
}

expect {
    partition_maps = [
        [change(0, 120)],
        [change(0, 20), change(1, 400)],
        [change(0, 123), change(4, 240), change(8, 240), change(12, 80)],
        [change(0, 200), change(12286, 100), change(12287, 20), change(12288, 400)],
    ]
    edges = [0.U64, 1, 3, 4, 7, 8, 12, 12286, 12287, 12288]
    List.all(partition_maps, |changes| List.all(edges, |lo| List.all(edges, |hi|
        if lo > hi { Bool.True } else { tempo_preview_partitions(changes, lo, hi) })))
}

## The rational BPM clock and the integer MIDI clock can differ by a microsecond.
expect {
    midi_clock = [change(0, 137)]
    match (Tempo.at(137, 80), TempoMap.at(midi_clock, 80),
        Tempo.span(137, 64, 80), TempoMap.span(midi_clock, 64, 80),
        TempoMap.tick_at(midi_clock, 2_189_779, 80),
        TempoMap.tick_at(midi_clock, 2_189_780, 80)) {
        (Ok(2_189_781), Ok(2_189_780), Ok(437_957), Ok(437_956), Ok(79), Ok(80)) => Bool.True
        _ => Bool.False
    }
}
