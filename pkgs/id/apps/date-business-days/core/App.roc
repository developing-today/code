import kit.Commands
import kit.Panel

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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply_diff(model, "2026-12-01", "2026-12-15")
    Submit(words) => submit(model, words)
}

Model : { mode : Str, first : Str, second : Str, count : I64, days : U64, biz : U64, result : Str, holidays : List(Str), message : Str, ok : Bool }

title = "Date Difference & Business-Day Calculator"
app_id = "date-business-days"
help = "Enter diff with two dates, add with a date and a business-day count, adddays for calendar days, or holiday with a date. Try diff 2026-12-01 2026-12-15"

init : U64 -> Model
init = |_seed| { mode: "", first: "", second: "", count: 0, days: 0, biz: 0, result: "", holidays: [], message: help, ok: Bool.True }

submit : Model, List(Str) -> Model
submit = |model, words| {
    verb = arg(words, 0)
    if verb == "diff" and List.len(words) == 3 {
        apply_diff(model, arg(words, 1), arg(words, 2))
    } else if verb == "add" and List.len(words) == 3 {
        apply_add(model, arg(words, 1), arg(words, 2), Bool.True)
    } else if verb == "adddays" and List.len(words) == 3 {
        apply_add(model, arg(words, 1), arg(words, 2), Bool.False)
    } else if verb == "holiday" and List.len(words) == 2 {
        apply_holiday(model, arg(words, 1))
    } else {
        { ..model, ok: Bool.False, message: "Try diff 2026-12-01 2026-12-15, add 2026-12-11 5, adddays 2026-12-11 5 or holiday 2026-12-25." }
    }
}

## Invalid input is a typed error in the panel: it never crashes and it
## leaves the previous result and the holiday list untouched.
apply_diff : Model, Str, Str -> Model
apply_diff = |model, first, second| {
    first_days = parse_date(first)
    second_days = parse_date(second)
    if first_days < 0 or second_days < 0 {
        { ..model, ok: Bool.False, message: "Enter real calendar dates as YYYY-MM-DD, years 1900 to 2200." }
    } else {
        lo = if first_days <= second_days { first_days } else { second_days }
        hi = if first_days <= second_days { second_days } else { first_days }
        total = (hi - lo).to_u64_wrap()
        biz = biz_between(model.holidays, lo, hi)
        { ..model, mode: "diff", first, second, count: 0, days: total, biz, result: "", ok: Bool.True, message: "${first} to ${second}: ${total.to_str()} days, ${biz.to_str()} business days." }
    }
}

apply_add : Model, Str, Str, Bool -> Model
apply_add = |model, date, count_text, business| {
    start = parse_date(date)
    count = parse_count(count_text)
    if start < 0 {
        { ..model, ok: Bool.False, message: "Enter a real calendar date as YYYY-MM-DD, years 1900 to 2200." }
    } else if count > 3650 or count < -3650 {
        { ..model, ok: Bool.False, message: "Enter a whole count from -3650 to 3650." }
    } else {
        landed = if business { add_business(model.holidays, start, count) } else { start + count }
        result = format_date(landed)
        kind = if business { "business days" } else { "calendar days" }
        { ..model, mode: if business { "add" } else { "adddays" }, first: date, second: "", count, days: 0, biz: 0, result, ok: Bool.True, message: "${date} plus ${count.to_str()} ${kind} is ${result}." }
    }
}

apply_holiday : Model, Str -> Model
apply_holiday = |model, date| {
    if parse_date(date) < 0 {
        { ..model, ok: Bool.False, message: "Enter a real calendar date as YYYY-MM-DD, years 1900 to 2200." }
    } else if List.contains(model.holidays, date) {
        { ..model, ok: Bool.True, message: "Already a holiday: ${date}" }
    } else {
        { ..model, holidays: List.append(model.holidays, date), ok: Bool.True, message: "Holiday saved: ${date}" }
    }
}

## --- Calendar arithmetic (Howard Hinnant's civil algorithms, integer only).
## Day numbers are days since 1970-01-01; validated years keep them positive.

