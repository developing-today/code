import kit.Commands
import kit.Panel
import lib.RocText

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Epochs count seconds from 1970-01-01T00:00:00Z. ${help}", { reset: init, example, apply })

## `mode` is 0 before any conversion, 1 for an instant and 2 for a duration.
## An instant's `value` is epoch milliseconds; a duration's is seconds.
## The display offset is `offset` minutes east of UTC, or west when `east`
## is false. A zero offset is always stored as east.
Model : { mode : U64, value : U64, east : Bool, offset : U64, message : Str, ok : Bool }

title = "Epoch & Duration Converter"
app_id = "epoch-time-convert"
help = "Try epoch 0, millis 1700000000000, iso 2024-02-29T12:30:00Z, duration 90061 or duration 1d 1h. Enter zone +05:30 to also show that offset."

day : U64
day = 86400

## Days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar.
epoch_days : U64
epoch_days = 719468

## 9999-12-31T23:59:59Z, the last second with a four-digit year.
max_seconds : U64
max_seconds = 253402300799

max_millis : U64
max_millis = max_seconds * 1000 + 999

## Durations stay under a million days.
max_span : U64
max_span = 1000000 * day

## UTC offsets in use run from -12:00 to +14:00; accept up to 14 hours either way.
max_offset : U64
max_offset = 14 * 60

init : U64 -> Model
init = |_seed| { mode: 0, value: 0, east: Bool.True, offset: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["epoch", "0"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message }

## Every accepted command leaves a message that depends only on the state,
## so a restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = match model.mode {
        1 => "Times use the Gregorian calendar and ignore leap seconds."
        2 => "A day is counted as exactly 24 hours."
        _ => if model.offset == 0 { help } else { "Times will also show at ${zone_text(model.east, model.offset)}." }
    }
    { ..model, ok: Bool.True, message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "epoch" and count == 2 {
        instant(model, digits(Str.to_utf8(arg(words, 1)), 12), 1000)
    } else if command == "millis" and count == 2 {
        instant(model, digits(Str.to_utf8(arg(words, 1)), 15), 1)
    } else if command == "iso" and count == 2 {
        parsed = parse_iso(arg(words, 1))
        if parsed.ok { settle({ ..model, mode: 1, value: parsed.value }) } else { refuse(model, parsed.why) }
    } else if command == "duration" and count >= 2 and count <= 5 {
        span = parse_span(List.drop_first(words, 1))
        if !span.ok {
            refuse(model, "Write a duration as whole seconds, like 90061, or as parts like 1d 1h 1m 1s.")
        } else if span.value >= max_span {
            refuse(model, "Choose a duration under 1000000 days.")
        } else {
            settle({ ..model, mode: 2, value: span.value })
        }
    } else if command == "zone" and count == 2 {
        zone = parse_zone(arg(words, 1))
        if zone.ok { settle({ ..model, east: zone.east, offset: zone.offset }) } else { refuse(model, "Write an offset like +05:30, -08:00 or Z, at most 14 hours from UTC.") }
    } else {
        refuse(model, help)
    }
}

instant : Model, { ok : Bool, value : U64 }, U64 -> Model
instant = |model, parsed, scale| {
    if !parsed.ok {
        refuse(model, "Enter whole seconds or milliseconds, without signs, commas or a decimal point.")
    } else if parsed.value * scale > max_millis {
        refuse(model, "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z.")
    } else {
        settle({ ..model, mode: 1, value: parsed.value * scale })
    }
}

## ASCII digits only, at least one and at most `most` of them.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| List.get(bytes, index) ?? 0

number_at : List(U8), U64, U64 -> { ok : Bool, value : U64 }
number_at = |bytes, start, len| {
    if start + len > List.len(bytes) { { ok: Bool.False, value: 0 } } else { digits(List.sublist(bytes, { start, len }), len) }
}

parse_zone : Str -> { ok : Bool, east : Bool, offset : U64 }
parse_zone = |text| {
    bytes = Str.to_utf8(text)
    if text == "Z" or text == "z" or text == "UTC" or text == "utc" {
        { ok: Bool.True, east: Bool.True, offset: 0 }
    } else {
        sign = byte_at(bytes, 0)
        hours = number_at(bytes, 1, 2)
        minutes = number_at(bytes, 4, 2)
        offset = hours.value * 60 + minutes.value
        if List.len(bytes) != 6 or (sign != 43 and sign != 45) or byte_at(bytes, 3) != 58 or !hours.ok or !minutes.ok or minutes.value > 59 or offset > max_offset {
            { ok: Bool.False, east: Bool.True, offset: 0 }
        } else {
            { ok: Bool.True, east: sign == 43 or offset == 0, offset }
        }
    }
}

