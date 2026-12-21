import Track
import TempoMap

## A deterministic description of music, not a playback engine.
Arrangement := {}.{
    Failure := [InvalidCount, InvalidGap, InvalidPhrase, BadEvent(U64), OutputTooLong, TooManyEvents].{}

    ## Preserve the original silence and add the gap only between copies.
    ## Results fit the monophonic MIDI export's original bounds.
    repeat : Track.Timeline, U64, U64 -> Try(Track.Timeline, Failure)
    repeat = |phrase, count, gap| {
        length = phrase.length_ticks
        events = List.len(phrase.events)
        if count == 0 or count > 128 { Err(Failure.InvalidCount) }
        else if gap > 12288 { Err(Failure.InvalidGap) }
        else if length > 12288 or events > 128 { Err(Failure.InvalidPhrase) }
        else {
            combined_length = length * count + gap * (count - 1)
            if combined_length > 12288 { Err(Failure.OutputTooLong) }
            else if events * count > 128 { Err(Failure.TooManyEvents) }
            else { match validate(phrase) {
                Err(reason) => Err(reason)
                Ok(_) => {
                    stride = length + gap
                    copies = List.map_with_index(List.repeat(Bool.True, count), |_, i|
                        List.map(phrase.events, |note| {
                            shifted : Track.NoteEvent
                            shifted = { ..note, start_tick: note.start_tick + i * stride }
                            shifted
                        }))
                    Ok({ length_ticks: combined_length,
                        events: List.fold(copies, [], |acc, notes| List.concat(acc, notes)) })
                }
            } }
        }
    }
    Direction := [Up, Down].{}
    TransposeFailure := [AmountTooLarge, InvalidInput(Failure), OutOfRange(U64)].{}

    ## Shift pitch without touching time. Reject the entire phrase if any
    ## result is outside MIDI 0 through 127; return its zero-based index.
    transpose : Track.Timeline, Direction, U64 -> Try(Track.Timeline, TransposeFailure)
    transpose = |phrase, direction, steps| {
        if steps > 127 { Err(TransposeFailure.AmountTooLarge) }
        else if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(TransposeFailure.InvalidInput(Failure.InvalidPhrase))
        } else { match validate(phrase) {
            Err(reason) => Err(TransposeFailure.InvalidInput(reason))
            Ok(_) => {
                events = List.fold_with_index(phrase.events, Ok([]), |acc, note, index| match acc {
                    Err(reason) => Err(reason)
                    Ok(done) => {
                        midi = match direction {
                            Direction.Up => if note.midi > 127 - steps { Err(TransposeFailure.OutOfRange(index)) }
                                else { Ok(note.midi + steps) }
                            Direction.Down => if note.midi < steps { Err(TransposeFailure.OutOfRange(index)) }
                                else { Ok(note.midi - steps) }
                        }
                        match midi {
                            Err(reason) => Err(reason)
                            Ok(pitch) => Ok(List.append(done, { ..note, midi: pitch }))
                        }
                    }
                })
                match events {
                    Err(reason) => Err(reason)
                    Ok(output) => Ok({ ..phrase, events: output })
                }
            }
        } }
    }

    StretchFailure := [InvalidFactor, InvalidInput(Failure), OutputTooLong].{}

    ## Scale starts, durations and silence by a bounded whole-number factor.
    ## The result stays on exact ticks and preserves every MIDI pitch.
    stretch : Track.Timeline, U64 -> Try(Track.Timeline, StretchFailure)
    stretch = |phrase, factor| {
        if factor < 1 or factor > 128 { Err(StretchFailure.InvalidFactor) }
        else if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(StretchFailure.InvalidInput(Failure.InvalidPhrase))
        } else { match validate(phrase) {
            Err(reason) => Err(StretchFailure.InvalidInput(reason))
            Ok(_) => {
                length = phrase.length_ticks * factor
                if length > 12288 { Err(StretchFailure.OutputTooLong) }
                else {
                    events = List.map(phrase.events, |note| {
                        adjusted : Track.NoteEvent
                        adjusted = { ..note, start_tick: note.start_tick * factor, duration_ticks: note.duration_ticks * factor }
                        adjusted
                    })
                    Ok({ length_ticks: length, events })
                }
            }
        } }
    }

    Score := { timeline : Track.Timeline, tempos : List(TempoMap.Change) }.{}
    TempoFailure := [InvalidTempo, TooManyTempos, InvalidArrangement(Failure)].{}

    StretchScoreFailure := [InvalidTempoMap, InvalidStretch(StretchFailure)].{}

    ## Stretch a score's note and tempo-change positions together, while
    ## preserving each tempo's BPM so the phrase really lasts longer.
    stretch_with_tempos : Track.Timeline, List(TempoMap.Change), U64 -> Try(Score, StretchScoreFailure)
    stretch_with_tempos = |phrase, tempos, factor| match stretch(phrase, factor) {
        Err(reason) => Err(StretchScoreFailure.InvalidStretch(reason))
        Ok(timeline) => match TempoMap.at(tempos, 0) {
            Err(_) => Err(StretchScoreFailure.InvalidTempoMap)
            Ok(_) => if List.any(tempos, |change| change.tick > phrase.length_ticks) {
                Err(StretchScoreFailure.InvalidTempoMap)
            } else {
                shifted = List.map(tempos, |change| {
                    adjusted : TempoMap.Change
                    adjusted = { tick: change.tick * factor, bpm: change.bpm }
                    adjusted
                })
                Ok({ timeline, tempos: shifted })
            }
        }
    }

    ## Restart at the original tempo for each new copy. At a shared
    ## tick the new copy wins over the preceding phrase's final tempo.
    repeat_with_tempos : Track.Timeline, List(TempoMap.Change), U64, U64 -> Try(Score, TempoFailure)
    repeat_with_tempos = |phrase, tempos, count, gap| match repeat(phrase, count, gap) {
        Err(reason) => Err(TempoFailure.InvalidArrangement(reason))
        Ok(timeline) => match TempoMap.at(tempos, 0) {
            Err(_) => Err(TempoFailure.InvalidTempo)
            Ok(_) => {
                length = phrase.length_ticks
                if List.any(tempos, |change| change.tick > length) { Err(TempoFailure.InvalidTempo) }
                else {
                    shared = gap == 0 and List.any(tempos, |change| change.tick == length)
                    dropped = if shared { count - 1 } else { 0 }
                    if List.len(tempos) * count - dropped > 128 { Err(TempoFailure.TooManyTempos) }
                    else {
                        stride = length + gap
                        copies = List.map_with_index(List.repeat(Bool.True, count), |_, i| {
                            selected = if shared and i + 1 < count {
                                List.keep_if(tempos, |change| change.tick != length)
                            } else { tempos }
                            List.map(selected, |change| {
                                shifted : TempoMap.Change
                                shifted = { tick: change.tick + i * stride, bpm: change.bpm }
                                shifted
                            })
                        })
                        Ok({ timeline, tempos: List.fold(copies, [], |all, changes| List.concat(all, changes)) })
                    }
                }
            }
        }
    }

}

validate : Track.Timeline -> Try(U64, Arrangement.Failure)
validate = |phrase| {
    List.fold_with_index(phrase.events, Ok(0.U64), |state, note, index| match state {
        Err(reason) => Err(reason)
        Ok(previous_end) => {
            start = note.start_tick
            if start < previous_end or start > phrase.length_ticks or note.duration_ticks == 0 or
                note.duration_ticks > phrase.length_ticks - start or note.midi > 127 {
                Err(Arrangement.Failure.BadEvent(index))
            } else { Ok(start + note.duration_ticks) }
        }
    })
}
