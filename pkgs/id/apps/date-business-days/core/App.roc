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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Business days are Monday to Friday, minus your holidays. ${help}", { reset: init, example, apply })

## `mode` is 0 before any result, 1 for the span between dates `a` and `b`,
## and 2 for `a` moved by `n` days. A move goes back when `back` is true and
## counts only business days when `business` is true. Dates are day numbers
## counted from 0000-03-01. Holidays keep the order they were added in.
Model : { mode : U64, a : U64, b : U64, n : U64, back : Bool, business : Bool, holidays : List(U64), message : Str, ok : Bool }

title = "Date Difference & Business Days"
app_id = "date-business-days"
help = "Try between 2026-12-01 2026-12-15, add 2026-12-11 5 business, subtract 2026-12-11 10, holiday 2026-12-25, unholiday 2026-12-25 or holidays clear."

## 1900-01-01 and 9999-12-31 as day numbers from 0000-03-01.
min_day : U64
min_day = 693901

max_day : U64
max_day = 3652364

## A move is at most 100000 calendar days or 10000 business days.
max_move : U64
max_move = 100000

max_business_move : U64
max_business_move = 10000

max_holidays : U64
max_holidays = 64

init : U64 -> Model
init = |_seed| { mode: 0, a: 0, b: 0, n: 0, back: Bool.False, business: Bool.False, holidays: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["between", "2026-12-01", "2026-12-15"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message }

## Every accepted command leaves a message that depends only on the state,
## so a restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = match model.mode {
        1 => "Counts include the first date and exclude the second."
        2 => if model.business { "Business days skip weekends and holidays; the start date is not counted." } else { "Calendar days count every day." }
        _ => help
    }
    { ..model, ok: Bool.True, message }
}

bad_date = "Write dates as YYYY-MM-DD, from 1900-01-01 to 9999-12-31."

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "between" and count == 3 {
        from = parse_date(arg(words, 1))
        to = parse_date(arg(words, 2))
        if from.ok and to.ok { settle({ ..model, mode: 1, a: from.value, b: to.value }) } else { refuse(model, bad_date) }
    } else if (command == "add" or command == "subtract") and (count == 3 or (count == 4 and arg(words, 3) == "business")) {
        move(model, parse_date(arg(words, 1)), digits(Str.to_utf8(arg(words, 2)), 6), command == "subtract", count == 4)
    } else if command == "holiday" and count == 2 {
        date = parse_date(arg(words, 1))
        if !date.ok {
            refuse(model, bad_date)
        } else if List.contains(model.holidays, date.value) {
            refuse(model, "That date is already a holiday.")
        } else if List.len(model.holidays) >= max_holidays {
            refuse(model, "Keep at most 64 holidays. Remove one with unholiday first.")
        } else {
            settle({ ..model, holidays: List.append(model.holidays, date.value) })
        }
    } else if command == "unholiday" and count == 2 {
        date = parse_date(arg(words, 1))
        if !date.ok {
            refuse(model, bad_date)
        } else if !List.contains(model.holidays, date.value) {
            refuse(model, "That date is not a holiday.")
        } else {
            settle({ ..model, holidays: List.keep_if(model.holidays, |h| h != date.value) })
        }
    } else if command == "holidays" and count == 2 and arg(words, 1) == "clear" {
        settle({ ..model, holidays: [] })
    } else {
        refuse(model, help)
    }
}

move : Model, { ok : Bool, value : U64 }, { ok : Bool, value : U64 }, Bool, Bool -> Model
move = |model, start, steps, back, business| {
    limit = if business { max_business_move } else { max_move }
    if !start.ok {
        refuse(model, bad_date)
    } else if !steps.ok {
        refuse(model, "Enter the number of days as a whole number, without a sign.")
    } else if steps.value > limit {
        refuse(model, if business { "Move at most 10000 business days." } else { "Move at most 100000 days." })
    } else {
        moved = { ..model, mode: 2, a: start.value, n: steps.value, back, business }
        landed = target(moved)
        if landed < min_day or landed > max_day {
            refuse(model, "The result would fall outside 1900-01-01 to 9999-12-31.")
        } else {
            settle(moved)
        }
    }
}

