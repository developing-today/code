import Decimal

## Round-trip elapsed seconds as H:MM:SS with hours that can exceed one day.
Duration := {}.{
    Parts := { hours : U64, minutes : U64, seconds : U64 }.{}

    ## Decompose elapsed seconds into total hours, minutes (0..59), and seconds (0..59).
    parts : U64 -> Parts
    parts = |total| {
        hours: total / 3600,
        minutes: (total / 60) % 60,
        seconds: total % 60,
    }

    ## Combine hours, minutes (0..59), and seconds (0..59) into elapsed seconds.
    from_hms : U64, U64, U64 -> Try(U64, [InvalidDuration, Overflow])
    from_hms = |hours, minutes, seconds| combine_hms(hours, minutes, seconds)

    format : U64 -> Str
    format = |seconds| {
        p = Duration.parts(seconds)
        Str.join_with([p.hours.to_str(), two(p.minutes), two(p.seconds)], ":")
    }

    ## Format under one hour as M:SS, and one hour or more as H:MM:SS.
    format_compact : U64 -> Str
    format_compact = |seconds| {
        p = Duration.parts(seconds)
        if p.hours == 0 {
            Str.join_with([p.minutes.to_str(), two(p.seconds)], ":")
        } else {
            Str.join_with([p.hours.to_str(), two(p.minutes), two(p.seconds)], ":")
        }
    }

    ## Accept M:SS or MM:SS below one hour and the standard H:MM:SS form.
    ## The strict parse entry point still requires all three fields.
    parse_compact : Str -> Try(U64, [InvalidDuration, Overflow])
    parse_compact = |text| {
        if Str.count_utf8_bytes(text) > 26 { Err(InvalidDuration) }
        else { match Str.split_on(text, ":") {
            [minutes, seconds] => if Str.count_utf8_bytes(minutes) == 1 {
                from_parts("0", Str.concat("0", minutes), seconds)
            } else { from_parts("0", minutes, seconds) }
            [hours, minutes, seconds] => from_parts(hours, minutes, seconds)
            _ => Err(InvalidDuration)
        } }
    }

    parse : Str -> Try(U64, [InvalidDuration, Overflow])
    parse = |text| {
        if Str.count_utf8_bytes(text) > 26 {
            Err(InvalidDuration)
        } else {
            match Str.split_on(text, ":") {
                [hours, minutes, seconds] => from_parts(hours, minutes, seconds)
                _ => Err(InvalidDuration)
            }
        }
    }

    ## Whether an elapsed duration is zero seconds.
    is_zero : U64 -> Bool
    is_zero = |seconds| seconds == 0

    ## Add two durations in seconds, clamping to U64 maximum instead of overflowing.
    add_saturating : U64, U64 -> U64
    add_saturating = |a, b| if a > 18446744073709551615 - b { 18446744073709551615 } else { a + b }

    ## Subtract `b` from `a` in seconds, clamping at zero.
    sub_saturating : U64, U64 -> U64
    sub_saturating = |a, b| if a > b { a - b } else { 0 }

    ## Convert whole minutes to elapsed seconds, failing on U64 overflow.
    from_minutes : U64 -> Try(U64, [Overflow])
    from_minutes = |minutes| if minutes > 18446744073709551615 / 60 { Err(Overflow) } else { Ok(minutes * 60) }

    ## Convert whole hours to elapsed seconds, failing on U64 overflow.
    from_hours : U64 -> Try(U64, [Overflow])
    from_hours = |hours| if hours > 18446744073709551615 / 3600 { Err(Overflow) } else { Ok(hours * 3600) }
}

combine_hms : U64, U64, U64 -> Try(U64, [InvalidDuration, Overflow])
combine_hms = |hours, minutes, seconds| {
    if minutes >= 60 or seconds >= 60 {
        Err(InvalidDuration)
    } else {
        tail = minutes * 60 + seconds
        if hours > (18446744073709551615 - tail) / 3600 {
            Err(Overflow)
        } else {
            Ok(hours * 3600 + tail)
        }
    }
}

from_parts : Str, Str, Str -> Try(U64, [InvalidDuration, Overflow])
from_parts = |hours, minutes, seconds| {
    if Str.count_utf8_bytes(minutes) != 2 or Str.count_utf8_bytes(seconds) != 2 {
        Err(InvalidDuration)
    } else {
        m = Decimal.parse(minutes, 0) ?? 60
        s = Decimal.parse(seconds, 0) ?? 60
        if m >= 60 or s >= 60 {
            Err(InvalidDuration)
        } else {
            match Decimal.parse(hours, 0) {
                Err(Overflow) => Err(Overflow)
                Err(_) => Err(InvalidDuration)
                Ok(h) => combine_hms(h, m, s)
            }
        }
    }
}

two : U64 -> Str
two = |n| if n < 10 { Str.concat("0", n.to_str()) } else { n.to_str() }

expect Duration.is_zero(0)
expect !Duration.is_zero(1)
expect Duration.format(0) == "0:00:00"
expect Duration.format(3661) == "1:01:01"
expect Duration.format_compact(65) == "1:05"
expect Duration.format_compact(3661) == "1:01:01"
expect Duration.parse("25:04:09") == Ok(90249)
expect Duration.parse("1:60:00") == Err(InvalidDuration)
expect Duration.from_hms(1, 2, 3) == Ok(3723)
expect Duration.from_hms(0, 60, 0) == Err(InvalidDuration)
expect Duration.from_minutes(5) == Ok(300)
expect Duration.from_hours(2) == Ok(7200)
expect Duration.add_saturating(10, 25) == 35
expect Duration.add_saturating(18446744073709551615, 5) == 18446744073709551615
expect Duration.sub_saturating(10, 4) == 6
expect Duration.sub_saturating(4, 10) == 0
