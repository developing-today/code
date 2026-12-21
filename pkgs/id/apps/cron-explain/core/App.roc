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

## `expr` is the last expression that parsed, as its command line, and
## `from` the moment after which runs are listed, in Unix seconds.
Model : { expr : Str, from : [Unset, At(U64)], lines : List(Str), message : Str, ok : Bool }

## A schedule: allowed values per field, indexed by value.
Spec : {
    seconds : List(Bool),
    minutes : List(Bool),
    hours : List(Bool),
    days : List(Bool),
    months : List(Bool),
    weekdays : List(Bool),
    years : List(Bool),
    rule : [Either, Both],
    dom_any : Bool,
    dow_any : Bool,
    timer : Bool,
}

title = "Cron & systemd Timer Explainer"
app_id = "cron-explain"
help = "Enter cron and five fields, like cron 0 9 * * 1-5, or cron @daily. Enter timer and a systemd OnCalendar line, like timer Mon..Fri *-*-* 09:00. Enter from and a UTC time, like from 2026-12-11T10:00, to list the next five runs after it."

limit : U64
limit = 512

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |_seed| { expr: "", from: Unset, lines: [], message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => fail(model, "Enter one expression at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply(apply(model, ["from", "2026-12-11T10:00"]), ["cron", "0", "9", "*", "*", "1-5"])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "cron" => show({ ..model, expr: Str.join_with(words, " ") }, model)
    "timer" => show({ ..model, expr: Str.join_with(words, " ") }, model)
    "from" => match moment(Commands.arg(words, 1)) {
        Ok(seconds) if List.len(words) == 2 => show({ ..model, from: At(seconds) }, model)
        _ => fail(model, "Give from a UTC time from 1970 to 9999, like from 2026-12-11T10:00 or from 2026-12-11.")
    }
    _ => fail(model, help)
}

## Explain `next.expr` from `next.from`, or keep `before` and say why not.
show : Model, Model -> Model
show = |next, before| {
    if next.expr == "" {
        { ..next, lines: [], ok: Bool.True, message: "Listing runs after ${stamp(seconds_of(next.from), Bool.False)} UTC. Enter cron or timer and an expression." }
    } else {
        match explain(next.expr, next.from) {
            Ok(shown) => { ..next, lines: shown.lines, ok: Bool.True, message: shown.message }
            Err(message) => fail(before, message)
        }
    }
}

seconds_of : [Unset, At(U64)] -> U64
seconds_of = |from| match from {
    At(seconds) => seconds
    Unset => 0
}

explain : Str, [Unset, At(U64)] -> Try({ lines : List(Str), message : Str }, Str)
explain = |expr, from| {
    words = Str.split_on(expr, " ")
    kind = Commands.arg(words, 0)
    rest = List.drop_first(words, 1)
    parsed = if kind == "cron" { cron(rest) } else { timer(rest) }
    match parsed {
        Err(message) => Err(message)
        Ok(spec) => {
            reading = "Reads: ${describe(spec)}"
            fields = if spec.timer { "OnCalendar: ${Str.join_with(rest, " ")}" } else { "Cron fields: ${Str.join_with(rest, " ")}" }
            run_lines = match from {
                Unset => ["Enter from and a UTC time, like from 2026-12-11T10:00, to list the next runs."]
                At(start) => {
                    found = upcoming(spec, start, 5)
                    heading = "Next runs after ${stamp(start, spec.timer)} UTC:"
                    if List.is_empty(found) { [heading, "none in the next 12 years"] } else { List.prepend(List.map(found, |t| stamp(t, spec.timer)), heading) }
                }
            }
            message = if either(spec) and !spec.dom_any and !spec.dow_any {
                "Both day of month and day of week are set, so cron runs on a day when either one matches, not only when both do."
            } else if spec.timer {
                "systemd runs on a day only when the weekday and the date both match. Times are UTC here; systemd uses the machine's time zone unless the line names one."
            } else {
                "Times are UTC here; cron uses the machine's time zone."
            }
            Ok({ lines: List.concat([reading, fields], run_lines), message })
        }
    }
}

# --- Parsing ---

month_names : List(Str)
month_names = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]