zone_text : Bool, U64 -> Str
zone_text = |east, offset| {
    if offset == 0 {
        "Z"
    } else {
        sign = if east { "+" } else { "-" }
        "${sign}${two(offset / 60)}:${two(offset % 60)}"
    }
}

leap : U64 -> Bool
leap = |year| (year % 4 == 0 and year % 100 != 0) or year % 400 == 0

days_in_month : U64, U64 -> U64
days_in_month = |year, month| match month {
    2 => if leap(year) { 29 } else { 28 }
    4 => 30
    6 => 30
    9 => 30
    11 => 30
    _ => 31
}

## Days since 0000-03-01 for a date from year 1 on (Howard Hinnant's
## days_from_civil, shifted so every value stays unsigned).
days_from_civil : U64, U64, U64 -> U64
days_from_civil = |year, month, date| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + date - 1
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

## The inverse of days_from_civil.
civil_from_days : U64 -> { year : U64, month : U64, date : U64 }
civil_from_days = |z| {
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    date = doy - (153 * mp + 2) / 5 + 1
    month = if mp < 10 { mp + 3 } else { mp - 9 }
    year = if month <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }
    { year, month, date }
}

## The fraction's digits, up to the first byte that is not a digit.
fraction_digits : List(U8) -> U64
fraction_digits = |bytes| {
    counted = List.fold(bytes, { count: 0, done: Bool.False }, |acc, b| {
        if acc.done or b < 48 or b > 57 { { ..acc, done: Bool.True } } else { { ..acc, count: acc.count + 1 } }
    })
    counted.count
}

## RFC 3339 date-times: 2024-02-29T12:30:00Z, with an optional fraction of
## one to three digits and a Z or a +HH:MM / -HH:MM offset.
parse_iso : Str -> { ok : Bool, value : U64, why : Str }
parse_iso = |text| {
    bytes = Str.to_utf8(text)
    year = number_at(bytes, 0, 4)
    month = number_at(bytes, 5, 2)
    date = number_at(bytes, 8, 2)
    hour = number_at(bytes, 11, 2)
    minute = number_at(bytes, 14, 2)
    second = number_at(bytes, 17, 2)
    t = byte_at(bytes, 10)
    has_fraction = byte_at(bytes, 19) == 46
    places = if has_fraction { fraction_digits(List.drop_first(bytes, 20)) } else { 0 }
    fraction = number_at(bytes, 20, places)
    zone_start = if has_fraction { 20 + places } else { 19 }
    zone = parse_zone(Str.from_utf8_lossy(List.drop_first(bytes, zone_start)))
    millis = match places {
        1 => fraction.value * 100
        2 => fraction.value * 10
        3 => fraction.value
        _ => 0
    }
    shaped = List.len(bytes) >= 20 and byte_at(bytes, 4) == 45 and byte_at(bytes, 7) == 45 and (t == 84 or t == 116) and byte_at(bytes, 13) == 58 and byte_at(bytes, 16) == 58
    fields = year.ok and month.ok and date.ok and hour.ok and minute.ok and second.ok and (!has_fraction or (places >= 1 and places <= 3 and fraction.ok))
    if !shaped or !fields or !zone.ok {
        { ok: Bool.False, value: 0, why: "Write a time like 2024-02-29T12:30:00Z or 2024-02-29T12:30:00.250+05:30." }
    } else if year.value == 0 or month.value < 1 or month.value > 12 or date.value < 1 or date.value > days_in_month(year.value, month.value) {
        { ok: Bool.False, value: 0, why: "That calendar date does not exist." }
    } else if hour.value > 23 or minute.value > 59 or second.value > 59 {
        { ok: Bool.False, value: 0, why: "Use hours 00 to 23 and minutes and seconds 00 to 59." }
    } else {
        local = days_from_civil(year.value, month.value, date.value) * day + hour.value * 3600 + minute.value * 60 + second.value
        shift = zone.offset * 60
        utc = if zone.east { local - shift } else { local + shift }
        start = epoch_days * day
        if utc < start or utc - start > max_seconds {
            { ok: Bool.False, value: 0, why: "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z." }
        } else {
            { ok: Bool.True, value: (utc - start) * 1000 + millis, why: "" }
        }
    }
}

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

three : U64 -> Str
three = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

## `seconds` counts from 0000-03-01; years shown here are always 1969 or later.
stamp : U64, U64, Str -> Str
stamp = |seconds, millis, suffix| {
    civil = civil_from_days(seconds / day)
    clock = seconds % day
    fraction = if millis == 0 { "" } else { ".${three(millis)}" }
    "${civil.year.to_str()}-${two(civil.month)}-${two(civil.date)}T${two(clock / 3600)}:${two(clock % 3600 / 60)}:${two(clock % 60)}${fraction}${suffix}"
}

