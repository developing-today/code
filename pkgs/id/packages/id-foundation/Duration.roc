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

    ## Add two durations in seconds, saturating at U64 max instead of overflowing.
    add_saturating : U64, U64 -> U64
    add_saturating = |left, right| {
        if right > 18446744073709551615 - left { 18446744073709551615 }
        else { left + right }
    }

    ## Subtract two durations in seconds, saturating at zero on underflow.
    sub_saturating : U64, U64 -> U64
    sub_saturating = |left, right| {
        if right >= left { 0 } else { left - right }
    }

    ## Absolute difference in seconds between two durations.
    diff : U64, U64 -> U64
    diff = |left, right| {
        if left >= right { left - right } else { right - left }
    }

    ## Clamp a duration in seconds to [low, high], rejecting inverted bounds.
    clamp : U64, U64, U64 -> Try(U64, [InvalidBounds])
    clamp = |value, low, high| {
        if low > high { Err(InvalidBounds) }
        else if value < low { Ok(low) }
        else if value > high { Ok(high) }
        else { Ok(value) }
    }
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

expect Duration.add_saturating(3599, 1) == 3600
expect Duration.add_saturating(18446744073709551610, 10) == 18446744073709551615
expect Duration.sub_saturating(120, 45) == 75
expect Duration.sub_saturating(45, 120) == 0
expect Duration.sub_saturating(0, 0) == 0
expect Duration.diff(120, 45) == 75
expect Duration.diff(45, 120) == 75
expect Duration.diff(0, 18446744073709551615) == 18446744073709551615
expect Duration.clamp(50, 10, 100) == Ok(50)
expect Duration.clamp(5, 10, 100) == Ok(10)
expect Duration.clamp(150, 10, 100) == Ok(100)
expect Duration.clamp(50, 100, 10) == Err(InvalidBounds)