day_names : List(Str)
day_names = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]

## Names count from `base`: months from 1, weekdays from 0.
Names : { list : List(Str), base : U64 }

no_names : Names
no_names = { list: [], base: 0 }

cron : List(Str) -> Try(Spec, Str)
cron = |fields| match fields {
    ["@yearly"] => cron(["0", "0", "1", "1", "*"])
    ["@annually"] => cron(["0", "0", "1", "1", "*"])
    ["@monthly"] => cron(["0", "0", "1", "*", "*"])
    ["@weekly"] => cron(["0", "0", "*", "*", "0"])
    ["@daily"] => cron(["0", "0", "*", "*", "*"])
    ["@midnight"] => cron(["0", "0", "*", "*", "*"])
    ["@hourly"] => cron(["0", "*", "*", "*", "*"])
    ["@reboot"] => Err("@reboot runs once when the machine starts, so it has no next run time.")
    [minute, hour, dom, month, dow] => {
        parts = (
            field("minute", minute, 0, 59, no_names, "-"),
            field("hour", hour, 0, 23, no_names, "-"),
            field("day of month", dom, 1, 31, no_names, "-"),
            field("month", month, 1, 12, { list: month_names, base: 1 }, "-"),
            field("day of week", dow, 0, 7, { list: day_names, base: 0 }, "-"),
        )
        match parts {
            (Ok(minutes), Ok(hours), Ok(days), Ok(months), Ok(weekdays)) => Ok({
                seconds: only(60, 0),
                minutes,
                hours,
                days,
                months,
                weekdays: fold_sunday(weekdays),
                years: [],
                rule: Either,
                dom_any: Str.starts_with(dom, "*") or dom == "?",
                dow_any: Str.starts_with(dow, "*") or dow == "?",
                timer: Bool.False,
            })
            (Err(e), _, _, _, _) => Err(e)
            (_, Err(e), _, _, _) => Err(e)
            (_, _, Err(e), _, _) => Err(e)
            (_, _, _, Err(e), _) => Err(e)
            (_, _, _, _, Err(e)) => Err(e)
        }
    }
    _ => Err("Cron needs five fields: minute, hour, day of month, month and day of week, like cron 0 9 * * 1-5. This has ${List.len(fields).to_str()}.")
}

## Cron allows 7 for Sunday as well as 0.
fold_sunday : List(Bool) -> List(Bool)
fold_sunday = |weekdays| {
    sunday = (List.get(weekdays, 0) ?? Bool.False) or (List.get(weekdays, 7) ?? Bool.False)
    List.set(List.take_first(weekdays, 7), 0, sunday) ?? weekdays
}

only : U64, U64 -> List(Bool)
only = |size, chosen| List.map(upto(size), |i| i == chosen)

## 0, 1, … up to but not including `n`.
upto : U64 -> List(U64)
upto = |n| List.map_with_index(List.repeat(0, n), |_, i| i)

either : Spec -> Bool
either = |spec| match spec.rule {
    Either => Bool.True
    Both => Bool.False
}

everything : U64 -> List(Bool)
everything = |size| List.repeat(Bool.True, size)

