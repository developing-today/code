import Track

## A bounded subset of MML: natural notes, rests, and octave changes.
Source := {}.{
    Failure := [TooManyBytes, TooManyTokens, UnexpectedByte(U64), BadLength(U64), BadOctave(U64), TrackError(Track.Failure)].{}

    parse : Str -> Try(Track.Timeline, Failure)
    parse = |text| {
        bytes = Str.to_utf8(text)
        if List.len(bytes) > 512 { Err(Failure.TooManyBytes) }
        else { scan(bytes, 0, 4, []) }
    }
}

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

read_length : List(U8), U64 -> Try({ value : Track.Length, next : U64 }, Source.Failure)
read_length = |bytes, first| {
    one = at_byte(bytes, first)
    two = at_byte(bytes, first + 1)
    next = if !digit(one) { first } else if digit(two) { first + 2 } else { first + 1 }
    denom = if next == first { 4 }
        else if next == first + 1 { U8.to_u64(one - 48) }
        else { U8.to_u64(one - 48) * 10 + U8.to_u64(two - 48) }
    if digit(at_byte(bytes, next)) or (next > first and one == 48)
        or !(denom == 1 or denom == 2 or denom == 4 or denom == 8 or denom == 16 or denom == 32) {
        Err(Source.Failure.BadLength(first))
    } else {
        dotted = at_byte(bytes, next) == 46
        Ok({ value: { denominator: denom, dotted }, next: if dotted { next + 1 } else { next } })
    }
}

scan : List(U8), U64, U64, List(Track.Token) -> Try(Track.Timeline, Source.Failure)
scan = |bytes, index, octave, tokens| {
    if index >= List.len(bytes) { match Track.lower(tokens) {
        Ok(timeline) => Ok(timeline)
        Err(reason) => Err(Source.Failure.TrackError(reason))
    } } else {
        b = at_byte(bytes, index)
        if b == 32 or b == 9 or b == 10 or b == 13 { scan(bytes, index + 1, octave, tokens) }
        else if b == 79 or b == 111 {
            operand = index + 1
            n = at_byte(bytes, operand)
            if n < 48 or n > 56 or digit(at_byte(bytes, operand + 1)) { Err(Source.Failure.BadOctave(operand)) }
            else { scan(bytes, operand + 1, U8.to_u64(n - 48), tokens) }
        }
        else if b == 62 {
            if octave == 8 { Err(Source.Failure.BadOctave(index)) }
            else { scan(bytes, index + 1, octave + 1, tokens) }
        }
        else if b == 60 {
            if octave == 0 { Err(Source.Failure.BadOctave(index)) }
            else { scan(bytes, index + 1, octave - 1, tokens) }
        }
        else if List.len(tokens) >= 128 { Err(Source.Failure.TooManyTokens) }
        else { match symbol(b) {
            Unknown => Err(Source.Failure.UnexpectedByte(index))
            Rest => match read_length(bytes, index + 1) {
                Err(reason) => Err(reason)
                Ok(len) => scan(bytes, len.next, octave, List.append(tokens, Track.Token.Rest(len.value)))
            }
            Tone(pc) => match read_length(bytes, index + 1) {
                Err(reason) => Err(reason)
                Ok(len) => scan(bytes, len.next, octave, List.append(tokens, Track.Token.Note({ octave, pitch_class: pc, length: len.value })))
            }
        } }
    }
}
