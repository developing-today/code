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
    ## Decompose elapsed seconds into hours, minutes (0..59), and seconds (0..59).
    to_parts : U64 -> Parts
    to_parts = |total_seconds| {
        hours = total_seconds / 3600
        minutes = (total_seconds / 60) % 60
        seconds = total_seconds % 60
        { hours, minutes, seconds }
    }

    ## Construct elapsed seconds from numeric hours, minutes, and seconds.
    from_hms : U64, U64, U64 -> Try(U64, [InvalidDuration, Overflow])
    from_hms = |hours, minutes, seconds| {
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

    ## Overflow-safe addition of two durations in seconds.
    saturating_add : U64, U64 -> U64
    saturating_add = |a, b| {
        if a > 18446744073709551615 - b { 18446744073709551615 }
        else { a + b }
    }

    ## Underflow-safe subtraction of two durations in seconds.
    saturating_sub : U64, U64 -> U64
    saturating_sub = |a, b| {
        if a <= b { 0 } else { a - b }
    }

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

    ## Convert whole 24-hour days to elapsed seconds, failing on U64 overflow.
    from_days : U64 -> Try(U64, [Overflow])
    from_days = |days| if days > 18446744073709551615 / 86400 { Err(Overflow) } else { Ok(days * 86400) }

    ## Symmetric absolute difference in seconds between `a` and `b`.
    diff : U64, U64 -> U64
    diff = |a, b| if a >= b { a - b } else { b - a }

    ## Clamp `seconds` to the inclusive range between `lo` and `hi`.
    clamp : U64, U64, U64 -> U64
    clamp = |seconds, lo, hi| {
        (low, high) = if lo <= hi { (lo, hi) } else { (hi, lo) }
        if seconds < low { low } else if seconds > high { high } else { seconds }
    }

    ## Multiply a duration in seconds by `factor`, saturating at U64 max.
    scale_saturating : U64, U64 -> U64
    scale_saturating = |seconds, factor| {
        if factor == 0 {
            0
        } else if seconds > 18446744073709551615 / factor {
            18446744073709551615
        } else {
            seconds * factor
        }
    }

    ## Format elapsed seconds concisely with unit suffixes (e.g. `"0s"`, `"1m 5s"`, `"1h 2m 3s"`).
    format_human : U64 -> Str
    format_human = |seconds| {
        if seconds == 0 {
            "0s"
        } else {
            p = Duration.parts(seconds)
            h_part = if p.hours > 0 { [Str.concat(p.hours.to_str(), "h")] } else { [] }
            m_part = if p.minutes > 0 { [Str.concat(p.minutes.to_str(), "m")] } else { [] }
            s_part = if p.seconds > 0 { [Str.concat(p.seconds.to_str(), "s")] } else { [] }
            Str.join_with(List.concat(List.concat(h_part, m_part), s_part), " ")
        }
    }

    ## Whole elapsed minutes (floor).
    to_minutes_floor : U64 -> U64
    to_minutes_floor = |seconds| seconds / 60

    ## Whole elapsed hours (floor).
    to_hours_floor : U64 -> U64
    to_hours_floor = |seconds| seconds / 3600

    ## Whole elapsed 24-hour days (floor).
    to_days_floor : U64 -> U64
    to_days_floor = |seconds| seconds / 86400

    ## Sum a list of durations in seconds, saturating at U64 max.
    sum_saturating : List(U64) -> U64
    sum_saturating = |durations| List.fold(durations, 0.U64, |total, d| add_saturating(total, d))

    ## Ceiling division of a duration by a positive divisor without intermediate overflow.
    div_ceil : U64, U64 -> Try(U64, [DivideByZero])
    div_ceil = |seconds, divisor| {
        if divisor == 0 {
            Err(DivideByZero)
        } else if seconds == 0 {
            Ok(0)
        } else {
            Ok((seconds - 1) / divisor + 1)
        }
    }

    ## Parse concise space-separated unit-suffixed durations (e.g. `"0s"`, `"1m 5s"`, `"2d 3h"`).
    ## Rejects empty input, unknown or duplicate unit suffixes, and U64 overflow.
    parse_human : Str -> Try(U64, [InvalidDuration, Overflow])
    parse_human = |text| {
        byte_len = Str.count_utf8_bytes(text)
        if byte_len == 0 or byte_len > 64 {
            Err(InvalidDuration)
        } else {
            tokens = Str.split_on(text, " ")
            parse_human_tokens(tokens, 0, 0, Bool.False, Bool.False, Bool.False, Bool.False)
        }
    }

    ## Remaining seconds until `target` given `elapsed` seconds, clamped at zero.
    remaining : U64, U64 -> U64
    remaining = |elapsed, target| Duration.sub_saturating(target, elapsed)

    ## Completion progress of `elapsed` toward `target` in permille (`0..1000`) without U64 overflow.
    ## Returns `1000` when `target == 0` or `elapsed >= target`.
    progress_permille : U64, U64 -> U64
    progress_permille = |elapsed, target| {
        if target == 0 or elapsed >= target {
            1000
        } else if elapsed <= 18446744073709551615 / 1000 {
            (elapsed * 1000) / target
        } else {
            q = elapsed / (target / 1000)
            if q > 1000 { 1000 } else { q }
        }
    }

    ## Whole elapsed minutes (ceiling).
    to_minutes_ceil : U64 -> U64
    to_minutes_ceil = |seconds| if seconds == 0 { 0 } else { (seconds - 1) / 60 + 1 }

    ## Whole elapsed hours (ceiling).
    to_hours_ceil : U64 -> U64
    to_hours_ceil = |seconds| if seconds == 0 { 0 } else { (seconds - 1) / 3600 + 1 }

    ## Whole elapsed 24-hour days (ceiling).
    to_days_ceil : U64 -> U64
    to_days_ceil = |seconds| if seconds == 0 { 0 } else { (seconds - 1) / 86400 + 1 }

    ## Whether `seconds` falls within the inclusive range between `lo` and `hi`.
    is_within : U64, U64, U64 -> Bool
    is_within = |seconds, lo, hi| {
        (low, high) = if lo <= hi { (lo, hi) } else { (hi, lo) }
        seconds >= low and seconds <= high
    }

    ## Decompose elapsed seconds into whole 24-hour days and sub-day remainder seconds.
    split_days : U64 -> { days : U64, remainder : U64 }
    split_days = |seconds| {
        days: seconds / 86400,
        remainder: seconds % 86400,
    }

    ## Format elapsed seconds with day, hour, minute, and second suffixes (e.g. `"2d 3h 5s"`),
    ## matching `Duration.parse_human`.
    format_days_human : U64 -> Str
    format_days_human = |seconds| {
        if seconds == 0 {
            "0s"
        } else {
            split = Duration.split_days(seconds)
            p = Duration.parts(split.remainder)
            d_part = if split.days > 0 { [Str.concat(split.days.to_str(), "d")] } else { [] }
            h_part = if p.hours > 0 { [Str.concat(p.hours.to_str(), "h")] } else { [] }
            m_part = if p.minutes > 0 { [Str.concat(p.minutes.to_str(), "m")] } else { [] }
            s_part = if p.seconds > 0 { [Str.concat(p.seconds.to_str(), "s")] } else { [] }
            Str.join_with(List.concat(List.concat(d_part, h_part), List.concat(m_part, s_part)), " ")
        }
    }

    ## Convert elapsed milliseconds to whole seconds (floor).
    from_millis_floor : U64 -> U64
    from_millis_floor = |millis| millis / 1000

    ## Convert elapsed milliseconds to whole seconds (ceiling).
    from_millis_ceil : U64 -> U64
    from_millis_ceil = |millis| if millis == 0 { 0 } else { (millis - 1) / 1000 + 1 }

    ## Convert elapsed seconds to milliseconds, failing on U64 overflow.
    to_millis : U64 -> Try(U64, [Overflow])
    to_millis = |seconds| if seconds > 18446744073709551615 / 1000 { Err(Overflow) } else { Ok(seconds * 1000) }

    ## Format elapsed seconds as an ISO-8601 duration string (e.g. `"PT0S"`, `"PT1M5S"`, `"P2DT3H5S"`).
    format_iso8601 : U64 -> Str
    format_iso8601 = |seconds| {
        if seconds == 0 {
            "PT0S"
        } else {
            split = Duration.split_days(seconds)
            p = Duration.parts(split.remainder)
            d_str = if split.days > 0 { Str.concat(split.days.to_str(), "D") } else { "" }
            h_str = if p.hours > 0 { Str.concat(p.hours.to_str(), "H") } else { "" }
            m_str = if p.minutes > 0 { Str.concat(p.minutes.to_str(), "M") } else { "" }
            s_str = if p.seconds > 0 { Str.concat(p.seconds.to_str(), "S") } else { "" }
            t_body = Str.concat(Str.concat(h_str, m_str), s_str)
            t_str = if Str.count_utf8_bytes(t_body) > 0 { Str.concat("T", t_body) } else { "" }
            Str.concat("P", Str.concat(d_str, t_str))
        }
    }

    ## Convert whole 7-day weeks to elapsed seconds, failing on U64 overflow.
    from_weeks : U64 -> Try(U64, [Overflow])
    from_weeks = |weeks| if weeks > 18446744073709551615 / 604800 { Err(Overflow) } else { Ok(weeks * 604800) }

    ## Whole elapsed 7-day weeks (floor).
    to_weeks_floor : U64 -> U64
    to_weeks_floor = |seconds| seconds / 604800

    ## Whole elapsed 7-day weeks (ceiling).
    to_weeks_ceil : U64 -> U64
    to_weeks_ceil = |seconds| if seconds == 0 { 0 } else { (seconds - 1) / 604800 + 1 }

    ## Round `seconds` down to a multiple of `step`; returns `seconds` when `step == 0`.
    quantize_floor : U64, U64 -> U64
    quantize_floor = |seconds, step| if step == 0 { seconds } else { (seconds / step) * step }

    ## Round `seconds` up to a multiple of `step`, saturating at U64 max; returns `seconds` when `step == 0`.
    quantize_ceil : U64, U64 -> U64
    quantize_ceil = |seconds, step| {
        if step == 0 {
            seconds
        } else {
            rem = seconds % step
            if rem == 0 { seconds } else { Duration.add_saturating(seconds, step - rem) }
        }
    }

    ## Return the shorter of two durations in seconds.
    min : U64, U64 -> U64
    min = |a, b| if a <= b { a } else { b }

    ## Return the longer of two durations in seconds.
    max : U64, U64 -> U64
    max = |a, b| if a >= b { a } else { b }

    ## Overflow-safe floor midpoint between two durations in seconds.
    midpoint : U64, U64 -> U64
    midpoint = |a, b| {
        (lo, hi) = if a <= b { (a, b) } else { (b, a) }
        lo + (hi - lo) / 2
    }

    ## True when `step > 0` and `seconds` is an exact multiple of `step`.
    is_multiple_of : U64, U64 -> Bool
    is_multiple_of = |seconds, step| step > 0 and seconds % step == 0

    ## Decompose elapsed seconds into whole 7-day weeks and sub-week remainder seconds.
    split_weeks : U64 -> { weeks : U64, remainder : U64 }
    split_weeks = |seconds| {
        weeks: seconds / 604800,
        remainder: seconds % 604800,
    }

    ## True when `a` is strictly longer than `b`.
    is_longer_than : U64, U64 -> Bool
    is_longer_than = |a, b| a > b

    ## True when `a` is strictly shorter than `b`.
    is_shorter_than : U64, U64 -> Bool
    is_shorter_than = |a, b| a < b

    ## True when `a` and `b` are within `tolerance` seconds of each other (inclusive).
    within_tolerance : U64, U64, U64 -> Bool
    within_tolerance = |a, b, tolerance| Duration.diff(a, b) <= tolerance

    ## Remaining fraction of `target` left after `elapsed` seconds, in permille (`0..1000`).
    remaining_permille : U64, U64 -> U64
    remaining_permille = |elapsed, target| 1000 - Duration.progress_permille(elapsed, target)
}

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
    ## Compact display: M:SS under one hour, H:MM:SS for one hour or longer.
    format_short : U64 -> Str
    format_short = |seconds|
        if seconds < 3600 {
            Str.join_with([(seconds / 60).to_str(), two(seconds % 60)], ":")
        } else {
            format(seconds)
        }

    ## Overflow-checked addition of two elapsed-second counts.
    add_checked : U64, U64 -> Try(U64, [Overflow])
    add_checked = |a, b|
        if a > 18446744073709551615 - b { Err(Overflow) }
        else { Ok(a + b) }

    ## Saturating subtraction for countdowns and remaining-time displays.
    sub_saturating : U64, U64 -> U64
    sub_saturating = |a, b|
        if a > b { a - b } else { 0 }
}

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

