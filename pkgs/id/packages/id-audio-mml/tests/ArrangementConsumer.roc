import mml.Arrangement
import mml.Track
import mml.Midi

ArrangementConsumer := {}.{}

phrase : Track.Timeline
phrase = { length_ticks: 12, events: [{ start_tick: 2, duration_ticks: 3, midi: 60 },
    { start_tick: 6, duration_ticks: 1, midi: 62 }] }

expect match Arrangement.repeat(phrase, 3, 4) {
    Ok(line) => line.length_ticks == 44 and List.map(line.events, |n| (n.start_tick, n.duration_ticks, n.midi)) ==
        [(2, 3, 60), (6, 1, 62), (18, 3, 60), (22, 1, 62), (34, 3, 60), (38, 1, 62)]
    _ => Bool.False
}

expect match (Arrangement.repeat(phrase, 1, 12288), Arrangement.repeat({ length_ticks: 4, events: [] }, 2, 3)) {
    (Ok(one), Ok(silent)) => one.length_ticks == 12 and List.len(one.events) == 2 and
        silent.length_ticks == 11 and List.len(silent.events) == 0
    _ => Bool.False
}

expect match (Arrangement.repeat(phrase, 0, 0), Arrangement.repeat(phrase, 129, 0),
    Arrangement.repeat(phrase, 2, 12289), Arrangement.repeat({ ..phrase, length_ticks: 12289 }, 1, 0)) {
    (Err(Arrangement.Failure.InvalidCount), Err(Arrangement.Failure.InvalidCount),
        Err(Arrangement.Failure.InvalidGap), Err(Arrangement.Failure.InvalidPhrase)) => Bool.True
    _ => Bool.False
}

expect match (Arrangement.repeat(phrase, 65, 0), Arrangement.repeat(phrase, 2, 12265),
    Arrangement.repeat(phrase, 64, 0)) {
    (Err(Arrangement.Failure.TooManyEvents), Err(Arrangement.Failure.OutputTooLong), Ok(line)) =>
        line.length_ticks == 768 and List.len(line.events) == 128
    _ => Bool.False
}

expect match (Arrangement.repeat({ ..phrase, events: [{ start_tick: 2, duration_ticks: 3, midi: 60 },
    { start_tick: 4, duration_ticks: 1, midi: 62 }] }, 1, 0),
    Arrangement.repeat({ ..phrase, events: [{ start_tick: 18446744073709551615, duration_ticks: 1, midi: 60 }] }, 1, 0),
    Arrangement.repeat({ ..phrase, events: [{ start_tick: 0, duration_ticks: 1, midi: 128 }] }, 1, 0)) {
    (Err(Arrangement.Failure.BadEvent(1)), Err(Arrangement.Failure.BadEvent(0)),
        Err(Arrangement.Failure.BadEvent(0))) => Bool.True
    _ => Bool.False
}

expect match Arrangement.repeat(phrase, 2, 3) {
    Ok(output) => match Midi.encode(output, 120) {
        Ok(bytes) => List.take_first(bytes, 4) == [77, 84, 104, 100] and List.len(bytes) > 22
        _ => Bool.False
    }
    _ => Bool.False
}