## Where a move lands. The bounds on dates and moves keep every step well
## clear of zero, so the unsigned arithmetic cannot wrap.
target : Model -> U64
target = |model| {
    if model.business {
        advance(model.a, model.n, model.back, model.holidays)
    } else if model.back {
        model.a - model.n
    } else {
        model.a + model.n
    }
}

advance : U64, U64, Bool, List(U64) -> U64
advance = |day, remaining, back, holidays| {
    if remaining == 0 {
        day
    } else {
        next = if back { day - 1 } else { day + 1 }
        left = if is_business(next, holidays) { remaining - 1 } else { remaining }
        advance(next, left, back, holidays)
    }
}

## 0 is Sunday. Day 0, 0000-03-01, was a Wednesday.
weekday : U64 -> U64
weekday = |day| (day + 3) % 7

is_weekday : U64 -> Bool
is_weekday = |day| {
    w = weekday(day)
    w != 0 and w != 6
}

is_business : U64, List(U64) -> Bool
is_business = |day, holidays| is_weekday(day) and !List.contains(holidays, day)

## Weekdays in [lo, hi), without looking at holidays: five per whole week
## plus the weekdays among the leftover days.
weekdays_between : U64, U64 -> U64
weekdays_between = |lo, hi| {
    span = hi - lo
    whole = span / 7
    rest_start = lo + whole * 7
    rest = List.keep_if([0, 1, 2, 3, 4, 5], |i| i < span % 7 and is_weekday(rest_start + i))
    whole * 5 + List.len(rest)
}

## Business days in [lo, hi): weekdays minus the distinct holidays that
## fall on a weekday inside the range.
business_between : U64, U64, List(U64) -> U64
business_between = |lo, hi, holidays| {
    skipped = List.keep_if(holidays, |h| h >= lo and h < hi and is_weekday(h))
    weekdays_between(lo, hi) - List.len(skipped)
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

## YYYY-MM-DD with a real calendar date from 1900-01-01 to 9999-12-31.
parse_date : Str -> { ok : Bool, value : U64 }
parse_date = |text| {
    bytes = Str.to_utf8(text)
    year = number_at(bytes, 0, 4)
    month = number_at(bytes, 5, 2)
    date = number_at(bytes, 8, 2)
    shaped = List.len(bytes) == 10 and byte_at(bytes, 4) == 45 and byte_at(bytes, 7) == 45 and year.ok and month.ok and date.ok
    if !shaped or year.value < 1900 or month.value < 1 or month.value > 12 or date.value < 1 or date.value > days_in_month(year.value, month.value) {
        { ok: Bool.False, value: 0 }
    } else {
        { ok: Bool.True, value: days_from_civil(year.value, month.value, date.value) }
    }
}

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

day_name : U64 -> Str
day_name = |day| match weekday(day) {
    0 => "Sun"
    1 => "Mon"
    2 => "Tue"
    3 => "Wed"
    4 => "Thu"
    5 => "Fri"
    _ => "Sat"
}

date_text : U64 -> Str
date_text = |day| {
    civil = civil_from_days(day)
    "${civil.year.to_str()}-${two(civil.month)}-${two(civil.date)}"
}

dated : U64 -> Str
dated = |day| "${date_text(day)} ${day_name(day)}"

signed : U64, Bool -> Str
signed = |value, negative| if negative and value > 0 { "-${value.to_str()}" } else { value.to_str() }

lines : Model -> List(Str)
lines = |model| {
    shown = match model.mode {
        1 => span_lines(model)
        2 => move_lines(model)
        _ => []
    }
    if List.is_empty(model.holidays) {
        shown
    } else {
        List.append(shown, "Holidays: ${Str.join_with(List.map(model.holidays, date_text), ", ")}")
    }
}

span_lines : Model -> List(Str)
span_lines = |model| {
    backwards = model.b < model.a
    lo = if backwards { model.b } else { model.a }
    hi = if backwards { model.a } else { model.b }
    [
        "From: ${dated(model.a)}",
        "To: ${dated(model.b)}",
        "Days: ${signed(hi - lo, backwards)}",
        "Business days: ${signed(business_between(lo, hi, model.holidays), backwards)}",
    ]
}

move_lines : Model -> List(Str)
move_lines = |model| {
    direction = if model.back { "Minus" } else { "Plus" }
    unit = if model.business { "business days" } else { "days" }
    [
        "Start: ${dated(model.a)}",
        "${direction} ${model.n.to_str()} ${unit}",
        "Result: ${dated(target(model))}",
    ]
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
    held = List.map(m.holidays, |h| "holiday ${date_text(h)}")
    kind = if m.business { " business" } else { "" }
    verb = if m.back { "subtract" } else { "add" }
    shown = match m.mode {
        1 => ["between ${date_text(m.a)} ${date_text(m.b)}"]
        2 => ["${verb} ${date_text(m.a)} ${m.n.to_str()}${kind}"]
        _ => []
    }
    Str.join_with(List.concat(held, shown), "; ")
}

restore_body : Str -> Model
restore_body = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, "; ") }
    replayed = List.fold(parts, { model: init(0), good: Bool.True }, |acc, part| {
        known = Str.starts_with(part, "holiday ") or Str.starts_with(part, "between ") or Str.starts_with(part, "add ") or Str.starts_with(part, "subtract ")
        next = update(acc.model, 1, part)
        { model: next, good: acc.good and known and next.ok }
    })
    if replayed.good { replayed.model } else { init(0) }
}