is_leap : I64 -> Bool
is_leap = |year| (year % 4 == 0 and year % 100 != 0) or year % 400 == 0

days_in_month : I64, I64 -> I64
days_in_month = |year, month|
    if month == 2 {
        if is_leap(year) { 29 } else { 28 }
    } else if month == 4 or month == 6 or month == 9 or month == 11 {
        30
    } else {
        31
    }

days_from_civil : I64, I64, I64 -> I64
days_from_civil = |year, month, day| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + day - 1
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    era * 146097 + doe - 719468
}

civil_from_days : I64 -> { year : I64, month : I64, day : I64 }
civil_from_days = |raw| {
    z = raw + 719468
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    y = yoe + era * 400
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    day = doy - (153 * mp + 2) / 5 + 1
    month = if mp < 10 { mp + 3 } else { mp - 9 }
    { year: if month <= 2 { y + 1 } else { y }, month, day }
}

## Weekday with 0 = Sunday. 1970-01-01 (day 0) was a Thursday.
weekday : I64 -> I64
weekday = |days| (days + 4) % 7

is_business_day : List(Str), I64 -> Bool
is_business_day = |holidays, days| {
    dow = weekday(days)
    dow >= 1 and dow <= 5 and !List.contains(holidays, format_date(days))
}

## Business days in (lo, hi]: whole weeks contribute five each, the
## remainder is scanned day by day, then weekday holidays are removed.
biz_between : List(Str), I64, I64 -> U64
biz_between = |holidays, lo, hi| {
    total = hi - lo
    weeks = total / 7
    rem = total % 7
    tail = List.fold(range_list(rem.to_u64_wrap()), 0, |acc, i| {
        day = lo + weeks * 7 + (i + 1).to_i64_wrap()
        dow = weekday(day)
        if dow >= 1 and dow <= 5 { acc + 1 } else { acc }
    })
    weekday_count = weeks * 5 + tail
    holiday_hits = List.fold(holidays, 0, |acc, holiday| {
        day = parse_date(holiday)
        dow = weekday(day)
        if day > lo and day <= hi and dow >= 1 and dow <= 5 { acc + 1 } else { acc }
    })
    (weekday_count - holiday_hits).to_u64_wrap()
}

add_business : List(Str), I64, I64 -> I64
add_business = |holidays, start, count|
    if count == 0 {
        start
    } else if count > 0 {
        step_business(holidays, start, count, 1)
    } else {
        step_business(holidays, start, -count, -1)
    }

step_business : List(Str), I64, I64, I64 -> I64
step_business = |holidays, day, remaining, direction| {
    next = day + direction
    if is_business_day(holidays, next) {
        if remaining == 1 { next } else { step_business(holidays, next, remaining - 1, direction) }
    } else {
        step_business(holidays, next, remaining, direction)
    }
}

range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

## --- Parsing and formatting.

digits_only : Str -> Bool
digits_only = |text| {
    bytes = Str.to_utf8(text)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

parse_part : Str -> I64
parse_part = |text|
    if digits_only(text) and List.len(Str.to_utf8(text)) <= 4 {
        match I64.from_str(text) {
            Ok(value) => value
            Err(_) => -1
        }
    } else {
        -1
    }

## A valid date's day number (always >= 0 for years 1900-2200), or -1.
parse_date : Str -> I64
parse_date = |text| {
    parts = Str.split_on(text, "-")
    if List.len(parts) != 3 {
        -1
    } else {
        year = parse_part(arg(parts, 0))
        month = parse_part(arg(parts, 1))
        day = parse_part(arg(parts, 2))
        if year < 1900 or year > 2200 or month < 1 or month > 12 or day < 1 or day > days_in_month(year, month) {
            -1
        } else {
            days_from_civil(year, month, day)
        }
    }
}

parse_count : Str -> I64
parse_count = |text|
    if Str.starts_with(text, "-") {
        rest = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), 1))
        if digits_only(rest) and List.len(Str.to_utf8(rest)) <= 4 { -parse_part(rest) } else { 99999 }
    } else if digits_only(text) and List.len(Str.to_utf8(text)) <= 4 {
        parse_part(text)
    } else {
        99999
    }

