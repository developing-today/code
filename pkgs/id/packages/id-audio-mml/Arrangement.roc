import Track
import TempoMap

## A deterministic description of music, not a playback engine.
Arrangement := {}.{
    Failure := [InvalidCount, InvalidGap, InvalidPhrase, BadEvent(U64), OutputTooLong, TooManyEvents].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| fingerprint(a) == fingerprint(b)

        fingerprint : Failure -> Str
        fingerprint = |failure| match failure {
            InvalidCount => "InvalidCount"
            InvalidGap => "InvalidGap"
            InvalidPhrase => "InvalidPhrase"
            BadEvent(index) => "BadEvent ${index.to_str()}"
            OutputTooLong => "OutputTooLong"
            TooManyEvents => "TooManyEvents"
        }
    }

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

    ClipFailure := [InvalidWindow, InvalidInput(Failure)].{}

    ## Clip to the half-open tick window and rebase its start to zero.
    ## Intersecting notes are shortened. Internal and edge silence is kept.
    clip : Track.Timeline, U64, U64 -> Try(Track.Timeline, ClipFailure)
    clip = |phrase, start, stop| {
        if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(ClipFailure.InvalidInput(Failure.InvalidPhrase))
        } else if start > stop or stop > phrase.length_ticks { Err(ClipFailure.InvalidWindow) }
        else { match validate(phrase) {
            Err(reason) => Err(ClipFailure.InvalidInput(reason))
            Ok(_) => {
                events = List.fold(phrase.events, [], |selected, note| {
                    note_stop = note.start_tick + note.duration_ticks
                    lo = if note.start_tick < start { start } else { note.start_tick }
                    hi = if note_stop > stop { stop } else { note_stop }
                    if lo < hi {
                        List.append(selected, { ..note, start_tick: lo - start, duration_ticks: hi - lo })
                    } else { selected }
                })
                Ok({ length_ticks: stop - start, events })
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

    ClipScoreFailure := [InvalidTempoMap, InvalidClip(ClipFailure)].{}

    ## Seed tick zero with the tempo active at the requested start.
    ## Retain only strictly interior markers; the stop tick is excluded.
    clip_with_tempos : Score, U64, U64 -> Try(Score, ClipScoreFailure)
    clip_with_tempos = |score, start, stop| match clip(score.timeline, start, stop) {
        Err(reason) => Err(ClipScoreFailure.InvalidClip(reason))
        Ok(timeline) => match TempoMap.at(score.tempos, 0) {
            Err(_) => Err(ClipScoreFailure.InvalidTempoMap)
            Ok(_) => if List.any(score.tempos, |change| change.tick > score.timeline.length_ticks) {
                Err(ClipScoreFailure.InvalidTempoMap)
            } else {
                bpm = List.fold(score.tempos, 120.U64, |active, change|
                    if change.tick <= start { change.bpm } else { active })
                opening : TempoMap.Change
                opening = { tick: 0, bpm }
                inside = List.keep_if(score.tempos, |change| change.tick > start and change.tick < stop)
                rebased = List.map(inside, |change| {
                    shifted : TempoMap.Change
                    shifted = { tick: change.tick - start, bpm: change.bpm }
                    shifted
                })
                Ok({ timeline, tempos: List.concat([opening], rebased) })
            }
        }
    }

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

    ## Join two scores. The left tempo carries through a gap, and the
    ## right opening tempo wins when both scores share a boundary tick.
    concat_with_tempos : Score, Score, U64 -> Try(Score, TempoFailure)
    concat_with_tempos = |left, right, gap| match concat(left.timeline, right.timeline, gap) {
        Err(reason) => Err(TempoFailure.InvalidArrangement(reason))
        Ok(timeline) => match (TempoMap.at(left.tempos, 0), TempoMap.at(right.tempos, 0)) {
            (Ok(_), Ok(_)) => {
                offset = left.timeline.length_ticks + gap
                invalid_left = List.any(left.tempos, |change| change.tick > left.timeline.length_ticks)
                invalid_right = List.any(right.tempos, |change| change.tick > right.timeline.length_ticks)
                if invalid_left or invalid_right { Err(TempoFailure.InvalidTempo) }
                else {
                    kept = List.keep_if(left.tempos, |change| change.tick < offset)
                    if List.len(kept) + List.len(right.tempos) > 128 { Err(TempoFailure.TooManyTempos) }
                    else {
                        shifted = List.map(right.tempos, |change| {
                            moved : TempoMap.Change
                            moved = { tick: change.tick + offset, bpm: change.bpm }
                            moved
                        })
                        Ok({ timeline, tempos: List.concat(kept, shifted) })
                    }
                }
            }
            _ => Err(TempoFailure.InvalidTempo)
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

    ## Maximum valid repeat count in 0..=128 that fits the 12,288-tick and 128-event bounds.
    ## Returns 0 if the phrase or gap is invalid or exceeds bounds.
    max_repeats : Track.Timeline, U64 -> U64
    max_repeats = |phrase, gap| {
        length = phrase.length_ticks
        events = List.len(phrase.events)
        if gap > 12288 or length > 12288 or events > 128 { 0 }
        else { match validate(phrase) {
            Err(_) => 0
            Ok(_) => {
                by_events = if events == 0 { 128 } else { 128 / events }
                stride = length + gap
                by_length = if stride == 0 { 128 } else { (12288 + gap) / stride }
                cap = if by_events < by_length { by_events } else { by_length }
                if cap > 128 { 128 } else { cap }
            }
        } }
    }

    ## Maximum safe upward and downward semitone shifts before hitting MIDI 0..=127.
    ## A valid silent phrase has full headroom (127 up and 127 down).
    transpose_headroom : Track.Timeline -> Try({ up : U64, down : U64 }, Failure)
    transpose_headroom = |phrase| {
        if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(Failure.InvalidPhrase)
        } else { match validate(phrase) {
            Err(reason) => Err(reason)
            Ok(_) => match List.get(phrase.events, 0) {
                Err(_) => Ok({ up: 127, down: 127 })
                Ok(first) => {
                    bounds = List.fold(phrase.events, { low: first.midi, high: first.midi }, |acc, note| {
                        low: if note.midi < acc.low { note.midi } else { acc.low },
                        high: if note.midi > acc.high { note.midi } else { acc.high },
                    })
                    Ok({ up: 127 - bounds.high, down: bounds.low })
                }
            }
        } }
    }

    ## Join two validated phrases with an optional silent gap between them.
    concat : Track.Timeline, Track.Timeline, U64 -> Try(Track.Timeline, Failure)
    concat = |first, second, gap| {
        if gap > 12288 { Err(Failure.InvalidGap) }
        else if first.length_ticks > 12288 or List.len(first.events) > 128
            or second.length_ticks > 12288 or List.len(second.events) > 128 {
            Err(Failure.InvalidPhrase)
        } else if first.length_ticks + gap + second.length_ticks > 12288 {
            Err(Failure.OutputTooLong)
        } else if List.len(first.events) + List.len(second.events) > 128 {
            Err(Failure.TooManyEvents)
        } else { match validate(first) {
            Err(reason) => Err(reason)
            Ok(_) => match validate(second) {
                Err(reason) => Err(reason)
                Ok(_) => {
                    offset = first.length_ticks + gap
                    shifted = List.map(second.events, |note| {
                        moved : Track.NoteEvent
                        moved = { ..note, start_tick: note.start_tick + offset }
                        moved
                    })
                    Ok({
                        length_ticks: offset + second.length_ticks,
                        events: List.concat(first.events, shifted),
                    })
                }
            }
        } }
    }

    ## Mirror note intervals around the full phrase duration.
    ## Pitches and durations stay the same; leading and trailing silence swap.
    retrograde : Track.Timeline -> Try(Track.Timeline, Failure)
    retrograde = |input_phrase| {
        if input_phrase.length_ticks > 12288 or List.len(input_phrase.events) > 128 {
            Err(Failure.InvalidPhrase)
        } else { match validate(input_phrase) {
            Err(reason) => Err(reason)
            Ok(_) => {
                mirrored = List.fold(input_phrase.events, [], |acc, note| {
                    reverse_start = input_phrase.length_ticks - (note.start_tick + note.duration_ticks)
                    moved : Track.NoteEvent
                    moved = { ..note, start_tick: reverse_start }
                    List.prepend(acc, moved)
                })
                Ok({ length_ticks: input_phrase.length_ticks, events: mirrored })
            }
        } }
    }

    ## Mirror the BPM intervals along with note intervals. An end marker
    ## has no elapsed duration and does not become the opening tempo.
    retrograde_with_tempos : Score -> Try(Score, TempoFailure)
    retrograde_with_tempos = |score_to_reverse| match retrograde(score_to_reverse.timeline) {
        Err(reason) => Err(TempoFailure.InvalidArrangement(reason))
        Ok(timeline) => match TempoMap.at(score_to_reverse.tempos, 0) {
            Err(_) => Err(TempoFailure.InvalidTempo)
            Ok(_) => {
                length = timeline.length_ticks
                if List.any(score_to_reverse.tempos, |change| change.tick > length) {
                    Err(TempoFailure.InvalidTempo)
                } else if length == 0 {
                    Ok({ timeline, tempos: score_to_reverse.tempos })
                } else {
                    tempos = List.fold_with_index(score_to_reverse.tempos, [], |acc, change, index| {
                        next_tick = match List.get(score_to_reverse.tempos, index + 1) {
                            Ok(next) => next.tick
                            Err(_) => length
                        }
                        if next_tick == change.tick { acc }
                        else {
                            mirrored_change : TempoMap.Change
                            mirrored_change = { tick: length - next_tick, bpm: change.bpm }
                            List.prepend(acc, mirrored_change)
                        }
                    })
                    Ok({ timeline, tempos })
                }
            }
        }
    }

    PitchBounds := [Silent, Range({ low : U64, high : U64 })].{}

    ## Whether a timeline contains zero note events.
    is_silent : Track.Timeline -> Bool
    is_silent = |phrase| List.len(phrase.events) == 0

    ## Number of note events in the timeline.
    note_count : Track.Timeline -> U64
    note_count = |phrase| List.len(phrase.events)

    ## Sum of all note durations in a validated timeline.
    sounding_ticks : Track.Timeline -> Try(U64, Failure)
    sounding_ticks = |phrase| {
        if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(Failure.InvalidPhrase)
        } else {
            match validate(phrase) {
                Err(reason) => Err(reason)
                Ok(_) => Ok(List.fold(phrase.events, 0.U64, |acc, note| acc + note.duration_ticks))
            }
        }
    }

    ## Largest whole-number stretch factor that keeps the phrase within MIDI export bounds.
    ## Returns 0 if the phrase itself is invalid or exceeds bounds.
    max_stretch : Track.Timeline -> U64
    max_stretch = |phrase| {
        if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            0
        } else {
            match validate(phrase) {
                Err(_) => 0
                Ok(_) => {
                    if phrase.length_ticks == 0 {
                        128
                    } else {
                        fit = 12288 / phrase.length_ticks
                        if fit > 128 { 128 } else { fit }
                    }
                }
            }
        }
    }

    ## Lowest and highest MIDI pitches in a validated timeline, or Silent when empty.
    pitch_bounds : Track.Timeline -> Try(PitchBounds, Failure)
    pitch_bounds = |phrase| {
        if phrase.length_ticks > 12288 or List.len(phrase.events) > 128 {
            Err(Failure.InvalidPhrase)
        } else {
            match validate(phrase) {
                Err(reason) => Err(reason)
                Ok(_) => {
                    match List.get(phrase.events, 0) {
                        Err(_) => Ok(PitchBounds.Silent)
                        Ok(first) => {
                            bounds = List.fold(phrase.events, { low: first.midi, high: first.midi }, |acc, note| {
                                low = if note.midi < acc.low { note.midi } else { acc.low }
                                high = if note.midi > acc.high { note.midi } else { acc.high }
                                { low, high }
                            })
                            Ok(PitchBounds.Range(bounds))
                        }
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
expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 8, midi: 60 }, { start_tick: 8, duration_ticks: 8, midi: 72 }] }
    Arrangement.max_repeats(phrase, 0) == 64
        and Arrangement.max_repeats(phrase, 12289) == 0
        and Arrangement.max_repeats({ length_ticks: 4000, events: [] }, 2000) == 2
}

expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 8, midi: 60 }, { start_tick: 8, duration_ticks: 8, midi: 72 }] }
    match (Arrangement.transpose_headroom(phrase), Arrangement.transpose_headroom({ length_ticks: 8, events: [] })) {
        (Ok(h), Ok(silent)) => h.up == 55 and h.down == 60 and silent.up == 127 and silent.down == 127
        _ => Bool.False
    }
}