timer : List(Str) -> Try(Spec, Str)
timer = |words| match words {
    ["minutely"] => timer(["*-*-*", "*:*:00"])
    ["hourly"] => timer(["*-*-*", "*:00:00"])
    ["daily"] => timer(["*-*-*", "00:00:00"])
    ["weekly"] => timer(["Mon", "*-*-*", "00:00:00"])
    ["monthly"] => timer(["*-*-01", "00:00:00"])
    ["yearly"] => timer(["*-01-01", "00:00:00"])
    ["annually"] => timer(["*-01-01", "00:00:00"])
    ["quarterly"] => timer(["*-01,04,07,10-01", "00:00:00"])
    ["semiannually"] => timer(["*-01,07-01", "00:00:00"])
    [] => Err("Enter timer and an OnCalendar line, like timer Mon..Fri *-*-* 09:00.")
    _ => {
        first = List.first(words) ?? ""
        has_day = List.any(Str.to_utf8(first), |c| (c >= 65 and c <= 90) or (c >= 97 and c <= 122))
        day_word = if has_day { first } else { "*" }
        others = if has_day { List.drop_first(words, 1) } else { words }
        date_word = List.find_first(others, |w| Str.contains(w, "-") and !Str.contains(w, ":")) ?? "*-*-*"
        time_word = List.find_first(others, |w| Str.contains(w, ":")) ?? "00:00:00"
        known = List.len(List.keep_if(others, |w| w == date_word or w == time_word))
        if List.len(others) > 2 or known != List.len(others) {
            Err("Read the OnCalendar line as weekdays, then year-month-day, then hour:minute[:second], like Mon..Fri *-*-* 09:00. Time zones and ~ last-day dates are not supported.")
        } else {
            calendar(day_word, date_word, time_word)
        }
    }
}

calendar : Str, Str, Str -> Try(Spec, Str)
calendar = |day_word, date_word, time_word| {
    dates = Str.split_on(date_word, "-")
    clock = Str.split_on(time_word, ":")
    ymd = match dates {
        [y, m, d] => Ok((y, m, d))
        [m, d] => Ok(("*", m, d))
        _ => Err("Write the date as year-month-day or month-day, like *-*-01 or 12-25.")
    }
    hms = match clock {
        [h, m] => Ok((h, m, "00"))
        [h, m, s] => Ok((h, m, s))
        _ => Err("Write the time as hour:minute or hour:minute:second, like 09:00.")
    }
    match ymd {
        Err(e) => Err(e)
        Ok((y, mo, d)) => match hms {
            Err(e) => Err(e)
            Ok((h, mi, s)) => {
            parts = (
                field("year", y, 1970, 9999, no_names, ".."),
                field("month", mo, 1, 12, no_names, ".."),
                field("day", d, 1, 31, no_names, ".."),
                field("hour", h, 0, 23, no_names, ".."),
                field("minute", mi, 0, 59, no_names, ".."),
                field("second", s, 0, 59, no_names, ".."),
            )
            weekday_set = field("weekday", day_word, 0, 6, { list: day_names, base: 0 }, "..")
            match (parts, weekday_set) {
                ((Ok(years), Ok(months), Ok(days), Ok(hours), Ok(minutes), Ok(seconds)), Ok(weekdays)) => Ok({
                    seconds,
                    minutes,
                    hours,
                    days,
                    months,
                    weekdays,
                    years,
                    rule: Both,
                    dom_any: d == "*",
                    dow_any: day_word == "*",
                    timer: Bool.True,
                })
                ((Err(e), _, _, _, _, _), _) => Err(e)
                ((_, Err(e), _, _, _, _), _) => Err(e)
                ((_, _, Err(e), _, _, _), _) => Err(e)
                ((_, _, _, Err(e), _, _), _) => Err(e)
                ((_, _, _, _, Err(e), _), _) => Err(e)
                ((_, _, _, _, _, Err(e)), _) => Err(e)
                (_, Err(e)) => Err(e)
            }
        }
        }
    }
}

## One field: comma-separated items, each `*`, a value, a range or either
## with a `/step`. Returns a flag for every value from 0 to `high`.
field : Str, Str, U64, U64, Names, Str -> Try(List(Bool), Str)
field = |label, text, low, high, names, dash| {
    empty = List.repeat(Bool.False, high + 1)
    List.fold(Str.split_on(text, ","), Ok(empty), |acc, item| match acc {
        Ok(set) => item_of(label, item, low, high, names, dash, set)
        Err(e) => Err(e)
    })
}