pad2 : I64 -> Str
pad2 = |value| if value < 10 { "0${value.to_str()}" } else { value.to_str() }

format_date : I64 -> Str
format_date = |days| {
    c = civil_from_days(days)
    "${c.year.to_str()}-${pad2(c.month)}-${pad2(c.day)}"
}

## One panel: the current calculation, then the saved-holidays section.
lines : Model -> List(Str)
lines = |model| {
    results =
        if model.mode == "diff" {
            ["Days: ${model.days.to_str()}", "Business days: ${model.biz.to_str()}"]
        } else if model.mode == "add" or model.mode == "adddays" {
            ["Result date: ${model.result}"]
        } else {
            []
        }
    List.concat(results, List.map(model.holidays, |holiday| "Holiday: ${holiday}"))
}

## Snapshot the holidays and the last calculation command, never the
## derived counts; restore replays the commands in order.
snapshot : Model -> Str
snapshot = |model| {
    holiday_lines = List.map(model.holidays, |holiday| "holiday ${holiday}")
    main_lines =
        if model.mode == "diff" {
            ["diff ${model.first} ${model.second}"]
        } else if model.mode == "add" or model.mode == "adddays" {
            ["${model.mode} ${model.first} ${model.count.to_str()}"]
        } else {
            []
        }
    Str.join_with(List.concat(holiday_lines, main_lines), "\n")
}

restore : Str -> Model
restore = |text| {
    step = |model, line| if line == "" { model } else { update(model, 1, line) }
    done = List.fold(Str.split_on(text, "\n"), init(0), step)
    { ..done, message: help, ok: Bool.True }
}

## Oracles: the filed worked example (hand-checked against the 2026
## calendar), leap-year and holiday edges, malformed input, round-trip.
expect parse_date("2026-12-01") >= 0 and format_date(parse_date("2026-12-01")) == "2026-12-01"
expect format_date(parse_date("2024-02-29")) == "2024-02-29"
expect parse_date("2026-02-29") == -1 and parse_date("2026-13-01") == -1 and parse_date("12/01/2026") == -1
expect {
    m = apply_diff(init(0), "2026-12-01", "2026-12-15")
    m.days == 14 and m.biz == 10
}
expect {
    m = apply_add(init(0), "2026-12-11", "5", Bool.True)
    m.result == "2026-12-18"
}
expect {
    m = apply_add(init(0), "2026-12-18", "-5", Bool.True)
    m.result == "2026-12-11"
}
expect {
    m = apply_add(init(0), "2026-12-11", "5", Bool.False)
    m.result == "2026-12-16"
}
expect {
    with_holiday = apply_holiday(init(0), "2026-12-14")
    m = apply_diff(with_holiday, "2026-12-01", "2026-12-15")
    m.biz == 9 and m.days == 14
}
expect {
    with_holiday = apply_holiday(init(0), "2026-12-25")
    m = apply_add(with_holiday, "2026-12-24", "1", Bool.True)
    m.result == "2026-12-28"
}
expect !update(init(0), 1, "diff 2026-02-29 2026-12-01").ok
expect update(init(0), 1, "diff 2026-02-29 2026-12-01").mode == ""
expect !update(init(0), 1, "add 2026-12-11 99999").ok
expect {
    session = update(update(init(0), 1, "holiday 2026-12-14"), 1, "diff 2026-12-01 2026-12-15")
    restored = restore(snapshot(session))
    restored.mode == "diff" and restored.days == 14 and restored.biz == 9 and restored.holidays == ["2026-12-14"]
}
expect Str.contains(records(apply_diff(init(0), "2026-12-01", "2026-12-15")), "10 business days")
expect Str.contains(view(apply_diff(init(0), "2026-12-01", "2026-12-15")), "Date Difference & Business-Day Calculator")