span_text : U64 -> Str
span_text = |total| {
    parts = [
        { count: total / day, unit: "d" },
        { count: total % day / 3600, unit: "h" },
        { count: total % 3600 / 60, unit: "m" },
        { count: total % 60, unit: "s" },
    ]
    kept = List.keep_if(parts, |part| part.count > 0)
    if List.is_empty(kept) { "0s" } else { Str.join_with(List.map(kept, |part| "${part.count.to_str()}${part.unit}"), " ") }
}

## Whole seconds, or parts like 1d 1h 1m 1s with each unit at most once.
parse_span : List(Str) -> { ok : Bool, value : U64 }
parse_span = |words| {
    whole = digits(Str.to_utf8(arg(words, 0)), 12)
    if List.len(words) == 1 and whole.ok {
        whole
    } else {
        folded = List.fold(words, { ok: Bool.True, value: 0, seen: [] }, |acc, word| {
            bytes = Str.to_utf8(word)
            unit = List.last(bytes) ?? 0
            count = digits(List.drop_last(bytes, 1), 9)
            size = match unit {
                100 => day
                104 => 3600
                109 => 60
                115 => 1
                _ => 0
            }
            if !acc.ok or !count.ok or size == 0 or List.contains(acc.seen, unit) {
                { ..acc, ok: Bool.False }
            } else {
                { ok: Bool.True, value: acc.value + count.value * size, seen: List.append(acc.seen, unit) }
            }
        })
        { ok: folded.ok and !List.is_empty(words), value: folded.value }
    }
}

lines : Model -> List(Str)
lines = |model| match model.mode {
    1 => instant_lines(model)
    2 => [
        "Duration: ${span_text(model.value)}",
        "Seconds: ${model.value.to_str()}",
        "Milliseconds: ${(model.value * 1000).to_str()}",
    ]
    _ => []
}

instant_lines : Model -> List(Str)
instant_lines = |model| {
    seconds = model.value / 1000
    millis = model.value % 1000
    absolute = epoch_days * day + seconds
    seconds_text = if millis == 0 { seconds.to_str() } else { "${seconds.to_str()}.${three(millis)}" }
    shown = [
        "UTC: ${stamp(absolute, millis, "Z")}",
        "Epoch seconds: ${seconds_text}",
        "Epoch milliseconds: ${model.value.to_str()}",
    ]
    if model.offset == 0 {
        shown
    } else {
        zone = zone_text(model.east, model.offset)
        local = if model.east { absolute + model.offset * 60 } else { absolute - model.offset * 60 }
        List.append(shown, "At ${zone}: ${stamp(local, millis, zone)}")
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |m| {
    zone = if m.offset == 0 { [] } else { ["zone ${zone_text(m.east, m.offset)}"] }
    shown = match m.mode {
        1 => ["millis ${m.value.to_str()}"]
        2 => ["duration ${m.value.to_str()}"]
        _ => []
    }
    Str.join_with(List.concat(zone, shown), "; ")
}

restore_body : Str -> Model
restore_body = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, "; ") }
    replayed = List.fold(parts, { model: init(0), good: Bool.True }, |acc, part| {
        known = Str.starts_with(part, "zone ") or Str.starts_with(part, "millis ") or Str.starts_with(part, "duration ")
        next = update(acc.model, 1, part)
        { model: next, good: acc.good and known and next.ok }
    })
    if replayed.good { replayed.model } else { init(0) }
}