two = |n| if n < 10 { Str.concat("0", n.to_str()) } else { n.to_str() }

parse_human_tokens = |tokens, index, acc, seen_d, seen_h, seen_m, seen_s| {
    if index >= List.len(tokens) {
        Ok(acc)
    } else {
        match List.get(tokens, index) {
            Err(_) => Ok(acc)
            Ok(token) => {
                bytes = Str.to_utf8(token)
                n = List.len(bytes)
                if n < 2 {
                    Err(InvalidDuration)
                } else {
                    unit_byte = List.get(bytes, n - 1) ?? 0
                    digits = Str.from_utf8_lossy(List.take_first(bytes, n - 1))
                    match Decimal.parse(digits, 0) {
                        Err(Overflow) => Err(Overflow)
                        Err(_) => Err(InvalidDuration)
                        Ok(amount) => {
                            if unit_byte == 100 and !seen_d {
                                match Duration.from_days(amount) {
                                    Err(Overflow) => Err(Overflow)
                                    Ok(secs) => if secs > 18446744073709551615 - acc { Err(Overflow) }
                                        else { parse_human_tokens(tokens, index + 1, acc + secs, Bool.True, seen_h, seen_m, seen_s) }
                                }
                            } else if unit_byte == 104 and !seen_h {
                                match Duration.from_hours(amount) {
                                    Err(Overflow) => Err(Overflow)
                                    Ok(secs) => if secs > 18446744073709551615 - acc { Err(Overflow) }
                                        else { parse_human_tokens(tokens, index + 1, acc + secs, seen_d, Bool.True, seen_m, seen_s) }
                                }
                            } else if unit_byte == 109 and !seen_m {
                                match Duration.from_minutes(amount) {
                                    Err(Overflow) => Err(Overflow)
                                    Ok(secs) => if secs > 18446744073709551615 - acc { Err(Overflow) }
                                        else { parse_human_tokens(tokens, index + 1, acc + secs, seen_d, seen_h, Bool.True, seen_s) }
                                }
                            } else if unit_byte == 115 and !seen_s {
                                if amount > 18446744073709551615 - acc { Err(Overflow) }
                                else { parse_human_tokens(tokens, index + 1, acc + amount, seen_d, seen_h, seen_m, Bool.True) }
                            } else {
                                Err(InvalidDuration)
                            }
                        }
                    }
                }
            }
        }
    }
}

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
expect Duration.from_days(1) == Ok(86400)
expect Duration.from_days(18446744073709551615) == Err(Overflow)
expect Duration.diff(10, 4) == 6
expect Duration.diff(4, 10) == 6
expect Duration.clamp(5, 10, 20) == 10
expect Duration.clamp(15, 10, 20) == 15
expect Duration.clamp(25, 20, 10) == 20
expect Duration.scale_saturating(60, 0) == 0
expect Duration.scale_saturating(60, 5) == 300
expect Duration.scale_saturating(18446744073709551615, 2) == 18446744073709551615
expect Duration.format_human(0) == "0s"
expect Duration.format_human(45) == "45s"
expect Duration.format_human(60) == "1m"
expect Duration.format_human(65) == "1m 5s"
expect Duration.format_human(3605) == "1h 5s"
expect Duration.format_human(3661) == "1h 1m 1s"
expect Duration.to_minutes_floor(119) == 1
expect Duration.to_hours_floor(7200) == 2
expect Duration.to_days_floor(172800) == 2
expect Duration.sum_saturating([10, 20, 30]) == 60
expect Duration.sum_saturating([18446744073709551615, 1]) == 18446744073709551615
expect Duration.div_ceil(0, 5) == Ok(0)
expect Duration.div_ceil(10, 3) == Ok(4)
expect Duration.div_ceil(9, 3) == Ok(3)
expect Duration.div_ceil(10, 0) == Err(DivideByZero)
expect Duration.parse_human("0s") == Ok(0)
expect Duration.parse_human("1m 5s") == Ok(65)
expect Duration.parse_human("1h 1m 1s") == Ok(3661)
expect Duration.parse_human("2d 3h") == Ok(183600)
expect Duration.parse_human(Duration.format_human(3661)) == Ok(3661)
expect Duration.parse_human("") == Err(InvalidDuration)
expect Duration.parse_human("5m 2m") == Err(InvalidDuration)
expect Duration.parse_human("5x") == Err(InvalidDuration)
expect Duration.remaining(30, 100) == 70
expect Duration.remaining(120, 100) == 0
expect Duration.progress_permille(0, 0) == 1000
expect Duration.progress_permille(0, 100) == 0
expect Duration.progress_permille(25, 100) == 250
expect Duration.progress_permille(150, 100) == 1000
expect Duration.progress_permille(5000000000000000000, 10000000000000000000) == 500
expect Duration.to_minutes_ceil(0) == 0
expect Duration.to_minutes_ceil(1) == 1
expect Duration.to_minutes_ceil(60) == 1
expect Duration.to_minutes_ceil(61) == 2
expect Duration.to_hours_ceil(0) == 0
expect Duration.to_hours_ceil(3601) == 2
expect Duration.to_days_ceil(0) == 0
expect Duration.to_days_ceil(86400) == 1
expect Duration.to_days_ceil(86401) == 2
expect Duration.is_within(15, 10, 20)
expect Duration.is_within(15, 20, 10)
expect !Duration.is_within(25, 10, 20)
expect {
    s = Duration.split_days(90061)
    s.days == 1 and s.remainder == 3661
}
expect Duration.format_days_human(0) == "0s"
expect Duration.format_days_human(86400) == "1d"
expect Duration.format_days_human(183605) == "2d 3h 5s"
expect Duration.parse_human(Duration.format_days_human(183605)) == Ok(183605)
expect Duration.from_millis_floor(0) == 0
expect Duration.from_millis_floor(1999) == 1
expect Duration.from_millis_ceil(0) == 0
expect Duration.from_millis_ceil(1) == 1
expect Duration.from_millis_ceil(1000) == 1
expect Duration.from_millis_ceil(1001) == 2
expect Duration.to_millis(0) == Ok(0)
expect Duration.to_millis(42) == Ok(42000)
expect Duration.to_millis(18446744073709551615) == Err(Overflow)
expect Duration.format_iso8601(0) == "PT0S"
expect Duration.format_iso8601(45) == "PT45S"
expect Duration.format_iso8601(65) == "PT1M5S"
expect Duration.format_iso8601(3661) == "PT1H1M1S"
expect Duration.format_iso8601(86400) == "P1D"
expect Duration.format_iso8601(183605) == "P2DT3H5S"