## Golden fixture, checked by hand: 2026-12-01 (Tue) to 2026-12-15 (Tue) is
## 14 days, and the weekdays from the 1st up to the 15th are 1-4, 7-11 and
## 14, so 10 business days. Five business days after Fri 2026-12-11 are
## 14, 15, 16, 17 and 18, landing on Fri 2026-12-18.
expect lines(example(init(0))) == ["From: 2026-12-01 Tue", "To: 2026-12-15 Tue", "Days: 14", "Business days: 10"]
expect lines(update(init(0), 1, "add 2026-12-11 5 business")) == ["Start: 2026-12-11 Fri", "Plus 5 business days", "Result: 2026-12-18 Fri"]
expect List.last(lines(update(init(0), 1, "add 2026-12-11 5"))) == Ok("Result: 2026-12-16 Wed")
expect List.last(lines(update(init(0), 1, "subtract 2026-12-11 10"))) == Ok("Result: 2026-12-01 Tue")
expect List.last(lines(update(init(0), 1, "subtract 2026-12-14 1 business"))) == Ok("Result: 2026-12-11 Fri")
expect List.last(lines(update(init(0), 1, "subtract 2026-12-18 5 business"))) == Ok("Result: 2026-12-11 Fri")
# Zero moves stay put, even from a weekend.
expect List.last(lines(update(init(0), 1, "add 2026-12-12 0 business"))) == Ok("Result: 2026-12-12 Sat")
expect List.last(lines(update(init(0), 1, "add 2026-12-12 1 business"))) == Ok("Result: 2026-12-14 Mon")
# Reversed dates give negative counts; equal dates give zero.
expect lines(update(init(0), 1, "between 2026-12-15 2026-12-01")) == ["From: 2026-12-15 Tue", "To: 2026-12-01 Tue", "Days: -14", "Business days: -10"]
expect lines(update(init(0), 1, "between 2026-12-05 2026-12-05")) == ["From: 2026-12-05 Sat", "To: 2026-12-05 Sat", "Days: 0", "Business days: 0"]
expect List.get(lines(update(init(0), 1, "between 2026-12-05 2026-12-07")), 3) == Ok("Business days: 0")
# Leap years: 2024-02-28 to 2024-03-01 is 2 days, 2023's is 1, 1900 had no 29 February.
expect List.get(lines(update(init(0), 1, "between 2024-02-28 2024-03-01")), 2) == Ok("Days: 2")
expect List.get(lines(update(init(0), 1, "between 2023-02-28 2023-03-01")), 2) == Ok("Days: 1")
expect !update(init(0), 1, "between 1900-02-29 1900-03-01").ok
expect update(init(0), 1, "between 2000-02-29 2000-03-01").ok
# The whole supported range: 1900-01-01 (Mon) to 9999-12-31 (Fri).
expect lines(update(init(0), 1, "between 1900-01-01 9999-12-31")) == ["From: 1900-01-01 Mon", "To: 9999-12-31 Fri", "Days: 2958463", "Business days: 2113189"]
expect List.get(lines(update(init(0), 1, "between 2026-01-01 2027-01-01")), 3) == Ok("Business days: 261")
# Holidays skip only weekdays inside the range, and moves step over them.
with_holidays : Model
with_holidays = update(update(init(0), 1, "holiday 2026-12-25"), 1, "holiday 2026-12-26")
expect List.get(lines(update(with_holidays, 1, "between 2026-12-21 2027-01-04")), 3) == Ok("Business days: 9")
expect List.last(lines(update(with_holidays, 1, "between 2026-12-21 2027-01-04"))) == Ok("Holidays: 2026-12-25, 2026-12-26")
expect List.get(lines(update(with_holidays, 1, "add 2026-12-24 1 business")), 2) == Ok("Result: 2026-12-28 Mon")
expect List.get(lines(update(with_holidays, 1, "subtract 2026-12-28 1 business")), 2) == Ok("Result: 2026-12-24 Thu")
expect List.get(lines(update(with_holidays, 1, "between 2026-12-25 2026-12-26")), 3) == Ok("Business days: 0")
expect List.get(lines(update(update(with_holidays, 1, "unholiday 2026-12-25"), 1, "between 2026-12-21 2027-01-04")), 3) == Ok("Business days: 10")
expect update(with_holidays, 1, "holidays clear").holidays == []
expect !update(with_holidays, 1, "holiday 2026-12-25").ok
expect !update(with_holidays, 1, "unholiday 2026-12-24").ok
# Range and size limits.
expect List.last(lines(update(init(0), 1, "add 9999-12-30 1"))) == Ok("Result: 9999-12-31 Fri")
expect update(init(0), 1, "add 9999-12-31 1").message == "The result would fall outside 1900-01-01 to 9999-12-31."
expect !update(init(0), 1, "subtract 1900-01-01 1 business").ok
expect !update(init(0), 1, "add 2026-12-11 10001 business").ok
expect update(init(0), 1, "add 2026-12-11 10000 business").ok
expect !update(init(0), 1, "add 2026-12-11 100001").ok
# Malformed input is a typed error that keeps the previous result.
expect update(init(0), 1, "between 2026-13-01 2026-12-15").message == bad_date
expect !update(init(0), 1, "between 2026-2-01 2026-12-15").ok
expect !update(init(0), 1, "between 1899-12-31 2026-12-15").ok
expect !update(init(0), 1, "between 2026-12-01").ok
expect !update(init(0), 1, "add 2026-12-11 -5").ok
expect !update(init(0), 1, "add 2026-12-11 5 weekdays").ok
expect !update(init(0), 1, "").ok
expect lines(update(example(init(0)), 1, "between nope 2026-12-15")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "between 2026-12-01 2026-12-15"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(with_holidays, 1, "subtract 2026-12-28 1 business")) == "holiday 2026-12-25; holiday 2026-12-26; subtract 2026-12-28 1 business"
expect restore_body(snapshot_body(update(with_holidays, 1, "subtract 2026-12-28 1 business"))) == update(with_holidays, 1, "subtract 2026-12-28 1 business")
expect restore_body(snapshot_body(with_holidays)) == with_holidays
expect restore_body("") == init(0) and snapshot_body(init(0)) == ""
expect restore_body("between 2026-12-01 2026-12-32") == init(0) and restore_body("between 2026-12-01 2026-12-15; nope") == init(0)
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Date Difference & Business Days") and Str.contains(records(example(init(0))), "Business days: 10")
expect Str.contains(stdio_view(update(init(0), 1, "add 2026-12-11 5 business")), "Result: 2026-12-18 Fri")
