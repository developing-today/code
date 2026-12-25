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
    challenge_round : U64,
    challenge_score : U64,
    challenge_attempts : U64,
    challenge_round_attempts : U64,
    challenge_done : Bool,
    message : Str,
    ok : Bool,
}

DateResult : { ok : Bool, value : Recurrence.Date }
NumberResult : { ok : Bool, value : U64 }
ShiftResult : { ok : Bool, value : Recurrence.Date }

title = "Seed Germination Planner"
app_id = "seed-germination-planner"
help = "plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY AGE. Example: plan 2026-04-15 8 7 65 50 85 2. Or type challenge for a 3-round goal loop, then hint and next."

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
    challenge_round: 0,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_round_attempts: 0,
    challenge_done: Bool.False,
    message: "Use help, try the worked example, or type challenge.",
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

view : Model -> Str
view = |model| layout(model, 80, 24)

button_row = "[Challenge] [Hint] [Next] [Help] [Reset]"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    rendered = Panel.render(panel(model), [
        { id: "challenge", action: "challenge", label: "Start challenge" },
        { id: "hint", action: "hint", label: "Get a hint" },
        { id: "next", action: "next", label: "Bank round / next" },
        { id: "example", action: "example", label: "Try worked example" },
        { id: "help", action: "help", label: "How to use" },
        { id: "reset", action: "reset", label: "Clear plan" },
    ])
    "${rendered}\n${button_row}"
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${button_row}"

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| {
    base = if !model.planned {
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
    List.concat(base, challenge_lines(model))
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_round == 0 {
        []
    } else if model.challenge_done {
        verdict = if model.challenge_score >= 200 { "You win! Type challenge to play again, or reset." } else { "You lose this time. Type challenge to retry." }
        [
            "Challenge complete: score ${model.challenge_score.to_str()} pts, grade ${grade_text(model.challenge_score)}",
            verdict,
        ]
    } else {
        status = if !model.planned {
            "Status: enter a plan to chase the goal; hint helps."
        } else if target_met(model) {
            "Status: target met! Type next to bank ${bank_points(model).to_str()} pts."
        } else if model.viability_percent < 60 {
            "Danger: viability under 60% wastes seed; raise it or sow more."
        } else {
            "Warning: target not met yet (${expected_seedlings(model).to_str()} seedlings). Try hint."
        }
        [
            "Challenge round ${model.challenge_round.to_str()}/3: score ${model.challenge_score.to_str()} pts, attempts ${model.challenge_attempts.to_str()}",
            "Goal: ${goal_text(model.challenge_round)}",
            status,
        ]
    }
}

goal_text : U64 -> Str
goal_text = |round_num| match round_num {
    1 => "40+ seedlings, 80%+ viability, 6+ weeks indoors"
    2 => "90+ seedlings, 90%+ viability, germ. 7d-, maturity 70d-"
    _ => "180+ seedlings, 95%+ viability, 10+ wks, maturity 60d-, age 1-"
}

hint_text : U64 -> Str
hint_text = |round_num| match round_num {
    1 => "Hint: example wins: plan 2026-04-15 8 7 65 50 85 2, then next."
    2 => "Hint: sow more fresh seed: plan 2026-04-15 8 7 65 100 90 2, then next."
    _ => "Hint: go big and fresh: plan 2026-04-15 10 7 60 200 95 1, then next."
}

base_points : U64 -> U64
base_points = |round_num| match round_num {
    1 => 100
    2 => 150
    _ => 200
}

bank_points : Model -> U64
bank_points = |model| {
    extra = if model.challenge_round_attempts > 1 { model.challenge_round_attempts - 1 } else { 0 }
    penalty = extra * 10
    base = base_points(model.challenge_round)
    if penalty + 25 >= base { 25 } else { base - penalty }
}

grade_text : U64 -> Str
grade_text = |score| {
    if score >= 400 { "S" }
    else if score >= 300 { "A" }
    else if score >= 200 { "B" }
    else { "C" }
}

target_met : Model -> Bool
target_met = |model| {
    if !model.planned or model.challenge_round == 0 or model.challenge_done {
        Bool.False
    } else if model.challenge_round == 1 {
        expected_seedlings(model) >= 40 and model.viability_percent >= 80 and model.indoor_weeks >= 6
    } else if model.challenge_round == 2 {
        expected_seedlings(model) >= 90 and model.viability_percent >= 90 and model.germination_days <= 7 and model.maturity_days <= 70
    } else {
        expected_seedlings(model) >= 180 and model.viability_percent >= 95 and model.indoor_weeks >= 10 and model.maturity_days <= 60 and model.age_years <= 1
    }
}

update : Model, U64, Str -> Model
update = |model, _process_id, raw| match Commands.read(raw, 160) {
    Multiline => Commands.fail(model, Commands.multiline_message)
    TooLong => Commands.fail(model, "Use at most 160 UTF-8 bytes.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["plan", "2026-04-15", "8", "7", "65", "50", "85", "2"])

start_challenge : Model -> Model
start_challenge = |model| {
    ..model,
    challenge_round: 1,
    challenge_score: 0,
    challenge_attempts: 0,
    challenge_round_attempts: 0,
    challenge_done: Bool.False,
    ok: Bool.True,
    message: "Challenge round 1/3: ${goal_text(1)}. Enter a plan, or type hint.",
}

show_hint : Model -> Model
show_hint = |model| {
    if model.challenge_round == 0 {
        { ..model, ok: Bool.True, message: "Hint: type challenge to start, or example for a worked plan." }
    } else if model.challenge_done {
        { ..model, ok: Bool.True, message: "Hint: type challenge to play again for a better grade." }
    } else {
        { ..model, ok: Bool.True, message: hint_text(model.challenge_round) }
    }
}

next_round : Model -> Model
next_round = |model| {
    if model.challenge_round == 0 {
        Commands.fail(model, "No challenge yet. Type challenge to start round 1.")
    } else if model.challenge_done {
        { ..model, ok: Bool.True, message: "Challenge complete: grade ${grade_text(model.challenge_score)}. Type challenge to retry." }
    } else if !target_met(model) {
        penalized = if model.challenge_score >= 10 { model.challenge_score - 10 } else { 0 }
        {
            ..model,
            challenge_score: penalized,
            ok: Bool.False,
            message: "Warning: goal not met, -10 pts. Goal: ${goal_text(model.challenge_round)}. Try hint.",
        }
    } else {
        banked = model.challenge_score + bank_points(model)
        if model.challenge_round >= 3 {
            verdict = if banked >= 200 { "You win!" } else { "You lose this time." }
            {
                ..model,
                challenge_score: banked,
                challenge_round_attempts: 0,
                challenge_done: Bool.True,
                ok: Bool.True,
                message: "${verdict} Final score ${banked.to_str()} pts, grade ${grade_text(banked)}.",
            }
        } else {
            upcoming = model.challenge_round + 1
            {
                ..model,
                challenge_round: upcoming,
                challenge_score: banked,
                challenge_round_attempts: 0,
                ok: Bool.True,
                message: "Round banked! Score ${banked.to_str()} pts. Round ${upcoming.to_str()}/3: ${goal_text(upcoming)}",
            }
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) == "challenge" and List.len(words) == 1 {
        start_challenge(model)
    } else if Commands.arg(words, 0) == "hint" and List.len(words) == 1 {
        show_hint(model)
    } else if Commands.arg(words, 0) == "next" and List.len(words) == 1 {
        next_round(model)
    } else if Commands.arg(words, 0) != "plan" or List.len(words) != 8 {
        Commands.fail(model, help)
    } else {
        frost = parse_date(Commands.arg(words, 1))
        weeks = parse_number(Commands.arg(words, 2))
        germination = parse_number(Commands.arg(words, 3))
        maturity = parse_number(Commands.arg(words, 4))
        seeds = parse_number(Commands.arg(words, 5))
        viability = parse_number(Commands.arg(words, 6))
        age = parse_number(Commands.arg(words, 7))
        if !frost.ok or !weeks.ok or !germination.ok or !maturity.ok or !seeds.ok or !viability.ok or !age.ok {
            Commands.fail(model, "Use a valid YYYY-MM-DD date and whole-number packet values.")
        } else if weeks.value > 52 or germination.value > 180 or maturity.value > 365 or seeds.value == 0 or seeds.value > 100000 or viability.value > 100 or age.value > 50 {
            Commands.fail(model, "Weeks 0–52, germination days 0–180, maturity days 0–365, seeds 1–100000, viability 0–100%, age 0–50 years.")
        } else {
            sow = subtract_days(frost.value, weeks.value * 7)
            germ_date = add_days(sow.value, germination.value)
            maturity_date = add_days(frost.value, maturity.value)
            if !sow.ok or !germ_date.ok or !maturity_date.ok {
                Commands.fail(model, "The schedule falls outside the supported calendar range.")
            } else {
                in_challenge = model.challenge_round > 0 and !model.challenge_done
                candidate = {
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
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_attempts: if in_challenge { model.challenge_attempts + 1 } else { model.challenge_attempts },
                    challenge_round_attempts: if in_challenge { model.challenge_round_attempts + 1 } else { model.challenge_round_attempts },
                    challenge_done: model.challenge_done,
                    message: "Current viability is the packet's estimated germination rate at its recorded age.",
                    ok: Bool.True,
                }
                if in_challenge and target_met(candidate) {
                    { ..candidate, message: "Target met! Type next to bank ${bank_points(candidate).to_str()} pts." }
                } else if in_challenge and viability.value < 60 {
                    { ..candidate, message: "Danger: low viability. Goal: ${goal_text(model.challenge_round)}. Try hint." }
                } else if in_challenge {
                    { ..candidate, message: "Warning: goal not met yet. Goal: ${goal_text(model.challenge_round)}. Try hint." }
                } else {
                    candidate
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

challenge_suffix : Model -> Str
challenge_suffix = |model| {
    done_text = if model.challenge_done { "1" } else { "0" }
    "challenge ${model.challenge_round.to_str()} ${model.challenge_score.to_str()} ${model.challenge_attempts.to_str()} ${model.challenge_round_attempts.to_str()} ${done_text}"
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
snapshot_body = |model| {
    if model.challenge_round == 0 {
        if !model.planned { "" } else {
            "plan ${format_date(model.last_frost)} ${model.indoor_weeks.to_str()} ${model.germination_days.to_str()} ${model.maturity_days.to_str()} ${model.seed_count.to_str()} ${model.viability_percent.to_str()} ${model.age_years.to_str()}"
        }
    } else if !model.planned {
        challenge_suffix(model)
    } else {
        "plan ${format_date(model.last_frost)} ${model.indoor_weeks.to_str()} ${model.germination_days.to_str()} ${model.maturity_days.to_str()} ${model.seed_count.to_str()} ${model.viability_percent.to_str()} ${model.age_years.to_str()} ${challenge_suffix(model)}"
    }
}

with_challenge_fields : Model, List(Str), U64 -> Model
with_challenge_fields = |base, words, offset| {
    round_num = parse_number(Commands.arg(words, offset + 1))
    score = parse_number(Commands.arg(words, offset + 2))
    attempts = parse_number(Commands.arg(words, offset + 3))
    round_attempts = parse_number(Commands.arg(words, offset + 4))
    done = parse_number(Commands.arg(words, offset + 5))
    if round_num.ok and score.ok and attempts.ok and round_attempts.ok and done.ok and round_num.value >= 1 and round_num.value <= 3 and score.value <= 450 and done.value <= 1 {
        {
            ..base,
            challenge_round: round_num.value,
            challenge_score: score.value,
            challenge_attempts: attempts.value,
            challenge_round_attempts: round_attempts.value,
            challenge_done: done.value == 1,
            message: "Plan restored.",
            ok: Bool.True,
        }
    } else {
        init(0)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(text, " ")
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "plan ") and List.len(words) == 8 {
        restored = update(init(0), 1, text)
        if restored.ok and snapshot_body(restored) == text { { ..restored, message: "Plan restored." } } else { init(0) }
    } else if Str.starts_with(text, "plan ") and List.len(words) == 14 and Commands.arg(words, 8) == "challenge" {
        plan_text = "plan ${Commands.arg(words, 1)} ${Commands.arg(words, 2)} ${Commands.arg(words, 3)} ${Commands.arg(words, 4)} ${Commands.arg(words, 5)} ${Commands.arg(words, 6)} ${Commands.arg(words, 7)}"
        planned_model = update(init(0), 1, plan_text)
        restored = with_challenge_fields(planned_model, words, 8)
        if planned_model.ok and snapshot_body(restored) == text { restored } else { init(0) }
    } else if Str.starts_with(text, "challenge ") and List.len(words) == 6 {
        restored = with_challenge_fields(init(0), words, 0)
        if snapshot_body(restored) == text { restored } else { init(0) }
    } else {
        init(0)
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

## Challenge loop: start, hint, known-good escalating sequence, grade, restore.
challenge_start = update(init(0), 1, "challenge")
expect challenge_start.challenge_round == 1
expect Str.contains(stdio_view(challenge_start), "Challenge round 1/3: score 0 pts")
expect Str.contains(view(challenge_start), "[Challenge] [Hint] [Next] [Help] [Reset]")
expect Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
expect Str.contains(update(challenge_start, 1, "hint").message, "plan 2026-04-15 8 7 65 50 85 2")
expect !update(challenge_start, 1, "next").ok
round1_plan = update(challenge_start, 1, "plan 2026-04-15 8 7 65 50 85 2")
expect target_met(round1_plan)
expect Str.contains(round1_plan.message, "Target met!")
round2 = update(round1_plan, 1, "next")
expect round2.challenge_round == 2
expect round2.challenge_score == 100
round2_plan = update(round2, 1, "plan 2026-04-15 8 7 65 100 90 2")
expect target_met(round2_plan)
round3 = update(round2_plan, 1, "next")
expect round3.challenge_round == 3
expect round3.challenge_score == 250
round3_plan = update(round3, 1, "plan 2026-04-15 10 7 60 200 95 1")
expect target_met(round3_plan)
challenge_won = update(round3_plan, 1, "next")
expect challenge_won.challenge_done
expect challenge_won.challenge_score == 450
expect grade_text(challenge_won.challenge_score) == "S"
expect Str.contains(stdio_view(challenge_won), "Challenge complete: score 450 pts, grade S")
expect Str.contains(challenge_won.message, "You win!")
expect snapshot_body(restore_body(snapshot_body(round2_plan))) == snapshot_body(round2_plan)
expect restore_body(snapshot_body(round2_plan)).challenge_score == 100
expect snapshot_body(restore_body(snapshot_body(challenge_start))) == snapshot_body(challenge_start)
expect snapshot_body(restore_body("plan 2026-04-15 8 7 65 50 85 2")) == "plan 2026-04-15 8 7 65 50 85 2"
expect lines(restore_body("plan 2026-04-15 8 7 65 50 85 2")) == lines(fixture)
weak_plan = update(challenge_start, 1, "plan 2026-04-15 2 7 65 10 40 5")
expect !target_met(weak_plan)
expect Str.contains(weak_plan.message, "Danger:")
expect Str.contains(stdio_view(weak_plan), "Danger:")