expect Duration.from_weeks(1) == Ok(604800)
expect Duration.from_weeks(18446744073709551615) == Err(Overflow)
expect Duration.to_weeks_floor(604799) == 0
expect Duration.to_weeks_floor(604800) == 1
expect Duration.to_weeks_ceil(0) == 0
expect Duration.to_weeks_ceil(1) == 1
expect Duration.to_weeks_ceil(604800) == 1
expect Duration.to_weeks_ceil(604801) == 2
expect Duration.quantize_floor(125, 60) == 120
expect Duration.quantize_floor(125, 0) == 125
expect Duration.quantize_ceil(120, 60) == 120
expect Duration.quantize_ceil(125, 60) == 180
expect Duration.quantize_ceil(125, 0) == 125
expect Duration.quantize_ceil(18446744073709551615, 60) == 18446744073709551615

expect Duration.min(10, 25) == 10
expect Duration.min(25, 10) == 10
expect Duration.max(10, 25) == 25
expect Duration.max(25, 10) == 25
expect Duration.midpoint(10, 20) == 15
expect Duration.midpoint(20, 10) == 15
expect Duration.midpoint(10, 11) == 10
expect Duration.midpoint(18446744073709551614, 18446744073709551615) == 18446744073709551614
expect Duration.is_multiple_of(0, 60)
expect Duration.is_multiple_of(120, 60)
expect !Duration.is_multiple_of(125, 60)
expect !Duration.is_multiple_of(120, 0)

