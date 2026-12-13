import Decimal

## Round-trip elapsed seconds as H:MM:SS with hours that can exceed one day.
Duration := {}.{
    format : U64 -> Str
    format = |seconds| {
        hours = seconds / 3600
        minutes = (seconds / 60) % 60
        Str.join_with([hours.to_str(), two(minutes), two(seconds % 60)], ":")
    }

    parse : Str -> Try(U64, [InvalidDuration, Overflow])
    parse = |text| {
        if Str.count_utf8_bytes(text) > 26 {
            Err(InvalidDuration)
        } else {
            parts = Str.split_on(text, ":")
            hours = List.get(parts, 0) ?? ""
            minutes = List.get(parts, 1) ?? ""
            seconds = List.get(parts, 2) ?? ""
            if List.len(parts) != 3 or Str.count_utf8_bytes(minutes) != 2 or Str.count_utf8_bytes(seconds) != 2 {
                Err(InvalidDuration)
            } else {
                m = Decimal.parse(minutes, 0) ?? 60
                s = Decimal.parse(seconds, 0) ?? 60
                if m >= 60 or s >= 60 {
                    Err(InvalidDuration)
                } else {
                    tail = m * 60 + s
                    match Decimal.parse(hours, 0) {
                        Err(Overflow) => Err(Overflow)
                        Err(_) => Err(InvalidDuration)
                        Ok(h) => {
                            if h > (18446744073709551615 - tail) / 3600 { Err(Overflow) }
                            else { Ok(h * 3600 + tail) }
                        }
                    }
                }
            }
        }
    }
}

two : U64 -> Str
two = |n| if n < 10 { Str.concat("0", n.to_str()) } else { n.to_str() }