item_of : Str, Str, U64, U64, Names, Str, List(Bool) -> Try(List(Bool), Str)
item_of = |label, item, low, high, names, dash, set| {
    halves = Str.split_on(item, "/")
    base = List.first(halves) ?? ""
    step = match halves {
        [_] => Ok(1)
        [_, n] => match value(n, no_names) {
            Ok(k) if k >= 1 => Ok(k)
            _ => Err("Use a step of 1 or more after / in the ${label} field, not ${n}.")
        }
        _ => Err("Use one / per item in the ${label} field.")
    }
    span = if base == "*" {
        Ok((low, high))
    } else {
        ends = Str.split_on(base, dash)
        match ends {
            [one] => match value(one, names) {
                Ok(v) => if List.len(halves) == 2 { Ok((v, high)) } else { Ok((v, v)) }
                Err(_) => Err("Can't read ${quote(one)} in the ${label} field.")
            }
            [a, b] => match (value(a, names), value(b, names)) {
                (Ok(x), Ok(y)) => if x > y { Err("The ${label} range ${base} runs backwards.") } else { Ok((x, y)) }
                _ => Err("Can't read ${quote(base)} in the ${label} field.")
            }
            _ => Err("Can't read ${quote(base)} in the ${label} field.")
        }
    }
    match span {
        Err(e) => Err(e)
        Ok((from_value, to_value)) => match step {
            Err(e) => Err(e)
            Ok(k) => {
            if from_value < low or to_value > high {
                Err("The ${label} must be from ${low.to_str()} to ${high.to_str()}, not ${base}.")
            } else {
                Ok(mark(set, from_value, to_value, k))
            }
        }
        }
    }
}

quote : Str -> Str
quote = |text| if text == "" { "an empty item" } else { "'${text}'" }

mark : List(Bool), U64, U64, U64 -> List(Bool)
mark = |set, from_value, to_value, k| if from_value > to_value { set } else { mark(List.set(set, from_value, Bool.True) ?? set, from_value + k, to_value, k) }

## A number, or a three-letter name, in any case.
value : Str, Names -> Try(U64, [Invalid])
value = |text, names| {
    bytes = Str.to_utf8(text)
    if !List.is_empty(bytes) and List.len(bytes) <= 4 and List.all(bytes, |b| b >= 48 and b <= 57) {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    } else {
        lower = Str.from_utf8_lossy(List.map(List.take_first(bytes, 3), |c| if c >= 65 and c <= 90 { c + 32 } else { c }))
        full = List.len(bytes) == 3 or (List.len(bytes) > 3 and List.any(full_names, |n| Str.from_utf8_lossy(List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })) == n))
        match index_of(names.list, lower, 0) {
            Ok(i) if full => Ok(i + names.base)
            _ => Err(Invalid)
        }
    }
}

full_names : List(Str)
full_names = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]

index_of : List(Str), Str, U64 -> Try(U64, [Missing])
index_of = |items, wanted, i| match List.get(items, i) {
    Ok(item) => if item == wanted { Ok(i) } else { index_of(items, wanted, i + 1) }
    Err(_) => Err(Missing)
}

# --- Next runs ---

upcoming : Spec, U64, U64 -> List(U64)
upcoming = |spec, start, wanted| gather(spec, day_times(spec), (start + 1) / 86400 + 4383, start, wanted, [])

## Every run is looked for within twelve years of the first instant, not of the run before it.
gather : Spec, List(U64), U64, U64, U64, List(U64) -> List(U64)
gather = |spec, times, last, after, left, found| {
    if left == 0 {
        found
    } else {
        match next_after(spec, times, after, last) {
            Ok(t) => gather(spec, times, last, t, left - 1, List.append(found, t))
            Err(_) => found
        }
    }
}

## Every second of a day that the time fields allow, in order.
day_times : Spec -> List(U64)
day_times = |spec| List.fold(members(spec.hours), [], |acc, h| List.fold(members(spec.minutes), acc, |inner, m| List.concat(inner, List.map(members(spec.seconds), |s| h * 3600 + m * 60 + s))))

## Look ahead a day at a time, up to the given last day.
next_after : Spec, List(U64), U64, U64 -> Try(U64, [None])
next_after = |spec, times, t, last| {
    first = t + 1
    seek(spec, times, first / 86400, first % 86400, last)
}