## Oracles from published references: 1970-01-01 is epoch 0, 2000-01-01 is
## 946684800, 1700000000 is 2023-11-14T22:13:20Z, 9999-12-31T23:59:59Z is
## 253402300799, and 90061 = 86400 + 3600 + 60 + 1.
expect lines(example(init(0))) == ["UTC: 1970-01-01T00:00:00Z", "Epoch seconds: 0", "Epoch milliseconds: 0"]
expect lines(update(init(0), 1, "duration 90061")) == ["Duration: 1d 1h 1m 1s", "Seconds: 90061", "Milliseconds: 90061000"]
expect lines(update(init(0), 1, "duration 1d 1h 1m 1s")) == lines(update(init(0), 1, "duration 90061"))
expect lines(update(init(0), 1, "duration 1s 1m")) == ["Duration: 1m 1s", "Seconds: 61", "Milliseconds: 61000"]
expect lines(update(init(0), 1, "duration 0")) == ["Duration: 0s", "Seconds: 0", "Milliseconds: 0"]
expect lines(update(init(0), 1, "duration 2d")) == ["Duration: 2d", "Seconds: 172800", "Milliseconds: 172800000"]
expect List.first(lines(update(init(0), 1, "epoch 1700000000"))) == Ok("UTC: 2023-11-14T22:13:20Z")
expect lines(update(init(0), 1, "iso 2000-01-01T00:00:00Z")) == ["UTC: 2000-01-01T00:00:00Z", "Epoch seconds: 946684800", "Epoch milliseconds: 946684800000"]
expect lines(update(init(0), 1, "iso 2024-02-29T12:30:00.250+05:30")) == ["UTC: 2024-02-29T07:00:00.250Z", "Epoch seconds: 1709190000.250", "Epoch milliseconds: 1709190000250"]
expect lines(update(init(0), 1, "iso 2024-02-29t12:30:00.25z")) == ["UTC: 2024-02-29T12:30:00.250Z", "Epoch seconds: 1709209800.250", "Epoch milliseconds: 1709209800250"]
expect lines(update(init(0), 1, "iso 1969-12-31T19:00:00-05:00")) == lines(example(init(0)))
expect lines(update(init(0), 1, "millis 1500")) == ["UTC: 1970-01-01T00:00:01.500Z", "Epoch seconds: 1.500", "Epoch milliseconds: 1500"]
expect List.first(lines(update(init(0), 1, "epoch 253402300799"))) == Ok("UTC: 9999-12-31T23:59:59Z")
expect List.first(lines(update(init(0), 1, "millis 253402300799999"))) == Ok("UTC: 9999-12-31T23:59:59.999Z")
expect List.first(lines(update(init(0), 1, "epoch 951782400"))) == Ok("UTC: 2000-02-29T00:00:00Z")
expect List.first(lines(update(init(0), 1, "epoch 4107542400"))) == Ok("UTC: 2100-03-01T00:00:00Z")
# A chosen offset adds a local line, including one that falls in 1969.
expect List.last(lines(update(update(init(0), 1, "zone -05:00"), 1, "epoch 0"))) == Ok("At -05:00: 1969-12-31T19:00:00-05:00")
expect List.last(lines(update(update(init(0), 1, "epoch 1700000000"), 1, "zone +14:00"))) == Ok("At +14:00: 2023-11-15T12:13:20+14:00")
expect lines(update(update(update(init(0), 1, "zone +05:30"), 1, "zone Z"), 1, "epoch 0")) == lines(example(init(0)))
expect update(update(init(0), 1, "zone -00:00"), 1, "epoch 0") == example(init(0))
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "epoch 253402300800").ok
expect !update(init(0), 1, "millis 253402300800000").ok
expect !update(init(0), 1, "epoch -1").ok
expect !update(init(0), 1, "epoch 1.5").ok
expect !update(init(0), 1, "epoch 1,000").ok
expect !update(init(0), 1, "epoch").ok
expect update(init(0), 1, "iso 2023-02-29T00:00:00Z").message == "That calendar date does not exist."
expect update(init(0), 1, "iso 1969-12-31T23:59:59Z").message == "Choose a time from 1970-01-01T00:00:00Z to 9999-12-31T23:59:59Z."
expect !update(init(0), 1, "iso 1970-01-01T05:00:00+05:30").ok
expect !update(init(0), 1, "iso 2024-01-01T24:00:00Z").ok
expect !update(init(0), 1, "iso 2024-01-01T23:59:60Z").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00.1234Z").ok
expect !update(init(0), 1, "iso 2024-01-01T00:00:00.Z").ok
expect !update(init(0), 1, "iso 2024-01-01 00:00:00Z").ok
expect !update(init(0), 1, "iso 2024-1-01T00:00:00Z").ok
expect !update(init(0), 1, "duration 1x").ok
expect !update(init(0), 1, "duration 1d 1d").ok
expect !update(init(0), 1, "duration d").ok
expect !update(init(0), 1, "duration 1000000d").ok
expect !update(init(0), 1, "zone +14:01").ok
expect !update(init(0), 1, "zone 05:30").ok
expect !update(init(0), 1, "zone +5:30").ok
expect !update(init(0), 1, "convert 0").ok
expect lines(update(example(init(0)), 1, "epoch nope")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "millis 0"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(update(init(0), 1, "zone +05:30"), 1, "duration 61")) == "zone +05:30; duration 61"
expect restore_body("zone +05:30; duration 61") == update(update(init(0), 1, "zone +05:30"), 1, "duration 61")
expect restore_body(snapshot_body(update(init(0), 1, "zone -08:00"))) == update(init(0), 1, "zone -08:00")
expect restore_body("") == init(0) and snapshot_body(init(0)) == ""
expect restore_body("epoch 0") == init(0) and restore_body("millis 0; nope 1") == init(0) and restore_body("millis -1") == init(0)
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Epoch & Duration Converter") and Str.contains(records(example(init(0))), "UTC: 1970-01-01T00:00:00Z")
expect Str.contains(stdio_view(update(init(0), 1, "duration 90061")), "Duration: 1d 1h 1m 1s")
