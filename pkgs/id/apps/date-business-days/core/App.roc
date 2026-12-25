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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| ensure_footer(model, Panel.with_help(panel(model), "Try example or challenge"))

stdio_view : Model -> Str
stdio_view = |model| ensure_footer(model, Panel.text(panel(model)))

records : Model -> Str
records = |model| ensure_footer(model, Panel.records(panel(model)))

## The button row (and the challenge score/goal while a game is active)
## ride in the panel lines; if a host surface trims those lines, append
## them so every surface still shows them.
ensure_footer : Model, Str -> Str
ensure_footer = |model, text| {
    if Str.contains(text, buttons) and (!model.ch_active or Str.contains(text, "Challenge Score:")) {
        text
    } else if model.ch_active {
        "${text}\n${Str.join_with(challenge_lines(model), "\n")}\n${buttons}"
    } else {
        "${text}\n${buttons}"
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, lower(raw), 160, "Business days are Monday to Friday, minus your holidays. ${help}", { reset: init, example, apply })

## Commands are case-insensitive; dates and numbers have no letters to fold.
lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## `mode` is 0 before any result, 1 for the span between dates `a` and `b`,
## and 2 for `a` moved by `n` days. A move goes back when `back` is true and
## counts only business days when `business` is true. Dates are day numbers
## counted from 0000-03-01. Holidays keep the order they were added in.
## The `ch_` fields are the arcade challenge: `ch_status` is 1 while a round
## is being played, 2 once it is won and 3 once it is lost; `ch_kind` picks
## the question (0 business days between dates, 1 calendar span of adding
## business days, 2 weekend days between dates) over `ch_start`/`ch_span`,
## with `ch_answer` its exact answer. `ch_hint_used` allows one paid hint
## per round. The `ch_prev_` fields remember the state before the last
## guess so `undo` can take that guess back.
Model : {
    mode : U64,
    a : U64,
    b : U64,
    n : U64,
    back : Bool,
    business : Bool,
    holidays : List(U64),
    message : Str,
    ok : Bool,
    ch_active : Bool,
    ch_status : U64,
    ch_round : U64,
    ch_score : U64,
    ch_streak : U64,
    ch_tries : U64,
    ch_seed : U64,
    ch_kind : U64,
    ch_start : U64,
    ch_span : U64,
    ch_answer : U64,
    ch_hint_used : Bool,
    ch_has_undo : Bool,
    ch_prev_score : U64,
    ch_prev_streak : U64,
    ch_prev_tries : U64,
    ch_prev_round : U64,
    ch_prev_status : U64,
    ch_prev_kind : U64,
    ch_prev_start : U64,
    ch_prev_span : U64,
    ch_prev_answer : U64,
    ch_prev_hint_used : Bool,
}

title = "Date Difference & Business Days"
app_id = "date-business-days"
help = "Try between 2026-12-01 2026-12-15, add 2026-12-11 5 business, subtract 2026-12-11 10, holiday 2026-12-25, unholiday 2026-12-25 or holidays clear. Arcade: challenge (goal 300, 3 tries a round), answer a number, hint once a round (-25), next, undo, quit or reset."
buttons = "[Example] [Challenge] [Hint] [Next] [Undo] [Quit] [Reset] [Help]"
challenge_goal = 300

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

## A host seed varies the challenge questions; seed 0 keeps the classic
## deterministic game, so idle and legacy behaviour is unchanged.
init : U64 -> Model
init = |seed| {
    mode: 0,
    a: 0,
    b: 0,
    n: 0,
    back: Bool.False,
    business: Bool.False,
    holidays: [],
    message: help,
    ok: Bool.True,
    ch_active: Bool.False,
    ch_status: 0,
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_tries: 0,
    ch_seed: if seed == 0 { 20261201 } else { seed },
    ch_kind: 0,
    ch_start: 0,
    ch_span: 0,
    ch_answer: 0,
    ch_hint_used: Bool.False,
    ch_has_undo: Bool.False,
    ch_prev_score: 0,
    ch_prev_streak: 0,
    ch_prev_tries: 0,
    ch_prev_round: 0,
    ch_prev_status: 0,
    ch_prev_kind: 0,
    ch_prev_start: 0,
    ch_prev_span: 0,
    ch_prev_answer: 0,
    ch_prev_hint_used: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["between", "2026-12-01", "2026-12-15"])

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

## Arcade challenge. Questions are seeded and deterministic: the seed and
## round pick a start date in 2026, a question kind in rotation and a span
## that grows with the round, and the answer is this app's own business-day
## arithmetic (holidays never count, so adding one cannot stale a round).
## A round allows 3 tries; an exact answer scores 100 plus 10 per streak
## round already won, one hint a round costs 25, and `next` banks the
## score into a harder round (or skips the round in play, resetting the
## streak). Crossing the 300 score goal completes the campaign; `next`
## then deals endless harder rounds. `quit` leaves the challenge keeping
## the calculator and holidays, and `reset` starts everything fresh.
with_question : Model -> Model
with_question = |model| {
    hash = ((model.ch_seed % 9973) * 1103515245 + (model.ch_round % 100000) * 12345 + 6789) % 1000003
    kind = (hash + model.ch_round + 1) % 3
    capped = if model.ch_round < 24 { model.ch_round } else { 24 }
    start = days_from_civil(2026, 1, 5) + hash % 240
    span = if kind == 1 { 3 + capped * 2 + hash % 4 } else { 6 + capped * 4 + hash % 5 }
    { ..model, ch_kind: kind, ch_start: start, ch_span: span, ch_answer: question_answer(kind, start, span) }
}

## The exact answer to a question, shared by dealing a round and by
## checking a restored snapshot still carries the answer it claims.
question_answer : U64, U64, U64 -> U64
question_answer = |kind, start, span| match kind {
    1 => advance(start, span, Bool.False, []) - start
    2 => span - weekdays_between(start, start + span)
    _ => business_between(start, start + span, [])
}

tries_text : U64 -> Str
tries_text = |tries| if tries == 1 { "1 try" } else { "${tries.to_str()} tries" }

## Grade for a won round, by tries to spare; a lost game's grade comes
## from the banked score instead.
round_grade : U64 -> Str
round_grade = |tries| if tries >= 3 { "S" } else if tries == 2 { "A" } else { "B" }

grade : U64 -> Str
grade = |score| if score >= 800 { "S" } else if score >= 500 { "A" } else if score >= 300 { "B" } else if score >= 100 { "C" } else { "D" }

start_challenge : Model -> Model
start_challenge = |model| {
    if !model.ch_active {
        fresh = with_question({ ..model, ch_active: Bool.True, ch_status: 1, ch_round: 1, ch_score: 0, ch_streak: 0, ch_tries: 3, ch_hint_used: Bool.False, ch_has_undo: Bool.False })
        { ..fresh, ok: Bool.True, message: "Challenge round 1: answer with a plain number. 3 tries; exact scores 100 plus streak bonus, one hint costs 25, goal ${challenge_goal.to_str()}." }
    } else if model.ch_status == 1 {
        { ..model, ok: Bool.True, message: "Challenge round ${model.ch_round.to_str()} in play: answer with a plain number. ${tries_text(model.ch_tries)} left; one hint costs 25." }
    } else {
        next_round(model)
    }
}

## Bank the score and deal a harder round, keeping the streak unless the
## caller resets it (a skip, or a loss which already zeroed it).
advance_round : Model, U64 -> Model
advance_round = |model, streak| with_question({ ..model, ch_status: 1, ch_round: model.ch_round + 1, ch_streak: streak, ch_tries: 3, ch_hint_used: Bool.False, ch_has_undo: Bool.False })

save_undo : Model -> Model
save_undo = |model| {
    ..model,
    ch_has_undo: Bool.True,
    ch_prev_score: model.ch_score,
    ch_prev_streak: model.ch_streak,
    ch_prev_tries: model.ch_tries,
    ch_prev_round: model.ch_round,
    ch_prev_status: model.ch_status,
    ch_prev_kind: model.ch_kind,
    ch_prev_start: model.ch_start,
    ch_prev_span: model.ch_span,
    ch_prev_answer: model.ch_answer,
    ch_prev_hint_used: model.ch_hint_used,
}

guess : Model, U64 -> Model
guess = |model, value| {
    saved = save_undo(model)
    if value == model.ch_answer {
        points = 100 + model.ch_streak * 10
        score = model.ch_score + points
        goal_note = if model.ch_score < challenge_goal and score >= challenge_goal {
            " Campaign complete - goal reached, campaign grade ${grade(score)}!"
        } else if score >= challenge_goal {
            " Goal already reached."
        } else {
            ""
        }
        won = { ..saved, ch_status: 2, ch_score: score, ch_streak: model.ch_streak + 1 }
        { ..won, ok: Bool.True, message: "Exact! You win round ${model.ch_round.to_str()}: +${points.to_str()} points (100 + streak bonus), score ${score.to_str()}, grade ${round_grade(model.ch_tries)}.${goal_note} Type next for a harder round." }
    } else {
        tries = model.ch_tries - 1
        direction = if value < model.ch_answer { "Too low" } else { "Too high" }
        if tries == 0 {
            { ..saved, ch_tries: 0, ch_status: 3, ch_streak: 0, ok: Bool.True, message: "${direction}. You lose - out of tries; the answer was ${model.ch_answer.to_str()}. Score ${model.ch_score.to_str()}, grade ${grade(model.ch_score)}. Type next for a harder round, undo to retry, or quit." }
        } else if tries == 1 {
            { ..saved, ch_tries: tries, ok: Bool.True, message: "${direction}. DANGER: last try!" }
        } else {
            { ..saved, ch_tries: tries, ok: Bool.True, message: "${direction}. ${tries_text(tries)} left." }
        }
    }
}

hint : Model -> Model
hint = |model| {
    if !model.ch_active {
        hint(start_challenge(model))
    } else if model.ch_status != 1 {
        Commands.fail(model, "Round over. Type next for a harder round.")
    } else if model.ch_hint_used {
        Commands.fail(model, "Hint already used this round; it is not charged again. Answer, or use next or undo.")
    } else {
        cost = if model.ch_score >= 25 { 25 } else { model.ch_score }
        score = model.ch_score - cost
        parity = if model.ch_answer % 2 == 0 { "even" } else { "odd" }
        low = model.ch_answer / 10 * 10
        tip = match model.ch_kind {
            1 => "weekends stretch the span"
            2 => "count Saturdays and Sundays"
            _ => "count Monday to Friday only"
        }
        ## A hint bought after a guess stays bought if that guess is
        ## undone: the undo point moves to the post-hint score.
        {
            ..model,
            ch_score: score,
            ch_hint_used: Bool.True,
            ch_prev_score: if model.ch_has_undo { score } else { model.ch_prev_score },
            ch_prev_hint_used: if model.ch_has_undo { Bool.True } else { model.ch_prev_hint_used },
            ok: Bool.True,
            message: "Hint (-${cost.to_str()}): the answer is ${parity}, from ${low.to_str()} to ${(low + 9).to_str()}; ${tip}. One hint a round. Score ${score.to_str()}.",
        }
    }
}

next_round : Model -> Model
next_round = |model| {
    if !model.ch_active {
        start_challenge(model)
    } else if model.ch_status == 1 {
        advanced = advance_round(model, 0)
        { ..advanced, ok: Bool.True, message: "Skipped round ${model.ch_round.to_str()} (answer was ${model.ch_answer.to_str()}); score ${advanced.ch_score.to_str()} banked, streak reset. Round ${advanced.ch_round.to_str()} is harder; 3 tries." }
    } else {
        advanced = advance_round(model, model.ch_streak)
        { ..advanced, ok: Bool.True, message: "Score ${advanced.ch_score.to_str()} banked. Round ${advanced.ch_round.to_str()} is harder; 3 tries." }
    }
}

undo_guess : Model -> Model
undo_guess = |model| {
    if !model.ch_has_undo {
        Commands.fail(model, "Nothing to undo. Make a challenge guess first.")
    } else {
        restored = {
            ..model,
            ch_score: model.ch_prev_score,
            ch_streak: model.ch_prev_streak,
            ch_tries: model.ch_prev_tries,
            ch_round: model.ch_prev_round,
            ch_status: model.ch_prev_status,
            ch_kind: model.ch_prev_kind,
            ch_start: model.ch_prev_start,
            ch_span: model.ch_prev_span,
            ch_answer: model.ch_prev_answer,
            ch_hint_used: model.ch_prev_hint_used,
            ch_has_undo: Bool.False,
        }
        { ..restored, ok: Bool.True, message: "Undid last guess. Round ${restored.ch_round.to_str()}, score ${restored.ch_score.to_str()}, ${tries_text(restored.ch_tries)} left." }
    }
}

## Leave the challenge without wiping the calculator result or holidays;
## a later `challenge` starts a fresh game. The snapshot drops the game,
## exactly as it does for any inactive challenge.
quit_challenge : Model -> Model
quit_challenge = |model| {
    if !model.ch_active {
        Commands.fail(model, "No challenge in play. Type challenge to start one.")
    } else {
        {
            ..model,
            ch_active: Bool.False,
            ch_status: 0,
            ch_has_undo: Bool.False,
            ok: Bool.True,
            message: "Challenge quit at round ${model.ch_round.to_str()}: final score ${model.ch_score.to_str()}, grade ${grade(model.ch_score)}. Calculator and holidays kept; type challenge for a fresh game.",
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    guess_number = digits(Str.to_utf8(command), 6)
    if count == 1 and (command == "challenge" or command == "play" or command == "arcade" or command == "start") {
        start_challenge(model)
    } else if count == 1 and (command == "hint" or command == "clue") {
        hint(model)
    } else if count == 1 and (command == "next" or command == "skip") {
        next_round(model)
    } else if count == 1 and (command == "undo" or command == "back") {
        undo_guess(model)
    } else if count == 1 and (command == "quit" or command == "stop" or command == "end") {
        quit_challenge(model)
    } else if count == 1 and (command == "help" or command == "?") {
        { ..model, ok: Bool.True, message: help }
    } else if count == 1 and (command == "reset" or command == "restart") {
        init(0)
    } else if count == 1 and model.ch_active and model.ch_status == 1 and guess_number.ok {
        guess(model, guess_number.value)
    } else if count == 2 and (command == "guess" or command == "answer") and model.ch_active and model.ch_status == 1 {
        entered = digits(Str.to_utf8(Commands.arg(words, 1)), 6)
        if entered.ok { guess(model, entered.value) } else { Commands.fail(model, "Answer with a plain whole number, or use hint, next or undo.") }
    } else if command == "guess" or command == "answer" {
        if !model.ch_active {
            Commands.fail(model, "No challenge in play. Type challenge first, then answer with a plain number.")
        } else if model.ch_status != 1 {
            Commands.fail(model, "Round over. Type next for a harder round, or undo the last guess.")
        } else {
            Commands.fail(model, "Answer with a plain whole number, or use hint, next or undo.")
        }
    } else if count == 1 and model.ch_active and model.ch_status == 1 {
        Commands.fail(model, "Answer with a plain whole number, or use hint, next or undo.")
    } else if count == 1 and model.ch_active and guess_number.ok {
        Commands.fail(model, "Round over. Type next for a harder round, or undo the last guess.")
    } else if command == "between" and count == 3 {
        from = parse_date(Commands.arg(words, 1))
        to = parse_date(Commands.arg(words, 2))
        if from.ok and to.ok { settle({ ..model, mode: 1, a: from.value, b: to.value }) } else { Commands.fail(model, bad_date) }
    } else if (command == "add" or command == "subtract") and (count == 3 or (count == 4 and Commands.arg(words, 3) == "business")) {
        move(model, parse_date(Commands.arg(words, 1)), digits(Str.to_utf8(Commands.arg(words, 2)), 6), command == "subtract", count == 4)
    } else if command == "holiday" and count == 2 {
        date = parse_date(Commands.arg(words, 1))
        if !date.ok {
            Commands.fail(model, bad_date)
        } else if List.contains(model.holidays, date.value) {
            Commands.fail(model, "That date is already a holiday.")
        } else if List.len(model.holidays) >= max_holidays {
            Commands.fail(model, "Keep at most 64 holidays. Remove one with unholiday first.")
        } else {
            settle({ ..model, holidays: List.append(model.holidays, date.value) })
        }
    } else if command == "unholiday" and count == 2 {
        date = parse_date(Commands.arg(words, 1))
        if !date.ok {
            Commands.fail(model, bad_date)
        } else if !List.contains(model.holidays, date.value) {
            Commands.fail(model, "That date is not a holiday.")
        } else {
            settle({ ..model, holidays: List.keep_if(model.holidays, |h| h != date.value) })
        }
    } else if command == "holidays" and count == 2 and Commands.arg(words, 1) == "clear" {
        settle({ ..model, holidays: [] })
    } else {
        Commands.fail(model, help)
    }
}

move : Model, { ok : Bool, value : U64 }, { ok : Bool, value : U64 }, Bool, Bool -> Model
move = |model, start, steps, back, business| {
    limit = if business { max_business_move } else { max_move }
    if !start.ok {
        Commands.fail(model, bad_date)
    } else if !steps.ok {
        Commands.fail(model, "Enter the number of days as a whole number, without a sign.")
    } else if steps.value > limit {
        Commands.fail(model, if business { "Move at most 10000 business days." } else { "Move at most 100000 days." })
    } else {
        moved = { ..model, mode: 2, a: start.value, n: steps.value, back, business }
        landed = target(moved)
        if landed < min_day or landed > max_day {
            Commands.fail(model, "The result would fall outside 1900-01-01 to 9999-12-31.")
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
    shaped = List.len(bytes) == 10 and RocText.byte_at(bytes, 4) == 45 and RocText.byte_at(bytes, 7) == 45 and year.ok and month.ok and date.ok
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

## What the panel shows: the calculator result, the challenge score and
## goal while a game is active, and always the arcade button row. Keeping
## this apart from `lines` leaves the calculator result lines untouched.
display_lines : Model -> List(Str)
display_lines = |model| List.append(List.concat(lines(model), challenge_lines(model)), buttons)

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if !model.ch_active {
        []
    } else if model.ch_status == 3 {
        [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Final, Grade ${grade(model.ch_score)})",
            "Challenge Goal: round lost, answer was ${model.ch_answer.to_str()}; next for a harder round, or quit",
        ]
    } else if model.ch_status == 2 {
        goal = if model.ch_score >= challenge_goal {
            "Challenge Goal: campaign complete, grade ${grade(model.ch_score)}; next for endless harder rounds, or quit"
        } else {
            "Challenge Goal: round won, grade ${round_grade(model.ch_tries)}; next for a harder round"
        }
        [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Round ${model.ch_round.to_str()}, Streak ${model.ch_streak.to_str()}, Tries ${model.ch_tries.to_str()})",
            goal,
        ]
    } else {
        shown = [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Round ${model.ch_round.to_str()}, Streak ${model.ch_streak.to_str()}, Tries ${model.ch_tries.to_str()})",
            goal_line(model),
        ]
        if model.ch_tries == 1 { List.append(shown, "DANGER: last try!") } else { shown }
    }
}

## Span questions count the first date and stop before the second, the
## same convention as `between`; the wording says so instead of leaving
## an inclusive count to lose a try to.
goal_line : Model -> Str
goal_line = |model| match model.ch_kind {
    1 => "Challenge Goal: calendar days to add ${model.ch_span.to_str()} business days from ${dated(model.ch_start)}?"
    2 => "Challenge Goal: weekend days from ${dated(model.ch_start)} to before ${dated(model.ch_start + model.ch_span)}?"
    _ => "Challenge Goal: business days from ${dated(model.ch_start)} to before ${dated(model.ch_start + model.ch_span)}?"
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

## A snapshot is the replayable calculator commands it always was, plus --
## only while a challenge is active -- one `challenge-state` part carrying
## the arcade fields in Model order (seed, round, score, streak, tries,
## status, kind, start, span, answer, has-undo as 0/1, then the prev_
## fields, then hint-used and prev-hint-used as 0/1). Legacy snapshots
## without that part, or with only its first 20 fields, restore exactly
## as before, with the hint still available.
snapshot : Model -> Str
snapshot = |m| {
    held = List.map(m.holidays, |h| "holiday ${date_text(h)}")
    kind = if m.business { " business" } else { "" }
    verb = if m.back { "subtract" } else { "add" }
    shown = match m.mode {
        1 => ["between ${date_text(m.a)} ${date_text(m.b)}"]
        2 => ["${verb} ${date_text(m.a)} ${m.n.to_str()}${kind}"]
        _ => []
    }
    fields = [
        m.ch_seed, m.ch_round, m.ch_score, m.ch_streak, m.ch_tries, m.ch_status,
        m.ch_kind, m.ch_start, m.ch_span, m.ch_answer, if m.ch_has_undo { 1 } else { 0 },
        m.ch_prev_score, m.ch_prev_streak, m.ch_prev_tries, m.ch_prev_round,
        m.ch_prev_status, m.ch_prev_kind, m.ch_prev_start, m.ch_prev_span, m.ch_prev_answer,
        if m.ch_hint_used { 1 } else { 0 }, if m.ch_prev_hint_used { 1 } else { 0 },
    ]
    challenge = if m.ch_active {
        ["challenge-state ${Str.join_with(List.map(fields, |field| field.to_str()), " ")}"]
    } else {
        []
    }
    Str.join_with(List.concat(List.concat(held, shown), challenge), "; ")
}

restore : Str -> Model
restore = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, "; ") }
    replayed = List.fold(parts, { model: init(0), good: Bool.True }, |acc, part| {
        if Str.starts_with(part, "challenge-state ") {
            restored = restore_challenge(acc.model, part)
            { model: restored.model, good: acc.good and restored.ok }
        } else {
            known = Str.starts_with(part, "holiday ") or Str.starts_with(part, "between ") or Str.starts_with(part, "add ") or Str.starts_with(part, "subtract ")
            next = update(acc.model, 1, part)
            { model: next, good: acc.good and known and next.ok }
        }
    })
    if replayed.good { replayed.model } else { init(0) }
}

