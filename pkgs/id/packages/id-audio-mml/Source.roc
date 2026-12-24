import Track
import TempoMap

## A bounded subset of MML: notes, rests, octave, length and optional tempo changes.
Source := {}.{
    Failure := [TooManyBytes, TooManyTokens, UnexpectedByte(U64), BadLength(U64), BadOctave(U64), BadAccidental(U64), TrackError(Track.Failure)].{}
    TempoFailure := [SourceError(Failure), InvalidInitialTempo, BadTempo(U64), TooManyTempos(U64), BadTie(U64)].{}
    Score := { timeline : Track.Timeline, tempos : List(TempoMap.Change) }.{}

    ## Constant-tempo clients keep their existing grammar and failure type.
    parse : Str -> Try(Track.Timeline, Failure)
    parse = |text| match parse_shared(text, []) {
        Ok(score) => Ok(score.timeline)
        Err(TempoFailure.SourceError(reason)) => Err(reason)
        Err(TempoFailure.BadTempo(i)) => Err(Failure.UnexpectedByte(i))
        Err(TempoFailure.TooManyTempos(i)) => Err(Failure.UnexpectedByte(i))
        Err(TempoFailure.BadTie(i)) => Err(Failure.UnexpectedByte(i))
        Err(TempoFailure.InvalidInitialTempo) => Err(Failure.UnexpectedByte(0))
    }

    ## T20–T400 applies at the current tick; the last directive at a tick wins.
    parse_with_tempos : Str, U64 -> Try(Score, TempoFailure)
    parse_with_tempos = |text, bpm| {
        if bpm < 20 or bpm > 400 { Err(TempoFailure.InvalidInitialTempo) }
        else { parse_shared(text, [{ tick: 0, bpm }]) }
    }

    ## Maximum UTF-8 byte length accepted by MML source parsers.
    max_bytes : U64
    max_bytes = 512

    ## Maximum note/rest token count accepted by MML source parsers.
    max_tokens : U64
    max_tokens = 128

    ## Minimum integer BPM accepted by tempo directives and initial tempo.
    min_bpm : U64
    min_bpm = 20

    ## Maximum integer BPM accepted by tempo directives and initial tempo.
    max_bpm : U64
    max_bpm = 400

    ## Remaining UTF-8 byte budget under max_bytes (saturates at 0).
    remaining_bytes : Str -> U64
    remaining_bytes = |text| {
        used = List.len(Str.to_utf8(text))
        if used >= max_bytes { 0 } else { max_bytes - used }
    }

    ## True when bpm is within the inclusive 20..=400 range.
    is_valid_bpm : U64 -> Bool
    is_valid_bpm = |bpm| bpm >= min_bpm and bpm <= max_bpm

    ## True when text parses cleanly under constant-tempo MML grammar.
    is_valid_source : Str -> Bool
    is_valid_source = |text| match parse(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Number of tempo-map entries carried by a parsed score.
    tempo_count : Score -> U64
    tempo_count = |score| List.len(score.tempos)
}

Tie : { tick : U64, offset : U64 }
TempoState : { tick : U64, changes : List(TempoMap.Change), ties : List(Tie) }

parse_shared : Str, List(TempoMap.Change) -> Try(Source.Score, Source.TempoFailure)
parse_shared = |text, changes| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) > 512 { source_err(Source.Failure.TooManyBytes) }
    else { scan(bytes, 0, 4, quarter, [], { tick: 0, changes, ties: [] }) }
}

source_err : Source.Failure -> Try(Source.Score, Source.TempoFailure)
source_err = |reason| Err(Source.TempoFailure.SourceError(reason))

at_byte : List(U8), U64 -> U8
at_byte = |bytes, index| List.get(bytes, index) ?? 0

digit : U8 -> Bool
digit = |b| b >= 48 and b <= 57

symbol : U8 -> [Tone(U64), Rest, Unknown]
symbol = |b| match (if b >= 65 and b <= 90 { b + 32 } else { b }) {
    99 => Tone(0)
    100 => Tone(2)
    101 => Tone(4)
    102 => Tone(5)
    103 => Tone(7)
    97 => Tone(9)
    98 => Tone(11)
    114 => Rest
    _ => Unknown
}

quarter : Track.Length
quarter = { denominator: 4, dotted: Bool.False }

read_length : List(U8), U64, Track.Length -> Try({ value : Track.Length, next : U64 }, Source.Failure)
read_length = |bytes, first, default_length| {
    one = at_byte(bytes, first)
    two = at_byte(bytes, first + 1)
    next = if !digit(one) { first } else if digit(two) { first + 2 } else { first + 1 }
    denom = if next == first { default_length.denominator }
        else if next == first + 1 { U8.to_u64(one - 48) }
        else { U8.to_u64(one - 48) * 10 + U8.to_u64(two - 48) }
    if digit(at_byte(bytes, next)) or (next > first and one == 48)
        or !(denom == 1 or denom == 2 or denom == 4 or denom == 8 or denom == 16 or denom == 32) {
        Err(Source.Failure.BadLength(first))
    } else {
        dot_here = at_byte(bytes, next) == 46
        dotted = dot_here or (next == first and default_length.dotted)
        Ok({ value: { denominator: denom, dotted }, next: if dot_here { next + 1 } else { next } })
    }
}

