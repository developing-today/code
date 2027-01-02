# ABI.md drift-audit note (2027-01-02): pure Roc package consumer test.
# Exercises `mml.{Arrangement, Track, Midi, TempoMap, Source}` only;
# defines no host FFI bindings, `wasm32` `web_*` exports, `plaza_*` guest
# ABI v1 symbols, or `roc_init`/`roc_update`/`roc_view` stdio callbacks.
import mml.Arrangement
import mml.Track
import mml.Midi
import mml.TempoMap
import mml.Source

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

tempo_changes : List(TempoMap.Change)
tempo_changes = [{ tick: 0, bpm: 120 }, { tick: 8, bpm: 90 }, { tick: 12, bpm: 60 }]

tempo_pairs : Arrangement.Score -> List((U64, U64))
tempo_pairs = |score| List.map(score.tempos, |change| (change.tick, change.bpm))

expect match Arrangement.repeat_with_tempos(phrase, tempo_changes, 2, 4) {
    Ok(score) => score.timeline.length_ticks == 28 and tempo_pairs(score) ==
        [(0, 120), (8, 90), (12, 60), (16, 120), (24, 90), (28, 60)]
    _ => Bool.False
}

expect match Arrangement.repeat_with_tempos(phrase, tempo_changes, 2, 0) {
    Ok(score) => match Midi.encode_with_tempos(score.timeline, score.tempos) {
        Ok(_) => score.timeline.length_ticks == 24 and tempo_pairs(score) ==
            [(0, 120), (8, 90), (12, 120), (20, 90), (24, 60)]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Arrangement.repeat_with_tempos({ length_ticks: 0, events: [] }, [{ tick: 0, bpm: 120 }], 128, 0) {
    Ok(score) => score.timeline.length_ticks == 0 and tempo_pairs(score) == [(0, 120)]
    _ => Bool.False
}

expect match (Arrangement.repeat_with_tempos(phrase, [], 2, 0),
    Arrangement.repeat_with_tempos(phrase, [{ tick: 0, bpm: 120 }, { tick: 13, bpm: 80 }], 2, 0),
    Arrangement.repeat_with_tempos(phrase, tempo_changes, 64, 1),
    Arrangement.repeat_with_tempos(phrase, tempo_changes, 0, 0)) {
    (Err(Arrangement.TempoFailure.InvalidTempo), Err(Arrangement.TempoFailure.InvalidTempo),
        Err(Arrangement.TempoFailure.TooManyTempos), Err(Arrangement.TempoFailure.InvalidArrangement(Arrangement.Failure.InvalidCount))) =>
        Bool.True
    _ => Bool.False
}

expect match Arrangement.repeat_with_tempos(phrase, tempo_changes, 2, 4) {
    Ok(score) => match (TempoMap.span(score.tempos, 12, 16), TempoMap.span(score.tempos, 16, 24)) {
        (Ok(250000), Ok(250000)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Arrangement.transpose(phrase, Arrangement.Direction.Up, 7) {
    Ok(line) => line.length_ticks == 12 and
        List.map(line.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(2, 3, 67), (6, 1, 69)]
    Err(_) => Bool.False
}

expect match Arrangement.transpose(phrase, Arrangement.Direction.Down, 60) {
    Ok(line) => List.map(line.events, |note| note.midi) == [0, 2]
    Err(_) => Bool.False
}

expect match (Arrangement.transpose(phrase, Arrangement.Direction.Up, 65),
    Arrangement.transpose(phrase, Arrangement.Direction.Up, 66),
    Arrangement.transpose(phrase, Arrangement.Direction.Down, 61)) {
    (Ok(line), Err(Arrangement.TransposeFailure.OutOfRange(1)), Err(Arrangement.TransposeFailure.OutOfRange(0))) =>
        List.map(line.events, |note| note.midi) == [125, 127]
    _ => Bool.False
}

expect match (Arrangement.transpose(phrase, Arrangement.Direction.Down, 128),
    Arrangement.transpose({ ..phrase, length_ticks: 12289 }, Arrangement.Direction.Up, 0),
    Arrangement.transpose({ ..phrase, events: [{ start_tick: 0, duration_ticks: 0, midi: 61 }] },
        Arrangement.Direction.Down, 1)) {
    (Err(Arrangement.TransposeFailure.AmountTooLarge),
        Err(Arrangement.TransposeFailure.InvalidInput(Arrangement.Failure.InvalidPhrase)),
        Err(Arrangement.TransposeFailure.InvalidInput(Arrangement.Failure.BadEvent(0)))) => Bool.True
    _ => Bool.False
}

expect match (Arrangement.transpose(phrase, Arrangement.Direction.Down, 0),
    Arrangement.transpose({ length_ticks: 12, events: [] }, Arrangement.Direction.Up, 127)) {
    (Ok(same), Ok(silent)) => same.length_ticks == phrase.length_ticks and
        List.map(same.events, |note| note.midi) == [60, 62] and
        silent.length_ticks == 12 and List.len(silent.events) == 0
    _ => Bool.False
}

expect match Arrangement.transpose(phrase, Arrangement.Direction.Up, 12) {
    Ok(high) => match Arrangement.repeat_with_tempos(high, tempo_changes, 2, 4) {
        Ok(score) => match Midi.encode_with_tempos(score.timeline, score.tempos) {
            Ok(bytes) => List.map(score.timeline.events, |note| note.midi) == [72, 74, 72, 74] and
                tempo_pairs(score) == [(0, 120), (8, 90), (12, 60), (16, 120), (24, 90), (28, 60)] and
                List.take_first(bytes, 4) == [77, 84, 104, 100]
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Arrangement.stretch(phrase, 3) {
    Ok(line) => match Midi.encode(line, 120) {
        Ok(bytes) => line.length_ticks == 36 and
            List.map(line.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(6, 9, 60), (18, 3, 62)] and
            List.take_first(bytes, 4) == [77, 84, 104, 100]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Arrangement.stretch(phrase, 1),
    Arrangement.stretch({ length_ticks: 96, events: [] }, 128),
    Arrangement.stretch({ length_ticks: 97, events: [] }, 128)) {
    (Ok(line), Ok(silent), Err(Arrangement.StretchFailure.OutputTooLong)) =>
        line.length_ticks == 12 and
        List.map(line.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(2, 3, 60), (6, 1, 62)] and
        silent.length_ticks == 12288 and List.len(silent.events) == 0
    _ => Bool.False
}

expect match (Arrangement.stretch(phrase, 0), Arrangement.stretch(phrase, 129),
    Arrangement.stretch({ ..phrase, length_ticks: 12289 }, 1),
    Arrangement.stretch({ ..phrase, events: [{ start_tick: 11, duration_ticks: 2, midi: 61 }] }, 2)) {
    (Err(Arrangement.StretchFailure.InvalidFactor), Err(Arrangement.StretchFailure.InvalidFactor),
        Err(Arrangement.StretchFailure.InvalidInput(Arrangement.Failure.InvalidPhrase)),
        Err(Arrangement.StretchFailure.InvalidInput(Arrangement.Failure.BadEvent(0)))) => Bool.True
    _ => Bool.False
}

expect match Arrangement.stretch_with_tempos(phrase, tempo_changes, 2) {
    Ok(score) => match Midi.encode_with_tempos(score.timeline, score.tempos) {
        Ok(bytes) => score.timeline.length_ticks == 24 and
            tempo_pairs(score) == [(0, 120), (16, 90), (24, 60)] and
            List.map(score.timeline.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(4, 6, 60), (12, 2, 62)] and
            List.take_first(bytes, 4) == [77, 84, 104, 100]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Arrangement.stretch_with_tempos(phrase, [], 2),
    Arrangement.stretch_with_tempos(phrase, [{ tick: 0, bpm: 120 }, { tick: 13, bpm: 80 }], 2),
    Arrangement.stretch_with_tempos(phrase, tempo_changes, 0)) {
    (Err(Arrangement.StretchScoreFailure.InvalidTempoMap), Err(Arrangement.StretchScoreFailure.InvalidTempoMap),
        Err(Arrangement.StretchScoreFailure.InvalidStretch(Arrangement.StretchFailure.InvalidFactor))) => Bool.True
    _ => Bool.False
}

expect match Arrangement.stretch_with_tempos({ length_ticks: 96, events: [] },
    [{ tick: 0, bpm: 120 }, { tick: 96, bpm: 60 }], 128) {
    Ok(score) => score.timeline.length_ticks == 12288 and List.len(score.timeline.events) == 0 and
        tempo_pairs(score) == [(0, 120), (12288, 60)]
    _ => Bool.False
}

expect {
    left : Arrangement.Score
    left = { timeline: phrase, tempos: tempo_changes }
    right : Arrangement.Score
    right = { timeline: { length_ticks: 5, events: [{ start_tick: 1, duration_ticks: 3, midi: 65 }] },
        tempos: [{ tick: 0, bpm: 150 }, { tick: 5, bpm: 80 }] }
    match (Arrangement.concat_with_tempos(left, right, 0), Arrangement.concat_with_tempos(left, right, 4)) {
        (Ok(adjacent), Ok(gapped)) => match Midi.encode_with_tempos(gapped.timeline, gapped.tempos) {
            Ok(bytes) => adjacent.timeline.length_ticks == 17 and gapped.timeline.length_ticks == 21 and
                tempo_pairs(adjacent) == [(0, 120), (8, 90), (12, 150), (17, 80)] and
                tempo_pairs(gapped) == [(0, 120), (8, 90), (12, 60), (16, 150), (21, 80)] and
                List.map(gapped.timeline.events, |note| note.start_tick) == [2, 6, 17] and
                List.take_first(bytes, 4) == [77, 84, 104, 100]
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    left : Arrangement.Score
    left = { timeline: { length_ticks: 0, events: [] }, tempos: [{ tick: 0, bpm: 90 }] }
    right : Arrangement.Score
    right = { timeline: phrase, tempos: tempo_changes }
    late : Arrangement.Score
    late = { timeline: phrase, tempos: [{ tick: 0, bpm: 120 }, { tick: 13, bpm: 90 }] }
    match (Arrangement.concat_with_tempos(left, right, 0), Arrangement.concat_with_tempos(left, late, 0),
        Arrangement.concat_with_tempos(left, { ..right, tempos: [] }, 0)) {
        (Ok(score), Err(Arrangement.TempoFailure.InvalidTempo), Err(Arrangement.TempoFailure.InvalidTempo)) =>
            score.timeline.length_ticks == 12 and tempo_pairs(score) == [(0, 120), (8, 90), (12, 60)]
        _ => Bool.False
    }
}

expect {
    left : Arrangement.Score
    left = { timeline: { length_ticks: 64, events: [] },
        tempos: List.map_with_index(List.repeat(Bool.True, 65), |_, tick| { tick, bpm: 120 }) }
    right : Arrangement.Score
    right = { timeline: { length_ticks: 63, events: [] },
        tempos: List.map_with_index(List.repeat(Bool.True, 64), |_, tick| { tick, bpm: 90 }) }
    match (Arrangement.concat_with_tempos(left, right, 0), Arrangement.concat_with_tempos(left, right, 1)) {
        (Ok(score), Err(Arrangement.TempoFailure.TooManyTempos)) => match Midi.encode_with_tempos(score.timeline, score.tempos) {
            Ok(bytes) => score.timeline.length_ticks == 127 and List.len(score.timeline.events) == 0
                and List.len(score.tempos) == 128 and
                List.all(List.map_with_index(score.tempos, |change, tick|
                    change.tick == tick and change.bpm == (if tick < 64 { 120 } else { 90 })), |matched| matched)
                and List.take_first(bytes, 4) == [77, 84, 104, 100]
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    clip_phrase : Track.Timeline
    clip_phrase = { length_ticks: 20, events: [
        { start_tick: 2, duration_ticks: 6, midi: 60 },
        { start_tick: 10, duration_ticks: 5, midi: 64 },
    ] }
    match (Arrangement.clip(clip_phrase, 4, 12), Arrangement.clip(clip_phrase, 8, 10), Arrangement.clip(clip_phrase, 1, 18)) {
        (Ok(cut), Ok(rest), Ok(full)) =>
            cut.length_ticks == 8 and List.map(cut.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(0, 4, 60), (6, 2, 64)]
            and rest.length_ticks == 2 and List.len(rest.events) == 0 and full.length_ticks == 17
            and List.map(full.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(1, 6, 60), (9, 5, 64)]
        _ => Bool.False
    }
}

expect {
    clip_invalid : Track.Timeline
    clip_invalid = { length_ticks: 20, events: [{ start_tick: 2, duration_ticks: 0, midi: 60 }] }
    clip_quiet : Track.Timeline
    clip_quiet = { length_ticks: 20, events: [] }
    match (Arrangement.clip(clip_quiet, 20, 20), Arrangement.clip(clip_quiet, 4, 2), Arrangement.clip(clip_quiet, 0, 21),
        Arrangement.clip(clip_invalid, 20, 20)) {
        (Ok(empty), Err(Arrangement.ClipFailure.InvalidWindow), Err(Arrangement.ClipFailure.InvalidWindow),
         Err(Arrangement.ClipFailure.InvalidInput(Arrangement.Failure.BadEvent(0)))) =>
            empty.length_ticks == 0 and List.len(empty.events) == 0
        _ => Bool.False
    }
}

expect {
    tempo_clip_input : Arrangement.Score
    tempo_clip_input = { timeline: { length_ticks: 24, events: [{ start_tick: 2, duration_ticks: 14, midi: 60 }] },
        tempos: [{ tick: 0, bpm: 120 }, { tick: 4, bpm: 100 }, { tick: 8, bpm: 160 },
            { tick: 12, bpm: 90 }, { tick: 20, bpm: 200 }] }
    match (Arrangement.clip_with_tempos(tempo_clip_input, 6, 12), Arrangement.clip_with_tempos(tempo_clip_input, 8, 8)) {
        (Ok(window), Ok(empty_window)) => match Midi.encode_with_tempos(window.timeline, window.tempos) {
            Ok(bytes) => window.timeline.length_ticks == 6
                and List.map(window.timeline.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(0, 6, 60)]
                and List.map(window.tempos, |change| (change.tick, change.bpm)) == [(0, 100), (2, 160)]
                and empty_window.timeline.length_ticks == 0
                and List.map(empty_window.tempos, |change| (change.tick, change.bpm)) == [(0, 160)]
                and List.take_first(bytes, 4) == [77, 84, 104, 100]
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    tempo_clip_quiet : Track.Timeline
    tempo_clip_quiet = { length_ticks: 8, events: [] }
    match (
        Arrangement.clip_with_tempos({ timeline: tempo_clip_quiet, tempos: [{ tick: 1, bpm: 120 }] }, 0, 4),
        Arrangement.clip_with_tempos({ timeline: tempo_clip_quiet, tempos: [{ tick: 0, bpm: 120 }, { tick: 9, bpm: 160 }] }, 1, 4),
        Arrangement.clip_with_tempos({ timeline: tempo_clip_quiet, tempos: [{ tick: 0, bpm: 120 }] }, 0, 9),
    ) {
        (Err(Arrangement.ClipScoreFailure.InvalidTempoMap), Err(Arrangement.ClipScoreFailure.InvalidTempoMap),
            Err(Arrangement.ClipScoreFailure.InvalidClip(Arrangement.ClipFailure.InvalidWindow))) => Bool.True
        _ => Bool.False
    }
}

expect {
    retrograde_input : Track.Timeline
    retrograde_input = { length_ticks: 20, events: [
        { start_tick: 2, duration_ticks: 3, midi: 60 },
        { start_tick: 9, duration_ticks: 4, midi: 67 },
    ] }
    match Arrangement.retrograde(retrograde_input) {
        Err(_) => Bool.False
        Ok(reversed_score) => match Arrangement.retrograde(reversed_score) {
            Err(_) => Bool.False
            Ok(restored_score) =>
                reversed_score.length_ticks == 20 and restored_score.length_ticks == 20
                and List.map(reversed_score.events, |note| (note.start_tick, note.duration_ticks, note.midi))
                    == [(7, 4, 67), (15, 3, 60)]
                and List.map(restored_score.events, |note| (note.start_tick, note.duration_ticks, note.midi))
                    == [(2, 3, 60), (9, 4, 67)]
        }
    }
}

expect match (Arrangement.retrograde({ length_ticks: 12, events: [] }),
    Arrangement.retrograde({ length_ticks: 4, events: [{ start_tick: 3, duration_ticks: 2, midi: 60 }] })) {
    (Ok(silent_score), Err(Arrangement.Failure.BadEvent(0))) =>
        silent_score.length_ticks == 12 and List.len(silent_score.events) == 0
    _ => Bool.False
}

expect {
    tempo_mirror_input : Arrangement.Score
    tempo_mirror_input = { timeline: { length_ticks: 12, events: [{ start_tick: 2, duration_ticks: 4, midi: 64 }] },
        tempos: [{ tick: 0, bpm: 120 }, { tick: 4, bpm: 90 }, { tick: 10, bpm: 150 }, { tick: 12, bpm: 200 }] }
    match Arrangement.retrograde_with_tempos(tempo_mirror_input) {
        Err(_) => Bool.False
        Ok(tempo_mirrored_score) => match (
            TempoMap.at(tempo_mirror_input.tempos, 12),
            TempoMap.at(tempo_mirrored_score.tempos, 12),
        ) {
            (Ok(before_duration), Ok(after_duration)) => before_duration == after_duration
                and tempo_pairs(tempo_mirrored_score) == [(0, 150), (2, 90), (8, 120)]
                and List.map(tempo_mirrored_score.timeline.events, |note| note.start_tick) == [6]
            _ => Bool.False
        }
    }
}

expect match (
    Arrangement.retrograde_with_tempos({ timeline: { length_ticks: 0, events: [] }, tempos: [{ tick: 0, bpm: 120 }] }),
    Arrangement.retrograde_with_tempos({ timeline: { length_ticks: 0, events: [] },
        tempos: [{ tick: 0, bpm: 120 }, { tick: 1, bpm: 90 }] }),
) {
    (Ok(empty_reversed_score), Err(Arrangement.TempoFailure.InvalidTempo)) =>
        tempo_pairs(empty_reversed_score) == [(0, 120)]
    _ => Bool.False
}

expect match Source.parse_with_tempos("c8&t60 c8 r8", 120) {
    Err(_) => Bool.False
    Ok(tied_source) => match Arrangement.clip_with_tempos({ timeline: tied_source.timeline, tempos: tied_source.tempos }, 4, 20) {
        Err(_) => Bool.False
        Ok(tied_clip) => match (
            TempoMap.span(tied_source.tempos, 4, 20),
            TempoMap.at(tied_clip.tempos, 16),
            Midi.encode_with_tempos(tied_clip.timeline, tied_clip.tempos),
        ) {
            (Ok(875000), Ok(875000), Ok(tied_midi)) => tied_clip.timeline.length_ticks == 16
                and List.map(tied_clip.timeline.events, |note| (note.start_tick, note.duration_ticks, note.midi)) == [(0, 12, 60)]
                and List.map(tied_clip.tempos, |change| (change.tick, change.bpm)) == [(0, 120), (4, 60)]
                and List.take_first(tied_midi, 4) == [77, 84, 104, 100]
            _ => Bool.False
        }
    }
}