restore_challenge : Model, Str -> { ok : Bool, model : Model }
restore_challenge = |model, part| {
    words = Str.split_on(part, " ")
    numbers_ok = List.all(List.drop_first(words, 1), |word| digits(Str.to_utf8(word), 10).ok)
    field = |index| digits(Str.to_utf8(Commands.arg(words, index)), 10).value
    round = field(2)
    tries = field(5)
    status = field(6)
    kind = field(7)
    start = field(8)
    span = field(9)
    answer = field(10)
    has_undo = field(11) == 1
    hint_used = List.len(words) == 23 and field(21) == 1
    prev_hint_used = List.len(words) == 23 and field(22) == 1
    ## The answer must be the one this app's arithmetic gives for the
    ## question, and a saved undo point must be the same question in the
    ## same round, still in play: a tampered part restores nothing.
    basic =
        (List.len(words) == 21 or List.len(words) == 23) and numbers_ok
        and round >= 1 and round <= 100000 and tries <= 3 and field(4) <= round
        and status >= 1 and status <= 3 and (status == 3 or tries >= 1) and (status != 3 or tries == 0)
        and kind <= 2 and start >= min_day and start + span <= max_day and span <= 1000 and answer <= 1000
        and field(11) <= 1 and field(14) <= 3 and field(15) <= 100000 and field(16) <= 3
        and field(17) <= 2 and field(18) <= max_day and field(19) <= 1000 and field(20) <= 1000
        and (List.len(words) == 21 or (field(21) <= 1 and field(22) <= 1))
    sane = if basic {
        answer == question_answer(kind, start, span)
        and (!has_undo or (field(14) >= 1 and field(15) == round and field(16) == 1 and field(17) == kind and field(18) == start and field(19) == span and field(20) == answer))
    } else {
        Bool.False
    }
    if !sane {
        { ok: Bool.False, model }
    } else {
        restored = {
            ..model,
            ch_active: Bool.True,
            ch_seed: field(1),
            ch_round: round,
            ch_score: field(3),
            ch_streak: field(4),
            ch_tries: tries,
            ch_status: status,
            ch_kind: kind,
            ch_start: start,
            ch_span: span,
            ch_answer: answer,
            ch_hint_used: hint_used,
            ch_has_undo: has_undo,
            ch_prev_score: field(12),
            ch_prev_streak: field(13),
            ch_prev_tries: field(14),
            ch_prev_round: field(15),
            ch_prev_status: field(16),
            ch_prev_kind: field(17),
            ch_prev_start: field(18),
            ch_prev_span: field(19),
            ch_prev_answer: field(20),
            ch_prev_hint_used: prev_hint_used,
            ok: Bool.True,
        }
        message = if status == 3 {
            "You lose - out of tries; the answer was ${answer.to_str()}. Score ${restored.ch_score.to_str()}, grade ${grade(restored.ch_score)}. Type next for a harder round, undo to retry, or quit."
        } else if status == 2 and restored.ch_score >= challenge_goal {
            "Exact! You win round ${round.to_str()}: score ${restored.ch_score.to_str()}, grade ${round_grade(tries)}. Campaign complete - goal reached, campaign grade ${grade(restored.ch_score)}! Type next for endless harder rounds, or quit."
        } else if status == 2 {
            "Exact! You win round ${round.to_str()}: score ${restored.ch_score.to_str()}, grade ${round_grade(tries)}. Type next for a harder round."
        } else if tries == 1 {
            "Challenge round ${round.to_str()}: answer with a plain number. DANGER: last try! One hint costs 25."
        } else {
            "Challenge round ${round.to_str()}: answer with a plain number. ${tries_text(tries)} left; one hint costs 25."
        }
        { ok: Bool.True, model: { ..restored, message } }
    }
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
expect snapshot(example(init(0))) == "between 2026-12-01 2026-12-15"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(with_holidays, 1, "subtract 2026-12-28 1 business")) == "holiday 2026-12-25; holiday 2026-12-26; subtract 2026-12-28 1 business"
expect restore(snapshot(update(with_holidays, 1, "subtract 2026-12-28 1 business"))) == update(with_holidays, 1, "subtract 2026-12-28 1 business")
expect restore(snapshot(with_holidays)) == with_holidays
expect restore("") == init(0) and snapshot(init(0)) == ""
expect restore("between 2026-12-01 2026-12-32") == init(0) and restore("between 2026-12-01 2026-12-15; nope") == init(0)
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "Date Difference & Business Days") and Str.contains(records(example(init(0))), "Business days: 10")
expect Str.contains(stdio_view(update(init(0), 1, "add 2026-12-11 5 business")), "Result: 2026-12-18 Fri")
# Arcade challenge. Seeded round 1 asks business days Sat 2026-08-22 to
# Sat 2026-09-05: two whole weeks, so 10. Round 2 adds 9 business days
# from Thu 2026-04-09, spanning 13 calendar days to Wed 2026-04-22.
game : Model
game = update(init(0), 1, "challenge")
expect game.ch_active and game.ch_status == 1 and game.ch_round == 1 and game.ch_score == 0 and game.ch_tries == 3 and game.ch_answer == 10
expect goal_line(game) == "Challenge Goal: business days from 2026-08-22 Sat to before 2026-09-05 Sat?"
expect Str.contains(view(game), "Challenge Score: 0") and Str.contains(view(game), "Challenge Goal:") and Str.contains(records(game), "Challenge Score: 0") and Str.contains(records(game), "Challenge Goal:")
expect Str.contains(view(init(0)), buttons) and Str.contains(view(game), buttons) and Str.count_utf8_bytes(buttons) <= 78
# An exact answer scores 100 and wins the round; next banks the score
# into a harder round, where the streak adds its bonus to the next win.
won : Model
won = update(game, 1, "10")
expect won.ch_score == 100 and won.ch_round == 1 and won.ch_status == 2 and won.ch_streak == 1 and won.ch_tries == 3
expect Str.contains(won.message, "Exact!") and Str.contains(won.message, "You win round 1") and Str.contains(won.message, "grade S")
round_two : Model
round_two = update(won, 1, "next")
expect round_two.ch_round == 2 and round_two.ch_score == 100 and round_two.ch_streak == 1 and round_two.ch_tries == 3 and round_two.ch_answer == 13
expect goal_line(round_two) == "Challenge Goal: calendar days to add 9 business days from 2026-04-09 Thu?"
expect update(round_two, 1, "13").ch_score == 210 and update(round_two, 1, "13").ch_streak == 2
# Wrong answers say too low/high, warn on the last try, then lose with a grade.
low_guess : Model
low_guess = update(game, 1, "9")
expect low_guess.ch_tries == 2 and Str.contains(low_guess.message, "Too low")
last_try : Model
last_try = update(low_guess, 1, "11")
expect last_try.ch_tries == 1 and Str.contains(last_try.message, "Too high") and Str.contains(last_try.message, "DANGER: last try!")
expect List.contains(display_lines(last_try), "DANGER: last try!")
lost : Model
lost = update(last_try, 1, "11")
expect lost.ch_status == 3 and lost.ch_tries == 0 and Str.contains(lost.message, "You lose") and Str.contains(lost.message, "answer was 10") and Str.contains(lost.message, "grade D")
expect Str.contains(view(lost), "Challenge Score: 0 (Goal: 300, Final, Grade D)")
expect update(lost, 1, "next").ch_round == 2 and update(lost, 1, "next").ch_status == 1 and update(lost, 1, "next").ch_score == 0 and update(lost, 1, "next").ch_tries == 3
# Hint costs 25 (never below zero); next banks the score and skips a round.
expect update(round_two, 1, "hint").ch_score == 75 and Str.contains(update(round_two, 1, "hint").message, "Hint (-25)")
expect update(game, 1, "hint").ch_score == 0 and !update(won, 1, "hint").ok
expect update(round_two, 1, "next").ch_round == 3 and update(round_two, 1, "next").ch_score == 100 and update(round_two, 1, "next").ch_streak == 0
expect update(game, 1, "next").ch_round == 2 and update(game, 1, "next").ch_tries == 3
# Undo takes back the last guess, whether it was wrong, exact or fatal.
expect update(low_guess, 1, "undo").ch_tries == 3 and update(low_guess, 1, "undo").ch_round == 1
expect update(won, 1, "undo").ch_score == 0 and update(won, 1, "undo").ch_round == 1 and update(won, 1, "undo").ch_answer == 10
expect update(lost, 1, "undo").ch_status == 1 and update(lost, 1, "undo").ch_tries == 1
expect !update(game, 1, "undo").ok and !update(init(0), 1, "10").ok and update(init(0), 1, "next") == game and update(init(0), 1, "hint").ch_active
# Aliases are case-insensitive, calculator commands included.
expect update(init(0), 1, "CHALLENGE") == game and update(init(0), 1, "Play") == game
expect Str.contains(update(game, 1, "Hint").message, "Hint") and update(game, 1, "NEXT").ch_round == 2 and update(low_guess, 1, "Undo").ch_tries == 3
expect update(game, 1, "HELP").ok and Str.contains(update(game, 1, "HELP").message, "challenge")
expect !update(game, 1, "RESET").ch_active and snapshot(update(game, 1, "RESET")) == ""
# The calculator still works mid-challenge and keeps the game alive.
expect List.contains(lines(update(game, 1, "between 2026-12-01 2026-12-15")), "Business days: 10") and update(game, 1, "between 2026-12-01 2026-12-15").ch_active
expect List.contains(lines(update(init(0), 1, "BETWEEN 2026-12-01 2026-12-15")), "Business days: 10")
expect lines(example(init(0))) == ["From: 2026-12-01 Tue", "To: 2026-12-15 Tue", "Days: 14", "Business days: 10"]
# Legacy snapshots restore exactly; challenge snapshots keep the game state.
expect snapshot(restore("holiday 2026-12-25; between 2026-12-21 2027-01-04")) == "holiday 2026-12-25; between 2026-12-21 2027-01-04"
expect List.contains(lines(restore("holiday 2026-12-25; between 2026-12-21 2027-01-04")), "Business days: 9")
expect restore(snapshot(won)).ch_score == 100 and restore(snapshot(won)).ch_round == 1 and restore(snapshot(won)).ch_status == 2 and restore(snapshot(won)).ch_answer == 10
expect display_lines(restore(snapshot(won))) == display_lines(won) and snapshot(restore(snapshot(won))) == snapshot(won)
expect restore("challenge-state 1 2 3") == init(0)
# Second pass. A host seed deals a different game (seed 7 round 1 asks
# business days Wed 2026-02-11 to before Mon 2026-02-23: 8), seed 0 keeps
# the classic game above, and the seed survives a snapshot.
seeded_game : Model
seeded_game = update(init(7), 1, "challenge")
expect seeded_game.ch_seed == 7 and seeded_game.ch_answer == 8 and goal_line(seeded_game) == "Challenge Goal: business days from 2026-02-11 Wed to before 2026-02-23 Mon?"
expect restore(snapshot(seeded_game)).ch_seed == 7 and restore(snapshot(seeded_game)).ch_answer == 8
expect Str.contains(view(init(0)), "[Example]") and Str.contains(view(init(0)), "[Quit]")
expect Str.contains(update(game, 1, "HELP").message, "quit") and Str.contains(update(game, 1, "HELP").message, "goal 300")
# Win the campaign to completion: rounds 1-3 score 100 + 110 + 120 = 330,
# crossing the 300 goal in round 3 (weekend days Thu 2026-07-23 to before
# Fri 2026-08-14: three weekends, 6). Next deals an endless harder round,
# and undo takes the completing win back below the goal.
round_three : Model
round_three = update(update(round_two, 1, "13"), 1, "next")
expect round_three.ch_round == 3 and round_three.ch_score == 210 and round_three.ch_answer == 6
expect goal_line(round_three) == "Challenge Goal: weekend days from 2026-07-23 Thu to before 2026-08-14 Fri?"
campaign : Model
campaign = update(round_three, 1, "6")
expect campaign.ch_status == 2 and campaign.ch_score == 330 and campaign.ch_streak == 3
expect Str.contains(campaign.message, "Campaign complete") and Str.contains(campaign.message, "campaign grade B")
expect List.contains(display_lines(campaign), "Challenge Goal: campaign complete, grade B; next for endless harder rounds, or quit")
expect update(campaign, 1, "next").ch_round == 4 and update(campaign, 1, "next").ch_score == 330 and update(campaign, 1, "next").ch_answer == 19 and update(campaign, 1, "next").ch_tries == 3
expect update(campaign, 1, "undo").ch_score == 210 and update(campaign, 1, "undo").ch_status == 1 and update(campaign, 1, "undo").ch_round == 3
expect restore(snapshot(campaign)).ch_score == 330 and Str.contains(restore(snapshot(campaign)).message, "Campaign complete")
# Lose to completion, quit, and start fresh: the loss is final for the
# round, quitting ends the game, and a new challenge deals round 1 again.
quit_after_loss : Model
quit_after_loss = update(lost, 1, "quit")
expect !quit_after_loss.ch_active and Str.contains(quit_after_loss.message, "final score 0")
expect !update(quit_after_loss, 1, "10").ok
expect update(quit_after_loss, 1, "challenge").ch_round == 1 and update(quit_after_loss, 1, "challenge").ch_score == 0 and update(quit_after_loss, 1, "challenge").ch_answer == 10
expect !update(init(0), 1, "quit").ok
# Quitting keeps the calculator result and holidays, and its snapshot is
# the plain legacy calculator snapshot.
quit_keeps : Model
quit_keeps = update(update(update(with_holidays, 1, "between 2026-12-21 2027-01-04"), 1, "challenge"), 1, "quit")
expect !quit_keeps.ch_active and List.contains(lines(quit_keeps), "Business days: 9")
expect snapshot(quit_keeps) == "holiday 2026-12-25; holiday 2026-12-26; between 2026-12-21 2027-01-04"
# One hint a round: a second hint fails uncharged, the next round may
# hint again, and undoing a guess made before the hint does not refund it.
hinted : Model
hinted = update(round_two, 1, "hint")
expect hinted.ch_hint_used and !update(hinted, 1, "hint").ok and update(hinted, 1, "hint").ch_score == 75
expect update(update(hinted, 1, "next"), 1, "hint").ch_score == 50 and update(update(hinted, 1, "next"), 1, "hint").ok
hinted_wrong : Model
hinted_wrong = update(update(round_two, 1, "12"), 1, "hint")
expect hinted_wrong.ch_score == 75 and hinted_wrong.ch_tries == 2
expect update(hinted_wrong, 1, "undo").ch_score == 75 and update(hinted_wrong, 1, "undo").ch_tries == 3 and update(hinted_wrong, 1, "undo").ch_hint_used
expect restore(snapshot(hinted)).ch_hint_used and restore(snapshot(hinted)).ch_score == 75 and !update(restore(snapshot(hinted)), 1, "hint").ok
# Answer parsing names the actual problem instead of falling back to help.
expect update(game, 1, "answer 10") == won and update(game, 1, "guess 10") == won
expect !update(init(0), 1, "answer 10").ok and Str.contains(update(init(0), 1, "answer 10").message, "No challenge in play")
expect !update(won, 1, "answer 10").ok and Str.contains(update(won, 1, "answer 10").message, "Round over")
expect !update(game, 1, "guess ten").ok and update(game, 1, "guess ten").ch_tries == 3
expect !update(game, 1, "guess 10 extra").ok and update(game, 1, "guess 10 extra").ch_tries == 3
# Legacy 20-field challenge snapshots restore with the hint available and
# re-snapshot in the new form; a tampered answer or undo point restores
# nothing, and a restored last try still warns.
legacy_won = "challenge-state 20261201 1 100 1 3 2 0 740155 14 10 1 0 0 3 1 1 0 740155 14 10"
expect restore(legacy_won).ch_score == 100 and restore(legacy_won).ch_status == 2 and !restore(legacy_won).ch_hint_used
expect display_lines(restore(legacy_won)) == display_lines(won) and snapshot(restore(legacy_won)) == snapshot(won)
expect restore("challenge-state 20261201 1 100 1 3 2 0 740155 14 11 1 0 0 3 1 1 0 740155 14 10") == init(0)
expect restore("challenge-state 20261201 1 100 1 3 2 0 740155 14 10 1 0 0 3 1 1 0 740156 14 10") == init(0)
expect Str.contains(restore(snapshot(last_try)).message, "DANGER: last try!")