read_pitch : List(U8), U64, U64, U64 -> Try({ pitch_class : U64, octave : U64, next : U64 }, Source.Failure)
read_pitch = |bytes, i, octave, pc| {
    b = at_byte(bytes, i)
    if b == 35 or b == 43 {
        if pc != 11 { Ok({ pitch_class: pc + 1, octave, next: i + 1 }) }
        else if octave < 8 { Ok({ pitch_class: 0, octave: octave + 1, next: i + 1 }) }
        else { Err(Source.Failure.BadAccidental(i)) }
    } else if b == 45 {
        if pc != 0 { Ok({ pitch_class: pc - 1, octave, next: i + 1 }) }
        else if octave > 0 { Ok({ pitch_class: 11, octave: octave - 1, next: i + 1 }) }
        else { Err(Source.Failure.BadAccidental(i)) }
    } else { Ok({ pitch_class: pc, octave, next: i }) }
}

scan : List(U8), U64, U64, Track.Length, List(Track.Token), TempoState -> Try(Source.Score, Source.TempoFailure)
scan = |bytes, index, octave, default_length, tokens, timing| {
    if index >= List.len(bytes) { match Track.lower(tokens) {
        Ok(timeline) => match join_ties(timeline, timing.ties) {
            Err(offset) => Err(Source.TempoFailure.BadTie(offset))
            Ok(joined) => Ok({ timeline: joined, tempos: timing.changes })
        }
        Err(reason) => source_err(Source.Failure.TrackError(reason))
    } } else {
        b = at_byte(bytes, index)
        if b == 32 or b == 9 or b == 10 or b == 13 { scan(bytes, index + 1, octave, default_length, tokens, timing) }
        else if b == 79 or b == 111 {
            operand = index + 1
            n = at_byte(bytes, operand)
            if n < 48 or n > 56 or digit(at_byte(bytes, operand + 1)) { source_err(Source.Failure.BadOctave(operand)) }
            else { scan(bytes, operand + 1, U8.to_u64(n - 48), default_length, tokens, timing) }
        }
        else if b == 62 {
            if octave == 8 { source_err(Source.Failure.BadOctave(index)) }
            else { scan(bytes, index + 1, octave + 1, default_length, tokens, timing) }
        }
        else if b == 60 {
            if octave == 0 { source_err(Source.Failure.BadOctave(index)) }
            else { scan(bytes, index + 1, octave - 1, default_length, tokens, timing) }
        }
        else if b == 76 or b == 108 {
            operand = index + 1
            if !digit(at_byte(bytes, operand)) { source_err(Source.Failure.BadLength(operand)) }
            else { match read_length(bytes, operand, quarter) {
                Err(reason) => source_err(reason)
                Ok(length) => scan(bytes, length.next, octave, length.value, tokens, timing)
            } }
        }
        else if (b == 84 or b == 116) and List.len(timing.changes) > 0 {
            operand = index + 1
            match read_bpm(bytes, operand) {
                Err(_) => Err(Source.TempoFailure.BadTempo(operand))
                Ok(rate) => match set_tempo(timing, rate.bpm) {
                    Err(_) => Err(Source.TempoFailure.TooManyTempos(index))
                    Ok(next_timing) => scan(bytes, rate.next, octave, default_length, tokens, next_timing)
                }
            }
        }
        else if b == 38 and List.len(timing.changes) > 0 {
            count = List.len(timing.ties)
            duplicate = if count == 0 { Bool.False }
                else { match List.get(timing.ties, count - 1) {
                    Ok(last) => last.tick == timing.tick
                    Err(_) => Bool.False
                } }
            if count >= 128 or duplicate { Err(Source.TempoFailure.BadTie(index)) }
            else {
                boundary : Tie
                boundary = { tick: timing.tick, offset: index }
                scan(bytes, index + 1, octave, default_length, tokens,
                    { ..timing, ties: List.append(timing.ties, boundary) })
            }
        }
        else if List.len(tokens) >= 128 { source_err(Source.Failure.TooManyTokens) }
        else { match symbol(b) {
            Unknown => source_err(Source.Failure.UnexpectedByte(index))
            Rest => match read_length(bytes, index + 1, default_length) {
                Err(reason) => source_err(reason)
                Ok(len) => advance(bytes, len.next, octave, default_length, tokens, timing, Track.Token.Rest(len.value), len.value)
            }
            Tone(pc) => match read_pitch(bytes, index + 1, octave, pc) {
                Err(reason) => source_err(reason)
                Ok(pitch) => match read_length(bytes, pitch.next, default_length) {
                    Err(reason) => source_err(reason)
                    Ok(len) => advance(bytes, len.next, octave, default_length, tokens, timing,
                        Track.Token.Note({ octave: pitch.octave, pitch_class: pitch.pitch_class, length: len.value }), len.value)
                }
            }
        } }
    }
}