seek : Spec, List(U64), U64, U64, U64 -> Try(U64, [None])
seek = |spec, times, day, from_second, last| {
    if day > last or day >= 2932897 {
        Err(None)
    } else if matches(spec, day) {
        match List.find_first(times, |s| s >= from_second) {
            Ok(s) => Ok(day * 86400 + s)
            Err(_) => seek(spec, times, day + 1, 0, last)
        }
    } else {
        seek(spec, times, day + 1, 0, last)
    }
}

flag : List(Bool), U64 -> Bool
flag = |set, i| List.get(set, i) ?? Bool.False

matches : Spec, U64 -> Bool
matches = |spec, day| {
    c = civil(day * 86400)
    weekday = (day + 4) % 7
    year_ok = List.is_empty(spec.years) or flag(spec.years, c.year)
    dom = flag(spec.days, c.day)
    dow = flag(spec.weekdays, weekday)
    day_ok = match spec.rule {
        Both => dom and dow
        Either => if spec.dom_any or spec.dow_any { dom and dow } else { dom or dow }
    }
    year_ok and flag(spec.months, c.month) and day_ok
}

# --- Description ---

members : List(Bool) -> List(U64)
members = |set| List.keep_if(upto(List.len(set)), |i| flag(set, i))

## Join with commas and a final "and".
listed : List(Str) -> Str
listed = |items| match items {
    [] => ""
    [one] => one
    _ => "${Str.join_with(List.drop_last(items, 1), ", ")} and ${List.last(items) ?? ""}"
}

## Runs of three or more consecutive values as a–b, using `name` for each.
runs : List(U64), (U64 -> Str) -> Str
runs = |values, name| {
    merged = List.fold(values, [], |acc, v| match List.last(acc) {
        Ok(g) if g.last + 1 == v => List.set(acc, List.len(acc) - 1, { first: g.first, last: v }) ?? acc
        _ => List.append(acc, { first: v, last: v })
    })
    groups = List.fold(merged, [], |acc, g| if g.last == g.first + 1 { List.concat(acc, [{ first: g.first, last: g.first }, { first: g.last, last: g.last }]) } else { List.append(acc, g) })
    listed(List.map(groups, |g| span_text(g, name)))
}

## One group: a single value, or first–last.
span_text : { first : U64, last : U64 }, (U64 -> Str) -> Str
span_text = |g, name| if g.first == g.last { name(g.first) } else { "${name(g.first)}–${name(g.last)}" }

describe : Spec -> Str
describe = |spec| {
    secs = members(spec.seconds)
    mins = members(spec.minutes)
    hrs = members(spec.hours)
    every_minute = List.len(mins) == 60
    every_hour = List.len(hrs) == 24
    step = List.get(mins, 1) ?? 1
    stepped = if List.len(mins) > 1 and step > 0 and (List.first(mins) ?? 1) == 0 {
        List.len(mins) * step == 60 and List.all(mins, |m| m % step == 0)
    } else {
        Bool.False
    }
    clock_part = if every_minute and every_hour {
        "every minute"
    } else if every_hour and stepped {
        "every ${step.to_str()} minutes"
    } else if List.len(mins) == 1 and every_hour {
        "at :${pad2(List.first(mins) ?? 0)} past every hour"
    } else if List.len(mins) == 1 and List.len(hrs) <= 4 {
        listed(List.map(hrs, |h| "${pad2(h)}:${pad2(List.first(mins) ?? 0)}"))
    } else if List.len(mins) == 1 {
        "at :${pad2(List.first(mins) ?? 0)} past hours ${runs(hrs, pad2)}"
    } else if every_minute {
        "every minute of hours ${runs(hrs, pad2)}"
    } else if every_hour {
        "at minutes ${runs(mins, |m| m.to_str())} past every hour"
    } else {
        "at minutes ${runs(mins, |m| m.to_str())} past hours ${runs(hrs, pad2)}"
    }
    second_part = if secs == [0] { "" } else if List.len(secs) == 60 { ", every second" } else { ", at second ${runs(secs, |s| s.to_str())}" }
    days = members(spec.days)
    dom_text = if List.len(days) == 1 { "day ${runs(days, |d| d.to_str())}" } else { "days ${runs(days, |d| d.to_str())}" }
    ranked = List.map(members(spec.weekdays), |w| (w + 6) % 7)
    sorted_ranks = List.keep_if(upto(7), |r| List.contains(ranked, r))
    dow_text = runs(sorted_ranks, |r| List.get(weekday_titles, r) ?? "")
    all_days = List.len(days) == 31
    all_weekdays = List.len(sorted_ranks) == 7
    dom_set = if either(spec) { !spec.dom_any } else { !all_days }
    dow_set = if either(spec) { !spec.dow_any } else { !all_weekdays }
    day_part = if dom_set and dow_set {
        if either(spec) { "on ${dom_text} or on ${dow_text}" } else { "on ${dom_text} when it falls on ${dow_text}" }
    } else if dow_set {
        dow_text
    } else if dom_set {
        "on ${dom_text}"
    } else {
        "every day"
    }
    month_list = members(spec.months)
    month_part = if List.len(month_list) == 12 { if dom_set and !dow_set { " of every month" } else { "" } } else { " in ${runs(month_list, |m| List.get(month_titles, m - 1) ?? "")}" }
    year_list = members(spec.years)
    year_part = if List.is_empty(spec.years) or List.len(year_list) == 8030 { "" } else { " in ${runs(year_list, |y| y.to_str())}" }
    when = if day_part == "every day" and month_part == "" and every_hour { "" } else { " ${day_part}" }
    "${clock_part}${second_part}${when}${month_part}${year_part}"
}

