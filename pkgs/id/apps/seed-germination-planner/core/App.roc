import cal.Recurrence
import kit.Commands
import kit.Panel

App := {}. {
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
        update: |model, line| update(model, 1, line),
        view: stdio_view,
    }
}

Model : {
    planned : Bool,
    last_frost : Recurrence.Date,
    sow_date : Recurrence.Date,
    germination_date : Recurrence.Date,
    maturity_date : Recurrence.Date,
    indoor_weeks : U64,
    germination_days : U64,
    maturity_days : U64,
    seed_count : U64,
    age_years : U64,
    viability_percent : U64,
    message : Str,
    ok : Bool,
}

DateResult : { ok : Bool, value : Recurrence.Date }
NumberResult : { ok : Bool, value : U64 }
ShiftResult : { ok : Bool, value : Recurrence.Date }

title = "Seed Germination Planner"
app_id = "seed-germination-planner"
help = "plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE. Example: plan 2026-04-15 8 7 65 50 85 2"

init : U64 -> Model
init = |_seed| {
    planned: Bool.False,
    last_frost: { year: 0, month: 0, day: 0 },
    sow_date: { year: 0, month: 0, day: 0 },
    germination_date: { year: 0, month: 0, day: 0 },
    maturity_date: { year: 0, month: 0, day: 0 },
    indoor_weeks: 0,
    germination_days: 0,
    maturity_days: 0,
    seed_count: 0,
    age_years: 0,
    viability_percent: 0,
    message: "Use help or try the worked example.",
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.render(panel(model), [
    { id: "example", action: "example", label: "Try worked example" },
    { id: "help", action: "help", label: "How to use" },
    { id: "reset", action: "reset", label: "Clear plan" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| if !model.planned {
    []
} else {
    [
        "Last frost: ${format_date(model.last_frost)}",
        "Indoor sow date: ${format_date(model.sow_date)} (${model.indoor_weeks.to_str()} weeks before last frost)",
        "Expected germination: ${format_date(model.germination_date)} (${model.germination_days.to_str()} days after sowing)",
        "Approximate maturity: ${format_date(model.maturity_date)} (${model.maturity_days.to_str()} days after last frost)",
        "Expected seedlings: ${expected_seedlings(model).to_str()} of ${model.seed_count.to_str()}",
        "Packet age: ${model.age_years.to_str()} years; current viability: ${model.viability_percent.to_str()}%",
    ]
}

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

update : Model, U64, Str -> Model
update = |model, _process_id, raw| match Commands.read(raw, 160) {
    Multiline => reject(model, Commands.multiline_message)
    TooLong => reject(model, "Use at most 160 UTF-8 bytes.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["plan", "2026-04-15", "8", "7", "65", "50", "85", "2"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) != "plan" or List.len(words) != 8 {
        reject(model, help)
    } else {
        frost = parse_date(Commands.arg(words, 1))
        weeks = parse_number(Commands.arg(words, 2))
        germination = parse_number(Commands.arg(words, 3))
        maturity = parse_number(Commands.arg(words, 4))
        seeds = parse_number(Commands.arg(words, 5))
        viability = parse_number(Commands.arg(words, 6))
        age = parse_number(Commands.arg(words, 7))
        if !frost.ok or !weeks.ok or !germination.ok or !maturity.ok or !seeds.ok or !viability.ok or !age.ok {
            reject(model, "Use a valid YYYY-MM-DD date and whole-number packet values.")
        } else if weeks.value > 52 or germination.value > 180 or maturity.value > 365 or seeds.value == 0 or seeds.value > 100000 or viability.value > 100 or age.value > 50 {
            reject(model, "Weeks 0–52, germination days 0–180, maturity days 0–365, seeds 1–100000, viability 0–100%, age 0–50 years.")
        } else {
            sow = subtract_days(frost.value, weeks.value * 7)
            germ_date = add_days(sow.value, germination.value)
            maturity_date = add_days(frost.value, maturity.value)
            if !sow.ok or !germ_date.ok or !maturity_date.ok {
                reject(model, "The schedule falls outside the supported calendar range.")
            } else {
                {
                    planned: Bool.True,
                    last_frost: frost.value,
                    sow_date: sow.value,
                    germination_date: germ_date.value,
                    maturity_date: maturity_date.value,
                    indoor_weeks: weeks.value,
                    germination_days: germination.value,
                    maturity_days: maturity.value,
                    seed_count: seeds.value,
                    age_years: age.value,
                    viability_percent: viability.value,
                    message: "Current viability is the packet's estimated germination rate at its recorded age.",
                    ok: Bool.True,
                }
            }
        }
    }
}

expected_seedlings : Model -> U64
expected_seedlings = |model| (model.seed_count * model.viability_percent + 50) / 100

parse_number : Str -> NumberResult
parse_number = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) { { ok: Bool.False, value: 0 } } else { parse_digits(bytes, 0, 0) }
}

parse_digits : List(U8), U64, U64 -> NumberResult
parse_digits = |bytes, index, value| {
    if index == List.len(bytes) {
        { ok: Bool.True, value }
    } else {
        byte = List.get(bytes, index) ?? 0
        if byte < 48 or byte > 57 {
            { ok: Bool.False, value: 0 }
        } else {
            next_value = value * 10 + (byte.to_u64() - 48)
            if next_value > 100000 { { ok: Bool.False, value: 0 } }
            else { parse_digits(bytes, index + 1, next_value) }
        }
    }
}

parse_date : Str -> DateResult
parse_date = |text| {
    parts = Str.split_on(text, "-")
    if List.len(Str.to_utf8(text)) != 10 or List.len(parts) != 3 or List.len(Str.to_utf8(Commands.arg(parts, 0))) != 4 or List.len(Str.to_utf8(Commands.arg(parts, 1))) != 2 or List.len(Str.to_utf8(Commands.arg(parts, 2))) != 2 {
        { ok: Bool.False, value: { year: 0, month: 0, day: 0 } }
    } else {
        year = parse_number(Commands.arg(parts, 0))
        month = parse_number(Commands.arg(parts, 1))
        day = parse_number(Commands.arg(parts, 2))
        date = { year: year.value, month: month.value, day: day.value }
        { ok: year.ok and month.ok and day.ok and Recurrence.is_valid_date(date), value: date }
    }
}

leap_year : U64 -> Bool
leap_year = |year| year % 400 == 0 or (year % 4 == 0 and year % 100 != 0)

month_days : U64, U64 -> U64
month_days = |year, month| match month {
    2 => if leap_year(year) { 29 } else { 28 }
    4 | 6 | 9 | 11 => 30
    _ => 31
}

previous_day : Recurrence.Date -> ShiftResult
previous_day = |date| {
    if date.day > 1 {
        { ok: Bool.True, value: { ..date, day: date.day - 1 } }
    } else if date.month > 1 {
        month = date.month - 1
        { ok: Bool.True, value: { year: date.year, month, day: month_days(date.year, month) } }
    } else if date.year > 1 {
        { ok: Bool.True, value: { year: date.year - 1, month: 12, day: 31 } }
    } else {
        { ok: Bool.False, value: date }
    }
}

next_day : Recurrence.Date -> ShiftResult
next_day = |date| {
    if date.day < month_days(date.year, date.month) {
        { ok: Bool.True, value: { ..date, day: date.day + 1 } }
    } else if date.month < 12 {
        { ok: Bool.True, value: { year: date.year, month: date.month + 1, day: 1 } }
    } else if date.year < 9999 {
        { ok: Bool.True, value: { year: date.year + 1, month: 1, day: 1 } }
    } else {
        { ok: Bool.False, value: date }
    }
}

subtract_days : Recurrence.Date, U64 -> ShiftResult
subtract_days = |date, days| {
    if days == 0 {
        { ok: Bool.True, value: date }
    } else {
        previous = previous_day(date)
        if previous.ok { subtract_days(previous.value, days - 1) } else { previous }
    }
}

add_days : Recurrence.Date, U64 -> ShiftResult
add_days = |date, days| {
    if days == 0 {
        { ok: Bool.True, value: date }
    } else {
        next = next_day(date)
        if next.ok { add_days(next.value, days - 1) } else { next }
    }
}

format_date : Recurrence.Date -> Str
format_date = |date| "${four_digits(date.year)}-${two_digits(date.month)}-${two_digits(date.day)}"

four_digits : U64 -> Str
four_digits = |value| {
    if value < 10 { "000${value.to_str()}" }
    else if value < 100 { "00${value.to_str()}" }
    else if value < 1000 { "0${value.to_str()}" }
    else { value.to_str() }
}

two_digits : U64 -> Str
two_digits = |value| if value < 10 { "0${value.to_str()}" } else { value.to_str() }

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
snapshot_body = |model| if !model.planned { "" } else {
    "plan ${format_date(model.last_frost)} ${model.indoor_weeks.to_str()} ${model.germination_days.to_str()} ${model.maturity_days.to_str()} ${model.seed_count.to_str()} ${model.viability_percent.to_str()} ${model.age_years.to_str()}"
}

restore_body : Str -> Model
restore_body = |text| {
    if text == "" or !Str.starts_with(text, "plan ") {
        init(0)
    } else {
        restored = update(init(0), 1, text)
        if restored.ok and snapshot_body(restored) == text { { ..restored, message: "Plan restored." } } else { init(0) }
    }
}

## Golden fixture: 8 weeks before last frost is Feb 18; rounded yield is 43.
expect lines(update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2")) == [
    "Last frost: 2026-04-15",
    "Indoor sow date: 2026-02-18 (8 weeks before last frost)",
    "Expected germination: 2026-02-25 (7 days after sowing)",
    "Approximate maturity: 2026-06-19 (65 days after last frost)",
    "Expected seedlings: 43 of 50",
    "Packet age: 2 years; current viability: 85%",
]
expect lines(example(init(0))) == lines(update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2"))
fixture = update(init(0), 1, "plan 2026-04-15 8 7 65 50 85 2")
expect expected_seedlings(fixture) == 43
expect Str.contains(stdio_view(fixture), "Expected seedlings: 43 of 50")
expect Str.contains(view(fixture), "Seed Germination Planner")
expect snapshot_body(restore_body(snapshot_body(fixture))) == snapshot_body(fixture)
expect lines(restore_body(snapshot_body(fixture))) == lines(fixture)

## Boundary and calendar oracles: zero offsets, leap-day crossing and malformed fields.
expect format_date(next_day({ year: 2028, month: 2, day: 28 }).value) == "2028-02-29"
expect !next_day({ year: 9999, month: 12, day: 31 }).ok
expect lines(update(init(0), 1, "plan 2028-03-01 1 0 0 1 0 0")) == [
    "Last frost: 2028-03-01",
    "Indoor sow date: 2028-02-23 (1 weeks before last frost)",
    "Expected germination: 2028-02-23 (0 days after sowing)",
    "Approximate maturity: 2028-03-01 (0 days after last frost)",
    "Expected seedlings: 0 of 1",
    "Packet age: 0 years; current viability: 0%",
]
expect !update(init(0), 1, "").ok
expect !update(init(0), 1, "plan 2026-02-29 8 7 65 50 85 2").ok
expect !update(init(0), 1, "plan 2026-04-15 8 7 65 50 eighty-five 2").ok
expect !update(init(0), 1, "plan 2026-04-15 53 7 65 50 85 2").ok
expect !update(init(0), 1, "plan 2026-04-15 8 7 65 50 101 2").ok
expect snapshot_body(update(fixture, 1, "plan 2026-02-29 8 7 65 50 85 2")) == snapshot_body(fixture)
expect snapshot_body(update(fixture, 1, "reset")) == ""