expect {
    a : Track.Timeline
    a = { length_ticks: 12, events: [{ start_tick: 0, duration_ticks: 4, midi: 60 }] }
    b : Track.Timeline
    b = { length_ticks: 8, events: [{ start_tick: 2, duration_ticks: 4, midi: 64 }] }
    match Arrangement.concat(a, b, 4) {
        Ok(joined) => joined.length_ticks == 24
            and List.map(joined.events, |n| (n.start_tick, n.duration_ticks, n.midi)) == [(0, 4, 60), (18, 4, 64)]
        Err(_) => Bool.False
    }
}

expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 6, midi: 60 }, { start_tick: 8, duration_ticks: 4, midi: 72 }] }
    silent : Track.Timeline
    silent = { length_ticks: 0, events: [] }
    bad : Track.Timeline
    bad = { length_ticks: 8, events: [{ start_tick: 4, duration_ticks: 6, midi: 60 }] }
    !Arrangement.is_silent(phrase)
        and Arrangement.is_silent(silent)
        and Arrangement.note_count(phrase) == 2
        and (match Arrangement.sounding_ticks(phrase) { Ok(got__) => got__ == 10, _ => Bool.False })
        and (match Arrangement.sounding_ticks(silent) { Ok(got__) => got__ == 0, _ => Bool.False })
        and (match Arrangement.sounding_ticks(bad) { Err(Arrangement.Failure.BadEvent(0)) => Bool.True, _ => Bool.False })
}

expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 200, events: [{ start_tick: 0, duration_ticks: 50, midi: 64 }] }
    zero : Track.Timeline
    zero = { length_ticks: 0, events: [] }
    too_long : Track.Timeline
    too_long = { length_ticks: 12289, events: [] }
    Arrangement.max_stretch(phrase) == 61
        and Arrangement.max_stretch(zero) == 128
        and Arrangement.max_stretch(too_long) == 0
}

expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 16, events: [{ start_tick: 0, duration_ticks: 4, midi: 60 }, { start_tick: 4, duration_ticks: 4, midi: 72 }, { start_tick: 8, duration_ticks: 4, midi: 55 }] }
    silent : Track.Timeline
    silent = { length_ticks: 16, events: [] }
    bounds_ok = match Arrangement.pitch_bounds(phrase) {
        Ok(Arrangement.PitchBounds.Range(r)) => r.low == 55 and r.high == 72
        _ => Bool.False
    }
    silent_ok = match Arrangement.pitch_bounds(silent) {
        Ok(Arrangement.PitchBounds.Silent) => Bool.True
        _ => Bool.False
    }
    bounds_ok and silent_ok
}

expect {
    phrase : Track.Timeline
    phrase = { length_ticks: 16, events: [{ start_tick: 2, duration_ticks: 4, midi: 60 }, { start_tick: 10, duration_ticks: 4, midi: 67 }] }
    rev_ok = match Arrangement.retrograde(phrase) {
        Ok(rev) => rev.length_ticks == 16
            and List.map(rev.events, |n| (n.start_tick, n.duration_ticks, n.midi)) == [(2, 4, 67), (10, 4, 60)]
        Err(_) => Bool.False
    }
    clip_ok = match Arrangement.clip(phrase, 4, 12) {
        Ok(c) => c.length_ticks == 8
            and List.map(c.events, |n| (n.start_tick, n.duration_ticks, n.midi)) == [(0, 2, 60), (6, 2, 67)]
        Err(_) => Bool.False
    }
    stretch_ok = match Arrangement.stretch(phrase, 2) {
        Ok(s) => s.length_ticks == 32
            and List.map(s.events, |n| (n.start_tick, n.duration_ticks, n.midi)) == [(4, 8, 60), (20, 8, 67)]
        Err(_) => Bool.False
    }
    rev_ok and clip_ok and stretch_ok
}