weekday_titles : List(Str)
weekday_titles = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]

month_titles : List(Str)
month_titles = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

# --- Calendar ---

## Civil date from Unix seconds (Howard Hinnant's days-to-civil algorithm).
civil : U64 -> { year : U64, month : U64, day : U64 }
civil = |seconds| {
    z = seconds / 86400 + 719468
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    y = yoe + era * 400
    { year: if m <= 2 { y + 1 } else { y }, month: m, day: d }
}

## Days since 1970-01-01 for a civil date in 1970 or later.
days_from : U64, U64, U64 -> U64
days_from = |year, month, day| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + day - 1
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    era * 146097 + doe - 719468
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

short_days : List(Str)
short_days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]

## Like Mon 2026-12-14 09:00, with seconds for systemd timers.
stamp : U64, Bool -> Str
stamp = |seconds, with_seconds| {
    c = civil(seconds)
    s = seconds % 86400
    name = List.get(short_days, (seconds / 86400 + 4) % 7) ?? ""
    tail = if with_seconds { ":${pad2(s % 60)}" } else { "" }
    "${name} ${c.year.to_str()}-${pad2(c.month)}-${pad2(c.day)} ${pad2(s / 3600)}:${pad2(s % 3600 / 60)}${tail}"
}

at : List(U8), U64 -> U8
at = |bytes, i| List.get(bytes, i) ?? 0

number : List(U8) -> Try(U64, [Invalid])
number = |bytes| if !List.is_empty(bytes) and List.len(bytes) <= 12 and List.all(bytes, |b| b >= 48 and b <= 57) { Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())) } else { Err(Invalid) }

## Unix seconds from 2026-12-11 or 2026-12-11T10:00[:00][Z].
moment : Str -> Try(U64, [Invalid])
moment = |text| {
    bytes = Str.to_utf8(text)
    no_zone = if (List.last(bytes) ?? 0) == 90 { List.drop_last(bytes, 1) } else { bytes }
    day_part = List.take_first(no_zone, 10)
    clock_part = List.drop_first(no_zone, 11)
    has_clock = List.len(no_zone) > 10
    if List.len(day_part) != 10 or at(day_part, 4) != 45 or at(day_part, 7) != 45 or (has_clock and at(no_zone, 10) != 84 and at(no_zone, 10) != 32) {
        Err(Invalid)
    } else {
        match (number(List.take_first(day_part, 4)), number(List.sublist(day_part, { start: 5, len: 2 })), number(List.sublist(day_part, { start: 8, len: 2 }))) {
            (Ok(year), Ok(month), Ok(day)) if year >= 1970 and month >= 1 and month <= 12 and day >= 1 and day <= month_days(year, month) => {
                match clock_of(clock_part, has_clock) {
                    Ok(extra) => Ok(days_from(year, month, day) * 86400 + extra)
                    Err(_) => Err(Invalid)
                }
            }
            _ => Err(Invalid)
        }
    }
}