expect {
    w = Duration.split_weeks(1209665)
    w.weeks == 2 and w.remainder == 65
}
expect {
    w = Duration.split_weeks(0)
    w.weeks == 0 and w.remainder == 0
}
expect Duration.is_longer_than(61, 60)
expect !Duration.is_longer_than(60, 60)
expect Duration.is_shorter_than(59, 60)
expect !Duration.is_shorter_than(60, 60)
expect Duration.within_tolerance(100, 105, 5)
expect Duration.within_tolerance(105, 100, 5)
expect !Duration.within_tolerance(100, 106, 5)
expect Duration.remaining_permille(0, 100) == 1000
expect Duration.remaining_permille(25, 100) == 750
expect Duration.remaining_permille(100, 100) == 0
expect Duration.remaining_permille(150, 100) == 0
expect Duration.remaining_permille(0, 0) == 0
expect Duration.to_parts(0) == { hours: 0, minutes: 0, seconds: 0 }
expect Duration.to_parts(3661) == { hours: 1, minutes: 1, seconds: 1 }
expect Duration.from_hms(1, 1, 1) == Ok(3661)
expect Duration.from_hms(0, 60, 0) == Err(InvalidDuration)
expect Duration.from_hms(0, 0, 60) == Err(InvalidDuration)
expect Duration.from_hms(18446744073709551615, 0, 0) == Err(Overflow)
expect Duration.saturating_add(18446744073709551610, 10) == 18446744073709551615
expect Duration.saturating_sub(5, 10) == 0
expect Duration.saturating_sub(10, 4) == 6
expect Duration.format(0) == "0:00:00"
expect Duration.format(3661) == "1:01:01"
expect Duration.format(90069) == "25:01:09"
expect Duration.format_short(0) == "0:00"
expect Duration.format_short(65) == "1:05"
expect Duration.format_short(3599) == "59:59"
expect Duration.format_short(3600) == "1:00:00"
expect Duration.parse("0:00:00") == Ok(0)
expect Duration.parse("25:01:09") == Ok(90069)
expect Duration.parse("5124095576030431:00:15") == Ok(18446744073709551615)
expect Duration.parse("5124095576030431:00:16") == Err(Overflow)
expect Duration.parse("0:60:00") == Err(InvalidDuration)
expect Duration.parse("0:00:60") == Err(InvalidDuration)
expect Duration.parse("0:5:00") == Err(InvalidDuration)
expect Duration.parse("00:00") == Err(InvalidDuration)
expect Duration.add_checked(10, 25) == Ok(35)
expect Duration.add_checked(18446744073709551615, 1) == Err(Overflow)
expect Duration.sub_saturating(10, 4) == 6
expect Duration.sub_saturating(4, 10) == 0