advance : List(U8), U64, U64, Track.Length, List(Track.Token), TempoState, Track.Token, Track.Length -> Try(Source.Score, Source.TempoFailure)
advance = |bytes, next, octave, default_length, tokens, timing, token, length| match Track.duration_ticks(length) {
    Err(reason) => source_err(Source.Failure.TrackError(reason))
    Ok(ticks) => scan(bytes, next, octave, default_length, List.append(tokens, token), { ..timing, tick: timing.tick + ticks })
}

read_bpm : List(U8), U64 -> Try({ bpm : U64, next : U64 }, [Bad])
read_bpm = |bytes, first| {
    one = at_byte(bytes, first)
    two = at_byte(bytes, first + 1)
    three = at_byte(bytes, first + 2)
    if one < 49 or one > 57 or !digit(two) { Err(Bad) }
    else {
        base = U8.to_u64(one - 48) * 10 + U8.to_u64(two - 48)
        third = digit(three)
        bpm = if third { base * 10 + U8.to_u64(three - 48) } else { base }
        next = if third { first + 3 } else { first + 2 }
        if bpm < 20 or bpm > 400 or digit(at_byte(bytes, next)) { Err(Bad) }
        else { Ok({ bpm, next }) }
    }
}

set_tempo : TempoState, U64 -> Try(TempoState, [Full])
set_tempo = |timing, bpm| {
    change : TempoMap.Change
    change = { tick: timing.tick, bpm }
    count = List.len(timing.changes)
    match List.get(timing.changes, count - 1) {
        Err(_) => Err(Full)
        Ok(last) =>
            if last.tick == timing.tick {
                Ok({ ..timing, changes: List.map_with_index(timing.changes,
                    |existing, index| if index + 1 == count { change } else { existing }) })
            } else if count >= 128 { Err(Full) }
            else { Ok({ ..timing, changes: List.append(timing.changes, change) }) }
    }
}

Joined : { notes : List(Track.NoteEvent), used : U64 }

join_ties : Track.Timeline, List(Tie) -> Try(Track.Timeline, U64)
join_ties = |timeline, ties| {
    if List.len(ties) == 0 { Ok(timeline) }
    else {
        start : Joined
        start = { notes: [], used: 0 }
        built = List.fold(timeline.events, Ok(start), |acc, note| match acc {
            Err(offset) => Err(offset)
            Ok(state) => match List.get(ties, state.used) {
                Err(_) => Ok({ ..state, notes: List.append(state.notes, note) })
                Ok(boundary) =>
                    if boundary.tick < note.start_tick { Err(boundary.offset) }
                    else if boundary.tick > note.start_tick { Ok({ ..state, notes: List.append(state.notes, note) }) }
                    else { merge_tied(state, note, boundary.offset) }
            }
        })
        match built {
            Err(offset) => Err(offset)
            Ok(state) => match List.get(ties, state.used) {
                Ok(boundary) => Err(boundary.offset)
                Err(_) => Ok({ ..timeline, events: state.notes })
            }
        }
    }
}

merge_tied : Joined, Track.NoteEvent, U64 -> Try(Joined, U64)
merge_tied = |state, note, offset| {
    length = List.len(state.notes)
    if length == 0 { Err(offset) }
    else { match List.get(state.notes, length - 1) {
        Err(_) => Err(offset)
        Ok(previous) =>
            if previous.midi != note.midi or previous.start_tick + previous.duration_ticks != note.start_tick {
                Err(offset)
            } else {
                sustained : Track.NoteEvent
                sustained = { ..previous, duration_ticks: previous.duration_ticks + note.duration_ticks }
                Ok({ notes: List.append(List.take_first(state.notes, length - 1), sustained), used: state.used + 1 })
            }
    } }
}
expect Source.max_bytes == 512 and Source.max_tokens == 128
expect Source.min_bpm == 20 and Source.max_bpm == 400
expect Source.remaining_bytes("c4d4") == 508
expect Source.is_valid_bpm(20) == Bool.True and Source.is_valid_bpm(400) == Bool.True
expect Source.is_valid_bpm(19) == Bool.False and Source.is_valid_bpm(401) == Bool.False
expect Source.is_valid_source("o4 l4 c d e") == Bool.True
expect Source.is_valid_source("o9 c4") == Bool.False

expect match Source.parse_with_tempos("c4 t140 d4", 120) {
    Ok(score) => Source.tempo_count(score) == 2 and score.timeline.length_ticks == 32
    Err(_) => Bool.False
}