clock_of : List(U8), Bool -> Try(U64, [Invalid])
clock_of = |bytes, has_clock| {
    if !has_clock {
        Ok(0)
    } else if (List.len(bytes) == 5 or List.len(bytes) == 8) and at(bytes, 2) == 58 and (List.len(bytes) == 5 or at(bytes, 5) == 58) {
        seconds_part = if List.len(bytes) == 8 { number(List.sublist(bytes, { start: 6, len: 2 })) } else { Ok(0) }
        match (number(List.take_first(bytes, 2)), number(List.sublist(bytes, { start: 3, len: 2 })), seconds_part) {
            (Ok(h), Ok(m), Ok(s)) if h < 24 and m < 60 and s < 60 => Ok(h * 3600 + m * 60 + s)
            _ => Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
}

month_days : U64, U64 -> U64
month_days = |year, month| {
    leap = (year % 4 == 0 and year % 100 != 0) or year % 400 == 0
    if month == 2 {
        if leap { 29 } else { 28 }
    } else if month == 4 or month == 6 or month == 9 or month == 11 {
        30
    } else {
        31
    }
}

# --- Snapshots ---

snapshot : Model -> Str
snapshot = |model| {
    from_line = match model.from {
        At(seconds) => "from ${seconds.to_str()}"
        Unset => "from unset"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    Str.join_with(["cron-explain 1", from_line, "expr ${model.expr}", ok_line, "message ${model.message}"], "\n")
}

restore : Str -> Model
restore = |text| {
    rebuilt = match Str.split_on(text, "\n") {
        ["cron-explain 1", from_line, expr_line, ok_line, message_line] => {
            from_value = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(from_line), 5))
            clocked = if from_line == "from unset" {
                Ok(Unset)
            } else {
                match number(Str.to_utf8(from_value)) {
                    Ok(seconds) if Str.starts_with(from_line, "from ") and seconds < 253402300800 => Ok(At(seconds))
                    _ => Err(Invalid)
                }
            }
            expr = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(expr_line), 5))
            fits = Str.starts_with(expr_line, "expr ") and Str.starts_with(message_line, "message ") and (ok_line == "ok 1" or ok_line == "ok 0")
            match clocked {
                Ok(from) if fits => {
                    shown = if expr == "" { Ok([]) } else {
                        match explain(expr, from) {
                            Ok(result) => Ok(result.lines)
                            Err(_) => Err(Invalid)
                        }
                    }
                    match shown {
                        Ok(rows) => Ok({ expr, from, lines: rows, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)) })
                        Err(_) => Err(Invalid)
                    }
                }
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text => state
        _ => init(0)
    }
}

fixture = update(update(init(0), 1, "from 2026-12-11T10:00"), 1, "cron 0 9 * * 1-5")

# The issue's worked example: 09:00 Monday–Friday, next after Fri 10:00 is Monday.
expect lines(fixture) == [
    "Reads: 09:00 Monday–Friday",
    "Cron fields: 0 9 * * 1-5",
    "Next runs after Fri 2026-12-11 10:00 UTC:",
    "Mon 2026-12-14 09:00",
    "Tue 2026-12-15 09:00",
    "Wed 2026-12-16 09:00",
    "Thu 2026-12-17 09:00",
    "Fri 2026-12-18 09:00",
]
expect lines(update(init(0), 1, "example")) == lines(fixture)
expect fixture.message == "Times are UTC here; cron uses the machine's time zone."

reads : Str -> Str
reads = |command| List.first(lines(update(fixture, 1, command))) ?? ""

expect reads("cron * * * * *") == "Reads: every minute"
expect reads("cron */15 * * * *") == "Reads: every 15 minutes"
expect reads("cron 5 * * * *") == "Reads: at :05 past every hour"
expect reads("cron 0 9,12,15 * * *") == "Reads: 09:00, 12:00 and 15:00 every day"
expect reads("cron 30 2 1 * *") == "Reads: 02:30 on day 1 of every month"
expect reads("cron 0 0 * * 0") == "Reads: 00:00 Sunday"
expect reads("cron 0 0 * * 7") == "Reads: 00:00 Sunday"
expect reads("cron 0 9 * * MON,wed,Fri") == "Reads: 09:00 Monday, Wednesday and Friday"
expect reads("cron 0 10 * * sat,sun") == "Reads: 10:00 Saturday and Sunday"
expect reads("cron 0 0 1 jan-mar *") == "Reads: 00:00 on day 1 in January–March"
expect reads("cron 0 8-18 * * 1-5") == "Reads: at :00 past hours 08–18 Monday–Friday"
expect reads("cron @weekly") == "Reads: 00:00 Sunday"
expect reads("timer Mon..Fri *-*-* 09:00") == "Reads: 09:00 Monday–Friday"
expect reads("timer daily") == "Reads: 00:00 every day"
expect reads("timer Fri *-*-13 00:00") == "Reads: 00:00 on day 13 when it falls on Friday"

# Day of month and day of week together: cron's either-or rule.
expect {
    either_rule = update(fixture, 1, "cron 0 0 13 * 5")
    lines(either_rule) == ["Reads: 00:00 on day 13 or on Friday", "Cron fields: 0 0 13 * 5", "Next runs after Fri 2026-12-11 10:00 UTC:", "Sun 2026-12-13 00:00", "Fri 2026-12-18 00:00", "Fri 2026-12-25 00:00", "Fri 2027-01-01 00:00", "Fri 2027-01-08 00:00"]
    and either_rule.message == "Both day of month and day of week are set, so cron runs on a day when either one matches, not only when both do."
}

# systemd needs both: the next Friday the 13th after 2026-12-11 is in August 2027.
expect List.get(lines(update(fixture, 1, "timer Fri *-*-13 00:00")), 3) == Ok("Fri 2027-08-13 00:00:00")
expect List.get(lines(update(fixture, 1, "cron 0 0 29 2 *")), 3) == Ok("Tue 2028-02-29 00:00")
expect List.get(lines(update(fixture, 1, "cron 0 0 31 2 *")), 3) == Ok("none in the next 12 years")

# Errors name the field and keep the previous view.
expect update(fixture, 1, "cron 61 * * * *").message == "The minute must be from 0 to 59, not 61."
expect update(fixture, 1, "cron * * * * 1-x").message == "Can't read '1-x' in the day of week field."
expect update(fixture, 1, "cron 5-1 * * * *").message == "The minute range 5-1 runs backwards."
expect update(fixture, 1, "cron */0 * * * *").message == "Use a step of 1 or more after / in the minute field, not 0."
expect update(fixture, 1, "cron 0 9 * *").message == "Cron needs five fields: minute, hour, day of month, month and day of week, like cron 0 9 * * 1-5. This has 4."
expect update(fixture, 1, "cron @reboot").message == "@reboot runs once when the machine starts, so it has no next run time."
expect List.all(["cron", "cron 0 24 * * *", "cron 0 0 0 * *", "cron 0 0 * 13 *", "cron 0 0 * * 8", "cron ,", "timer", "timer Mon *-*-* 25:00", "from 2026-02-30", "from", "nonsense"], |command| {
    after = update(fixture, 1, command)
    !after.ok and lines(after) == lines(fixture) and after.expr == fixture.expr
})

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect restore(snapshot(update(fixture, 1, "cron 99 * * * *"))) == update(fixture, 1, "cron 99 * * * *")
expect restore(snapshot(update(init(0), 1, "cron 0 9 * * 1-5"))) == update(init(0), 1, "cron 0 9 * * 1-5")
expect restore("cron-explain 1\nfrom unset\nexpr cron 1\nok 1\nmessage x") == init(0)
