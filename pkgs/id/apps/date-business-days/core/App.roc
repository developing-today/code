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
layout = |model, _w, _h| ensure_footer(model, Panel.with_help(panel(model), "Type a command or tap a button"))

stdio_view : Model -> Str
stdio_view = |model| ensure_footer(model, Panel.text(panel(model)))

records : Model -> Str
records = |model| ensure_footer(model, Panel.records(panel(model)))

## The button row (and the challenge score/goal while a game is active)
## ride in the panel lines; if a host surface trims those lines, append
## them so every surface still shows them.
ensure_footer : Model, Str -> Str
ensure_footer = |model, text| {
    row = buttons_of(model)
    if Str.contains(text, row) and (!model.ch_active or Str.contains(text, "Challenge Score:")) {
        text
    } else if model.ch_active {
        "${text}\n${Str.join_with(challenge_lines(model), "\n")}\n${row}"
    } else {
        "${text}\n${row}"
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(lower(raw), " "), |word| word != "")
    command = Commands.arg(words, 0)
    if List.len(words) == 1 and command == "reset" {
        reset_all(model)
    } else if List.len(words) == 1 and command == "restart" {
        restart_challenge(model)
    } else if List.len(words) == 1 and command == "example" and model.ch_active and model.ch_status == 1 {
        Commands.fail(model, "Calculator paused mid-round so it cannot reveal the answer. Answer, or use hint, next, undo, quit or restart.")
    } else if List.len(words) > 1 and (command == "reset" or command == "restart" or command == "example") {
        Commands.fail(model, "ERROR: type ${command} on its own, with no extra words. Nothing changed.")
    } else {
        Commands.dispatch(model, lower(raw), 160, "Business days are Monday to Friday, minus your holidays. ${help}", { reset: init, example, apply })
    }
}

## Advance a seed without overflowing at the largest host seed; seed 0 is
## never dealt (snapshots reject it), so wrap to 1.
next_seed : U64 -> U64
next_seed = |seed| if seed == 18446744073709551615 { 1 } else { seed + 1 }

## `reset` clears the calculator and challenge but keeps the seed and any
## hint debt, advancing the seed past an abandoned game so its questions
## cannot be replayed from memory. `restart` keeps the calculator result
## and holidays too, and deals a fresh round 1 from the advanced seed.
reset_all : Model -> Model
reset_all = |model| {
    fresh = init(0)
    seed = if model.ch_active { next_seed(model.ch_seed) } else { model.ch_seed }
    { ..fresh, ch_seed: seed, ch_debt: model.ch_debt, message: "Reset. Seed and hint debt kept; type challenge for a fresh game, or example." }
}

restart_challenge : Model -> Model
restart_challenge = |model| {
    if !model.ch_active {
        start_challenge(model)
    } else {
        fresh = with_question({ ..model, ch_seed: next_seed(model.ch_seed), ch_status: 1, ch_round: 1, ch_score: 0, ch_streak: 0, ch_tries: 3, ch_hint_used: Bool.False, ch_has_undo: Bool.False })
        { ..fresh, ok: Bool.True, message: "Restarted: round 1 from a new seed; calculator, holidays and hint debt kept. 3 tries; one hint costs 25." }
    }
}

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
    ch_debt : U64,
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
    ch_prev_debt : U64,
}

title = "Date Difference & Business Days"
app_id = "date-business-days"
help = "Try between 2026-12-01 2026-12-15, add 2026-12-11 5 business, subtract 2026-12-11 10, holiday 2026-12-25, unholiday 2026-12-25 or holidays clear. Arcade: challenge (goal 300, 3 tries a round), answer a number or tap an answer button, hint once a round (-25, unpaid part is debt and caps grade), next (easier retry after a loss), undo, quit, restart (keeps setup) or reset. Calculator pauses and its result hides mid-round."

## The `Buttons:` row is state-aware and every label is exactly a typed
## command, so buttons, text box and terminal all speak the same words.
## Mid-round it offers three answer picks (one exact, two decoys) so a
## round can be won or lost by buttons alone; dead buttons are omitted,
## never shown inert. Decoy offsets vary (1-5 each side) and the exact
## pick's rank varies, so the sorted gaps between picks do not reveal
## which pick is exact the way fixed offsets did.
buttons_of : Model -> Str
buttons_of = |model| {
    if !model.ch_active {
        "Buttons: [example] [challenge] [help] [reset]"
    } else if model.ch_status == 3 {
        "Buttons: [next] [quit] [restart] [help]"
    } else if model.ch_status == 2 {
        if model.ch_has_undo { "Buttons: [next] [undo] [quit] [restart] [help]" } else { "Buttons: [next] [quit] [restart] [help]" }
    } else {
        a = model.ch_answer
        below = (model.ch_seed % 1000003 + model.ch_round % 100000 + model.ch_start) % 3
        near = 1 + (model.ch_seed / 3 + model.ch_round % 100000 + model.ch_span) % 5
        far = 1 + (model.ch_seed / 7 + model.ch_round % 100000 * 2 + model.ch_start) % 5
        picks = match below {
            1 => if a >= near { [a - near, a, a + far] } else { [a, a + near, a + near + far] }
            2 => if a >= near + far { [a - near - far, a - near, a] } else { [a, a + near, a + near + far] }
            _ => [a, a + near, a + near + far]
        }
        x = Commands.arg(List.map(picks, |pick| pick.to_str()), 0)
        y = Commands.arg(List.map(picks, |pick| pick.to_str()), 1)
        z = Commands.arg(List.map(picks, |pick| pick.to_str()), 2)
        order = match (model.ch_seed / 3 + model.ch_round % 100000 + model.ch_span) % 3 {
            0 => "[answer ${x}] [answer ${y}] [answer ${z}]"
            1 => "[answer ${y}] [answer ${z}] [answer ${x}]"
            _ => "[answer ${z}] [answer ${x}] [answer ${y}]"
        }
        hint_part = if model.ch_hint_used { "" } else { " [hint]" }
        undo_part = if model.ch_has_undo { " [undo]" } else { " [restart]" }
        "Buttons: ${order}${hint_part} [next]${undo_part} [quit] [help]"
    }
}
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
    ch_debt: 0,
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
    ch_prev_debt: 0,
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
## round already won, one hint a round costs 25 (any unpaid part is
## capped hint debt repaid from the next win and capping the grade
## until repaid; a hint also caps the round grade at B), and `next`
## banks the score into a harder round after a win or skip (resetting
## the streak on a skip, without revealing its answer), or eases after
## a loss into a same-tier retry from an advanced seed. Crossing the
## 300 score goal completes the campaign; `next` then deals endless
## harder rounds. The calculator pauses mid-round and its previous
## result hides, so neither can oracle the answer.
## `quit`/`restart`/`reset` advance the seed past an abandoned game so
## its questions cannot be replayed from memory, and debt survives all
## three; `restart` also keeps the calculator result and holidays.
with_question : Model -> Model
with_question = |model| {
    hash = ((model.ch_seed % 9973) * 1103515245 + (model.ch_round % 100000) * 12345 + 6789) % 1000003
    kind = (hash + model.ch_round % 100000 + 1) % 3
    capped = if model.ch_round < 60 { model.ch_round } else { 60 }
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
grade = |score| if score >= 800 { "S" } else if score >= 500 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else if score >= 100 { "D" } else { "F" }

## A hint caps the round grade at B however many tries were to spare, and
## unpaid hint debt caps the campaign grade at C until a win repays it:
## help bought on credit never reads as a clean S/A/B finish.
round_grade_capped : U64, Bool -> Str
round_grade_capped = |tries, hint_used| if hint_used { "B" } else { round_grade(tries) }

grade_capped : U64, U64 -> Str
grade_capped = |score, debt| if debt > 0 and score >= 200 { "C" } else { grade(score) }

start_challenge : Model -> Model
start_challenge = |model| {
    if !model.ch_active {
        fresh = with_question({ ..model, ch_active: Bool.True, ch_status: 1, ch_round: 1, ch_score: 0, ch_streak: 0, ch_tries: 3, ch_hint_used: Bool.False, ch_has_undo: Bool.False })
        { ..fresh, ok: Bool.True, message: "Challenge round 1: answer with a plain number. 3 tries; exact scores 100 plus streak bonus, one hint costs 25, goal ${challenge_goal.to_str()}." }
    } else if model.ch_status == 1 {
        { ..model, ok: Bool.True, message: "Challenge round ${model.ch_round.to_str()} in play: answer with a plain number. ${tries_text(model.ch_tries)} left; one hint costs 25." }
    } else {
        Commands.fail(model, "Round over. Type next for the next round, restart for a fresh game, or quit.")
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
    ch_prev_debt: model.ch_debt,
}

guess : Model, U64 -> Model
guess = |model, value| {
    saved = save_undo(model)
    if value == model.ch_answer {
        gross = 100 + model.ch_streak * 10
        repaid = if model.ch_debt < gross { model.ch_debt } else { gross }
        points = gross - repaid
        score = model.ch_score + points
        goal_note = if model.ch_score < challenge_goal and score >= challenge_goal {
            " Campaign complete - goal reached, campaign grade ${grade_capped(score, model.ch_debt - repaid)}!"
        } else if score >= challenge_goal {
            " Goal already reached."
        } else {
            ""
        }
        won = { ..saved, ch_status: 2, ch_score: score, ch_streak: model.ch_streak + 1, ch_debt: model.ch_debt - repaid }
        debt_note = if repaid > 0 { " Hint debt repaid ${repaid.to_str()}." } else { "" }
        { ..won, ok: Bool.True, message: "Exact! You win round ${model.ch_round.to_str()}: +${points.to_str()} points (100 + streak bonus), score ${score.to_str()}, grade ${round_grade_capped(model.ch_tries, model.ch_hint_used)}.${debt_note}${goal_note} Type next for a harder round." }
    } else {
        tries = model.ch_tries - 1
        direction = if value < model.ch_answer { "Too low" } else { "Too high" }
        if tries == 0 {
            { ..saved, ch_tries: 0, ch_status: 3, ch_streak: 0, ok: Bool.True, message: "${direction}. You lose - out of tries. Score ${model.ch_score.to_str()}, grade ${grade_capped(model.ch_score, model.ch_debt)}. Type next for an easier retry of round ${model.ch_round.to_str()} from a new seed, restart, or quit." }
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
        Commands.fail(model, "No challenge in play. Type challenge first, then hint during a round.")
    } else if model.ch_status != 1 {
        Commands.fail(model, "Round over. Type next for the next round.")
    } else if model.ch_hint_used {
        Commands.fail(model, "Hint already used this round; it is not charged again. Answer, or use next or undo.")
    } else if model.ch_score < 25 and model.ch_debt + (25 - model.ch_score) > 50 {
        Commands.fail(model, "Hint debt is capped at 50 and yours is ${model.ch_debt.to_str()}; win a round to repay it before hinting again. Nothing charged.")
    } else {
        paid = if model.ch_score >= 25 { 25 } else { model.ch_score }
        owed = 25 - paid
        score = model.ch_score - paid
        debt = model.ch_debt + owed
        parity = if model.ch_answer % 2 == 0 { "even" } else { "odd" }
        low = model.ch_answer / 10 * 10
        tip = match model.ch_kind {
            1 => "weekends stretch the span"
            2 => "count Saturdays and Sundays"
            _ => "count Monday to Friday only"
        }
        ## A hint bought after a guess stays bought if that guess is
        ## undone: the undo point moves to the post-hint score.
        debt_note = if owed > 0 { " ${owed.to_str()} owed as hint debt from your next win (debt ${debt.to_str()})." } else { "" }
        {
            ..model,
            ch_score: score,
            ch_debt: debt,
            ch_hint_used: Bool.True,
            ch_prev_score: if model.ch_has_undo { score } else { model.ch_prev_score },
            ch_prev_debt: if model.ch_has_undo { debt } else { model.ch_prev_debt },
            ch_prev_hint_used: if model.ch_has_undo { Bool.True } else { model.ch_prev_hint_used },
            ok: Bool.True,
            message: "Hint (-25): the answer is ${parity}, from ${low.to_str()} to ${(low + 9).to_str()}; ${tip}. One hint a round. Score ${score.to_str()}.${debt_note}",
        }
    }
}

## Winning (or skipping) escalates to a harder round; losing eases:
## `next` after a loss retries the same round tier instead of dealing a
## harder one, from an advanced seed so the lost question -- which the
## calculator could now compute between rounds -- cannot be replayed
## from memory for a free win. The streak stays reset either way.
next_round : Model -> Model
next_round = |model| {
    if !model.ch_active {
        Commands.fail(model, "No challenge in play. Type challenge to start one.")
    } else if model.ch_status == 1 {
        advanced = advance_round(model, 0)
        { ..advanced, ok: Bool.True, message: "Skipped round ${model.ch_round.to_str()}; score ${advanced.ch_score.to_str()} banked, streak reset. Round ${advanced.ch_round.to_str()} is harder; 3 tries." }
    } else if model.ch_status == 3 {
        retry = with_question({ ..model, ch_seed: next_seed(model.ch_seed), ch_status: 1, ch_streak: 0, ch_tries: 3, ch_hint_used: Bool.False, ch_has_undo: Bool.False })
        { ..retry, ok: Bool.True, message: "Easier retry: round ${retry.ch_round.to_str()} again from a new seed, score ${retry.ch_score.to_str()} banked, streak reset. 3 tries." }
    } else {
        advanced = advance_round(model, model.ch_streak)
        { ..advanced, ok: Bool.True, message: "Score ${advanced.ch_score.to_str()} banked. Round ${advanced.ch_round.to_str()} is harder; 3 tries." }
    }
}

undo_guess : Model -> Model
undo_guess = |model| {
    if model.ch_active and model.ch_status == 3 {
        Commands.fail(model, "Round lost; undo cannot revive it. Type next for an easier retry of this round, restart, or quit.")
    } else if !model.ch_has_undo {
        Commands.fail(model, "Nothing to undo. Make a challenge guess first.")
    } else {
        restored = {
            ..model,
            ch_score: model.ch_prev_score,
            ch_streak: model.ch_prev_streak,
            ch_tries: if model.ch_status == 2 { model.ch_prev_tries } else { model.ch_tries },
            ch_debt: model.ch_prev_debt,
            ch_round: model.ch_prev_round,
            ch_status: model.ch_prev_status,
            ch_kind: model.ch_prev_kind,
            ch_start: model.ch_prev_start,
            ch_span: model.ch_prev_span,
            ch_answer: model.ch_prev_answer,
            ch_hint_used: model.ch_prev_hint_used,
            ch_has_undo: Bool.False,
        }
        { ..restored, ok: Bool.True, message: "Undid last guess; spent tries stay spent. Round ${restored.ch_round.to_str()}, score ${restored.ch_score.to_str()}, ${tries_text(restored.ch_tries)} left." }
    }
}

## Leave the challenge without wiping the calculator result or holidays;
## the seed advances so a later `challenge` cannot replay this game from
## memory, and hint debt is kept. The snapshot drops the game itself,
## keeping only additive seed/debt parts when they are non-default.
quit_challenge : Model -> Model
quit_challenge = |model| {
    if !model.ch_active {
        Commands.fail(model, "No challenge in play. Type challenge to start one.")
    } else {
        {
            ..model,
            ch_active: Bool.False,
            ch_status: 0,
            ch_seed: next_seed(model.ch_seed),
            ch_has_undo: Bool.False,
            ok: Bool.True,
            message: "Challenge quit at round ${model.ch_round.to_str()}: final score ${model.ch_score.to_str()}, grade ${grade_capped(model.ch_score, model.ch_debt)}. Calculator, holidays and hint debt kept; type challenge for a fresh game from a new seed.",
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
    } else if count == 1 and command == "reset" {
        reset_all(model)
    } else if count == 1 and command == "restart" {
        restart_challenge(model)
    } else if model.ch_active and model.ch_status == 1 and (command == "between" or command == "add" or command == "subtract" or command == "holiday" or command == "unholiday" or command == "holidays" or command == "example") {
        Commands.fail(model, "Calculator paused mid-round so it cannot reveal the answer. Answer, or use hint, next, undo, quit or restart.")
    } else if count == 1 and model.ch_active and model.ch_status == 1 and guess_number.ok {
        guess(model, guess_number.value)
    } else if count == 2 and (command == "guess" or command == "answer") and model.ch_active and model.ch_status == 1 {
        entered = digits(Str.to_utf8(Commands.arg(words, 1)), 6)
        if entered.ok { guess(model, entered.value) } else { Commands.fail(model, "ERROR: answer with a plain whole number, or use hint, next or undo. Nothing changed; no try spent.") }
    } else if command == "guess" or command == "answer" {
        if !model.ch_active {
            Commands.fail(model, "No challenge in play. Type challenge first, then answer with a plain number.")
        } else if model.ch_status == 3 {
            Commands.fail(model, "Round over. Type next for an easier retry of this round, restart, or quit.")
        } else if model.ch_status != 1 {
            Commands.fail(model, "Round over. Type next for a harder round, or undo the last guess.")
        } else {
            Commands.fail(model, "ERROR: answer with a plain whole number, or use hint, next or undo. Nothing changed; no try spent.")
        }
    } else if count == 1 and model.ch_active and model.ch_status == 1 {
        Commands.fail(model, "ERROR: answer with a plain whole number, or use hint, next or undo. Nothing changed; no try spent.")
    } else if count == 1 and model.ch_active and model.ch_status == 3 and guess_number.ok {
        Commands.fail(model, "Round over. Type next for an easier retry of this round, restart, or quit.")
    } else if count == 1 and model.ch_active and guess_number.ok {
        Commands.fail(model, "Round over. Type next for a harder round, or undo the last guess.")
    } else if command == "between" and count == 3 {
        from = parse_date(Commands.arg(words, 1))
        to = parse_date(Commands.arg(words, 2))
        if from.ok and to.ok { settle({ ..model, mode: 1, a: from.value, b: to.value }) } else { Commands.fail(model, "ERROR: ${bad_date} Nothing changed.") }
    } else if (command == "add" or command == "subtract") and (count == 3 or (count == 4 and Commands.arg(words, 3) == "business")) {
        move(model, parse_date(Commands.arg(words, 1)), digits(Str.to_utf8(Commands.arg(words, 2)), 6), command == "subtract", count == 4)
    } else if command == "holiday" and count == 2 {
        date = parse_date(Commands.arg(words, 1))
        if !date.ok {
            Commands.fail(model, "ERROR: ${bad_date} Nothing changed.")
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
            Commands.fail(model, "ERROR: ${bad_date} Nothing changed.")
        } else if !List.contains(model.holidays, date.value) {
            Commands.fail(model, "That date is not a holiday.")
        } else {
            settle({ ..model, holidays: List.keep_if(model.holidays, |h| h != date.value) })
        }
    } else if command == "holidays" and count == 2 and Commands.arg(words, 1) == "clear" {
        settle({ ..model, holidays: [] })
    } else {
        ## Unknown words and wrong word counts are loud errors, never a
        ## silent help screen, and change no state at all.
        Commands.fail(model, "ERROR: unknown or malformed command; nothing changed. ${help}")
    }
}

move : Model, { ok : Bool, value : U64 }, { ok : Bool, value : U64 }, Bool, Bool -> Model
move = |model, start, steps, back, business| {
    limit = if business { max_business_move } else { max_move }
    if !start.ok {
        Commands.fail(model, "ERROR: ${bad_date} Nothing changed.")
    } else if !steps.ok {
        Commands.fail(model, "ERROR: enter the number of days as a whole number, without a sign. Nothing changed.")
    } else if steps.value > limit {
        Commands.fail(model, if business { "ERROR: move at most 10000 business days. Nothing changed." } else { "ERROR: move at most 100000 days. Nothing changed." })
    } else {
        moved = { ..model, mode: 2, a: start.value, n: steps.value, back, business }
        landed = target(moved)
        if landed < min_day or landed > max_day {
            Commands.fail(model, "ERROR: the result would fall outside 1900-01-01 to 9999-12-31. Nothing changed.")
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
                digit = (b - 48).to_u64()
                if acc.value > (18446744073709551615 - digit) / 10 {
                    { ok: Bool.False, value: 0 }
                } else {
                    { ok: Bool.True, value: acc.value * 10 + digit }
                }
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

## What the panel shows: the calculator result, the challenge score,
## goal and grade while a game is active, and always the `Buttons:` row.
## Mid-round the calculator result hides even though its state is kept:
## a result computed before the round (or kept across `restart`) could
## otherwise sit beside the question as a ready-made answer. Keeping
## this apart from `lines` leaves the calculator result lines untouched
## between rounds and outside the game.
display_lines : Model -> List(Str)
display_lines = |model| {
    shown = if model.ch_active and model.ch_status == 1 { [] } else { lines(model) }
    List.append(List.concat(shown, challenge_lines(model)), buttons_of(model))
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    debt_part = if model.ch_debt > 0 { ", Debt ${model.ch_debt.to_str()}" } else { "" }
    if !model.ch_active {
        []
    } else if model.ch_status == 3 {
        [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Final, Grade ${grade_capped(model.ch_score, model.ch_debt)}${debt_part})",
            "Challenge Goal: round lost; next for an easier retry of this round, restart, or quit",
        ]
    } else if model.ch_status == 2 {
        goal = if model.ch_score >= challenge_goal {
            "Challenge Goal: campaign complete, grade ${grade_capped(model.ch_score, model.ch_debt)}; next for endless harder rounds, or quit"
        } else {
            "Challenge Goal: round won, grade ${round_grade_capped(model.ch_tries, model.ch_hint_used)}; next for a harder round"
        }
        [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Round ${model.ch_round.to_str()}, Streak ${model.ch_streak.to_str()}, Tries ${model.ch_tries.to_str()}, Grade ${grade_capped(model.ch_score, model.ch_debt)}${debt_part})",
            goal,
        ]
    } else {
        shown = [
            "Challenge Score: ${model.ch_score.to_str()} (Goal: ${challenge_goal.to_str()}, Round ${model.ch_round.to_str()}, Streak ${model.ch_streak.to_str()}, Tries ${model.ch_tries.to_str()}, Grade ${grade_capped(model.ch_score, model.ch_debt)}${debt_part})",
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
## fields, then hint-used and prev-hint-used as 0/1, then hint debt and
## prev-debt). An inactive game with a non-classic seed or unpaid debt
## appends `challenge-seed`/`challenge-debt` parts instead. Legacy
## snapshots without those parts, or with only the first 20 or 22
## challenge-state fields, restore exactly as before, debt-free.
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
        m.ch_debt, m.ch_prev_debt,
    ]
    challenge = if m.ch_active {
        ["challenge-state ${Str.join_with(List.map(fields, |field| field.to_str()), " ")}"]
    } else if m.ch_seed != 20261201 or m.ch_debt > 0 {
        ["challenge-seed ${m.ch_seed.to_str()}", "challenge-debt ${m.ch_debt.to_str()}"]
    } else {
        []
    }
    Str.join_with(List.concat(List.concat(held, shown), challenge), "; ")
}

restore : Str -> Model
restore = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, "; ") }
    ## Challenge parts come last, at most once each, exactly as `snapshot`
    ## writes them: an appended `challenge-debt 0` must not wipe debt from
    ## an active game, a second `challenge-state` must not overwrite the
    ## first, and calculator parts after challenge parts are forged order.
    replayed = List.fold(parts, { model: init(0), good: Bool.True, seen_state: Bool.False, seen_seed: Bool.False, seen_debt: Bool.False }, |acc, part| {
        if Str.starts_with(part, "challenge-state ") {
            allowed = !acc.seen_state and !acc.seen_seed and !acc.seen_debt
            restored = if allowed { restore_challenge(acc.model, part) } else { { ok: Bool.False, model: acc.model } }
            { ..acc, model: restored.model, good: acc.good and restored.ok, seen_state: Bool.True }
        } else if Str.starts_with(part, "challenge-seed ") or Str.starts_with(part, "challenge-debt ") {
            words = Str.split_on(part, " ")
            is_seed = Str.starts_with(part, "challenge-seed ")
            value = digits(Str.to_utf8(Commands.arg(words, 1)), if is_seed { 20 } else { 10 })
            capped = if is_seed { value.value >= 1 } else { value.value <= 50 }
            allowed = !acc.seen_state and !(is_seed and acc.seen_seed) and !(!is_seed and acc.seen_debt)
            good = allowed and List.len(words) == 2 and value.ok and capped
            next = if is_seed { { ..acc.model, ch_seed: value.value } } else { { ..acc.model, ch_debt: value.value } }
            { ..acc, model: if good { next } else { acc.model }, good: acc.good and good, seen_seed: acc.seen_seed or is_seed, seen_debt: acc.seen_debt or !is_seed }
        } else {
            known = Str.starts_with(part, "holiday ") or Str.starts_with(part, "between ") or Str.starts_with(part, "add ") or Str.starts_with(part, "subtract ")
            ordered = !acc.seen_state and !acc.seen_seed and !acc.seen_debt
            next = update(acc.model, 1, part)
            { ..acc, model: next, good: acc.good and known and ordered and next.ok }
        }
    })
    if replayed.good { replayed.model } else { init(0) }
}

restore_challenge : Model, Str -> { ok : Bool, model : Model }
restore_challenge = |model, part| {
    words = Str.split_on(part, " ")
    numbers_ok = List.all(List.drop_first(words, 1), |word| digits(Str.to_utf8(word), 20).ok)
    field = |index| digits(Str.to_utf8(Commands.arg(words, index)), 20).value
    round = field(2)
    tries = field(5)
    status = field(6)
    kind = field(7)
    start = field(8)
    span = field(9)
    answer = field(10)
    has_undo = field(11) == 1
    hint_used = (List.len(words) == 23 or List.len(words) == 25) and field(21) == 1
    prev_hint_used = (List.len(words) == 23 or List.len(words) == 25) and field(22) == 1
    debt = if List.len(words) == 25 { field(23) } else { 0 }
    prev_debt = if List.len(words) == 25 { field(24) } else { 0 }
    ## The answer must be the one this app's arithmetic gives for the
    ## question, and a saved undo point must be the same question in the
    ## same round, still in play: a tampered part restores nothing.
    ## Reachable bounds only: questions start in the first 240 days of
    ## 2026 with a span the dealing formula can produce (the old round-24
    ## cap or the current round-60 cap, so legacy snapshots still pass),
    ## and no score exceeds winning every round so far at full streak.
    ## Endless rounds really are endless, so the round bound is 100000
    ## (the hash cycle), not 200; the score bound is computed from a
    ## capped round so forged huge rounds cannot overflow it first.
    bound_round = if round < 1 { 1 } else if round > 100000 { 100000 } else { round }
    score_bound = 100 * bound_round + 5 * bound_round * (bound_round - 1)
    cap_old = if round < 24 { round } else { 24 }
    cap_new = if round < 60 { round } else { 60 }
    span_old = if kind == 1 { span >= 3 + cap_old * 2 and span <= 6 + cap_old * 2 } else { span >= 6 + cap_old * 4 and span <= 10 + cap_old * 4 }
    span_new = if kind == 1 { span >= 3 + cap_new * 2 and span <= 6 + cap_new * 2 } else { span >= 6 + cap_new * 4 and span <= 10 + cap_new * 4 }
    basic =
        (List.len(words) == 21 or List.len(words) == 23 or List.len(words) == 25) and numbers_ok
        and field(1) >= 1 and round >= 1 and round <= 100000 and tries <= 3 and field(4) <= round
        and field(3) <= score_bound and debt <= 50 and prev_debt <= 50
        and status >= 1 and status <= 3 and (status == 3 or tries >= 1) and (status != 3 or tries == 0)
        and (status != 3 or field(4) == 0) and (status != 2 or field(4) >= 1)
        and kind <= 2 and start >= days_from_civil(2026, 1, 5) and start <= days_from_civil(2026, 1, 5) + 239
        and (span_old or span_new) and answer <= 1000
        and field(11) <= 1 and field(14) <= 3 and field(15) <= 100000 and field(16) <= 3
        and field(13) <= field(15) and field(12) <= score_bound
        and field(17) <= 2 and field(18) <= max_day and field(19) <= 1000 and field(20) <= 1000
        and (List.len(words) == 21 or (field(21) <= 1 and field(22) <= 1))
    sane = if basic {
        answer == question_answer(kind, start, span)
        and (!has_undo or (field(14) >= 1 and field(15) == round and field(16) == 1 and field(17) == kind and field(18) == start and field(19) == span and field(20) == answer and ((status == 2 and field(14) == tries) or (status != 2 and field(14) == tries + 1))))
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
            ch_debt: debt,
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
            ch_prev_debt: prev_debt,
            ok: Bool.True,
        }
        message = if status == 3 {
            "You lose - out of tries. Score ${restored.ch_score.to_str()}, grade ${grade_capped(restored.ch_score, restored.ch_debt)}. Type next for an easier retry of this round, restart, or quit."
        } else if status == 2 and restored.ch_score >= challenge_goal {
            "Exact! You win round ${round.to_str()}: score ${restored.ch_score.to_str()}, grade ${round_grade_capped(tries, restored.ch_hint_used)}. Campaign complete - goal reached, campaign grade ${grade_capped(restored.ch_score, restored.ch_debt)}! Type next for endless harder rounds, or quit."
        } else if status == 2 {
            "Exact! You win round ${round.to_str()}: score ${restored.ch_score.to_str()}, grade ${round_grade_capped(tries, restored.ch_hint_used)}. Type next for a harder round."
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
expect update(init(0), 1, "add 9999-12-31 1").message == "ERROR: the result would fall outside 1900-01-01 to 9999-12-31. Nothing changed."
expect !update(init(0), 1, "subtract 1900-01-01 1 business").ok
expect !update(init(0), 1, "add 2026-12-11 10001 business").ok
expect update(init(0), 1, "add 2026-12-11 10000 business").ok
expect !update(init(0), 1, "add 2026-12-11 100001").ok
# Malformed input is a typed error that keeps the previous result.
expect Str.contains(update(init(0), 1, "between 2026-13-01 2026-12-15").message, "ERROR:") and Str.contains(update(init(0), 1, "between 2026-13-01 2026-12-15").message, bad_date)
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
expect buttons_of(init(0)) == "Buttons: [example] [challenge] [help] [reset]" and Str.contains(view(init(0)), buttons_of(init(0))) and Str.contains(view(game), buttons_of(game)) and Str.count_utf8_bytes(buttons_of(game)) <= 86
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
expect lost.ch_status == 3 and lost.ch_tries == 0 and Str.contains(lost.message, "You lose") and !Str.contains(lost.message, "answer was") and Str.contains(lost.message, "grade F")
expect Str.contains(view(lost), "Challenge Score: 0 (Goal: 300, Final, Grade F)") and !Str.contains(view(lost), "answer was")
expect update(lost, 1, "next").ch_round == 1 and update(lost, 1, "next").ch_status == 1 and update(lost, 1, "next").ch_score == 0 and update(lost, 1, "next").ch_tries == 3 and update(lost, 1, "next").ch_answer == 9 and Str.contains(update(lost, 1, "next").message, "Easier retry")
# Hint costs 25; at score 0 the unpaid part becomes debt, not a free hint.
expect update(round_two, 1, "hint").ch_score == 75 and Str.contains(update(round_two, 1, "hint").message, "Hint (-25)")
expect update(game, 1, "hint").ch_score == 0 and update(game, 1, "hint").ch_debt == 25 and !update(won, 1, "hint").ok
expect update(round_two, 1, "next").ch_round == 3 and update(round_two, 1, "next").ch_score == 100 and update(round_two, 1, "next").ch_streak == 0
expect update(game, 1, "next").ch_round == 2 and update(game, 1, "next").ch_tries == 3
# Undo takes back the last guess but never refunds spent tries, and a
# lost round cannot be revived to retry with knowledge of the outcome.
expect update(low_guess, 1, "undo").ch_tries == 2 and update(low_guess, 1, "undo").ch_round == 1
expect update(won, 1, "undo").ch_score == 0 and update(won, 1, "undo").ch_round == 1 and update(won, 1, "undo").ch_answer == 10
expect !update(lost, 1, "undo").ok and update(lost, 1, "undo").ch_status == 3
expect !update(game, 1, "undo").ok and !update(init(0), 1, "10").ok and !update(init(0), 1, "next").ok and !update(init(0), 1, "next").ch_active and !update(init(0), 1, "hint").ok and !update(init(0), 1, "hint").ch_active
# Aliases are case-insensitive, calculator commands included.
expect update(init(0), 1, "CHALLENGE") == game and update(init(0), 1, "Play") == game
expect Str.contains(update(game, 1, "Hint").message, "Hint") and update(game, 1, "NEXT").ch_round == 2 and update(low_guess, 1, "Undo").ch_tries == 2
expect update(game, 1, "HELP").ok and Str.contains(update(game, 1, "HELP").message, "challenge")
expect !update(game, 1, "RESET").ch_active and snapshot(update(game, 1, "RESET")) == "challenge-seed 20261202; challenge-debt 0"
# A host-provided seed can be wider than 10 digits; the additive idle
# snapshot fields must still restore byte-for-byte.
large_seed : Model
large_seed = init(1766560007919)
expect snapshot(restore(snapshot(large_seed))) == snapshot(large_seed)
large_active_seed : Model
large_active_seed = update(large_seed, 1, "challenge")
expect snapshot(restore(snapshot(large_active_seed))) == snapshot(large_active_seed)
max_seed : Model
max_seed = init(18446744073709551615)
expect snapshot(restore(snapshot(max_seed))) == snapshot(max_seed)
# The calculator is paused mid-round so it cannot act as an oracle for
# the exact question asked; refusal changes nothing, and it works again
# once the round is over.
expect !update(game, 1, "between 2026-08-22 2026-09-05").ok and update(game, 1, "between 2026-08-22 2026-09-05").ch_tries == 3 and Str.contains(update(game, 1, "between 2026-08-22 2026-09-05").message, "paused mid-round")
expect !update(game, 1, "add 2026-08-22 10 business").ok and !update(game, 1, "example").ok and !update(game, 1, "holiday 2026-08-24").ok
expect List.contains(lines(update(won, 1, "between 2026-12-01 2026-12-15")), "Business days: 10") and update(won, 1, "between 2026-12-01 2026-12-15").ch_active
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
expect Str.contains(view(init(0)), "[example]") and Str.contains(view(game), "[quit]") and !Str.contains(view(init(0)), "[Example]")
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
expect update(quit_after_loss, 1, "challenge").ch_round == 1 and update(quit_after_loss, 1, "challenge").ch_score == 0 and update(quit_after_loss, 1, "challenge").ch_answer == 9
expect !update(init(0), 1, "quit").ok
# Quitting keeps the calculator result and holidays; its snapshot is the
# legacy calculator form plus additive seed/debt parts.
quit_keeps : Model
quit_keeps = update(update(update(with_holidays, 1, "between 2026-12-21 2027-01-04"), 1, "challenge"), 1, "quit")
expect !quit_keeps.ch_active and List.contains(lines(quit_keeps), "Business days: 9")
expect snapshot(quit_keeps) == "holiday 2026-12-25; holiday 2026-12-26; between 2026-12-21 2027-01-04; challenge-seed 20261202; challenge-debt 0" and restore(snapshot(quit_keeps)).ch_seed == 20261202
# One hint a round: a second hint fails uncharged, the next round may
# hint again, and undoing a guess made before the hint does not refund it.
hinted : Model
hinted = update(round_two, 1, "hint")
expect hinted.ch_hint_used and !update(hinted, 1, "hint").ok and update(hinted, 1, "hint").ch_score == 75
expect update(update(hinted, 1, "next"), 1, "hint").ch_score == 50 and update(update(hinted, 1, "next"), 1, "hint").ok
hinted_wrong : Model
hinted_wrong = update(update(round_two, 1, "12"), 1, "hint")
expect hinted_wrong.ch_score == 75 and hinted_wrong.ch_tries == 2
expect update(hinted_wrong, 1, "undo").ch_score == 75 and update(hinted_wrong, 1, "undo").ch_tries == 2 and update(hinted_wrong, 1, "undo").ch_hint_used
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

# Third pass. Buttons are verbatim typed commands in every phase, and a
# round is won and lost by answer buttons alone: round 1 offers 6/10/1.
expect buttons_of(game) == "Buttons: [answer 6] [answer 10] [answer 1] [hint] [next] [restart] [quit] [help]"
expect buttons_of(won) == "Buttons: [next] [undo] [quit] [restart] [help]" and buttons_of(lost) == "Buttons: [next] [quit] [restart] [help]"
expect Str.contains(stdio_view(game), buttons_of(game)) and Str.contains(records(game), buttons_of(game)) and Str.contains(layout(game, 80, 24), buttons_of(game))
button_won : Model
button_won = update(update(init(0), 1, "challenge"), 1, "answer 10")
expect button_won.ch_status == 2 and button_won.ch_score == 100
button_lost : Model
button_lost = update(update(update(update(init(0), 1, "challenge"), 1, "answer 6"), 1, "answer 6"), 1, "answer 6")
expect button_lost.ch_status == 3 and button_lost.ch_tries == 0 and Str.contains(button_lost.message, "You lose")
# Hint debt is repaid from the next win and survives quit, reset and
# restart; restart keeps holidays and the calculator result.
debt_game : Model
debt_game = update(game, 1, "hint")
expect update(debt_game, 1, "10").ch_score == 75 and update(debt_game, 1, "10").ch_debt == 0
expect update(update(debt_game, 1, "quit"), 1, "challenge").ch_debt == 25
expect update(debt_game, 1, "reset").ch_debt == 25 and restore(snapshot(update(debt_game, 1, "reset"))).ch_debt == 25
restarted : Model
restarted = update(update(update(with_holidays, 1, "between 2026-12-21 2027-01-04"), 1, "challenge"), 1, "restart")
expect restarted.ch_round == 1 and restarted.ch_status == 1 and List.contains(lines(restarted), "Business days: 9") and restarted.ch_answer == 9
expect !Str.contains(update(game, 1, "next").message, "answer was")
# Grades S-F are all reachable by score.
expect grade(800) == "S" and grade(500) == "A" and grade(300) == "B" and grade(200) == "C" and grade(100) == "D" and grade(0) == "F"
# Escalation keeps growing past the old round-24 cap.
expect with_question({ ..game, ch_round: 25 }).ch_span == 110 and with_question({ ..game, ch_round: 30 }).ch_span == 130
# Extra-arg junk and unknown words are refusals with zero state change;
# case never dead-ends a command.
expect !update(game, 1, "challenge extra").ok and update(game, 1, "challenge extra").ch_tries == 3
expect !update(game, 1, "reset extra").ok and update(game, 1, "reset extra").ch_active
expect !update(game, 1, "example extra").ok and !update(game, 1, "hint extra").ok and update(game, 1, "hint extra").ch_debt == 0
expect !update(game, 1, "frobnicate").ok and update(game, 1, "frobnicate").ch_tries == 3 and Str.contains(update(game, 1, "frobnicate").message, "ERROR:")
expect update(game, 1, "ANSWER 10").ch_status == 2 and update(with_holidays, 1, "HOLIDAYS CLEAR").holidays == []
# Forged snapshots outside reachable bounds restore nothing: inflated
# score, undealable span or start, inconsistent undo tries or streak.
expect restore("challenge-state 20261201 1 9999 1 3 2 0 740155 14 10 1 0 0 3 1 1 0 740155 14 10") == init(0)
expect restore("challenge-state 20261201 1 100 1 3 2 0 740155 500 356 0 0 0 0 0 0 0 0 0 0") == init(0)
expect restore("challenge-state 20261201 1 100 1 3 2 0 693901 14 10 1 0 0 3 1 1 0 693901 14 10") == init(0)
expect restore("challenge-state 20261201 1 0 0 2 1 0 740155 14 10 1 0 0 2 1 1 0 740155 14 10") == init(0)
expect restore("challenge-state 20261201 1 0 2 0 3 0 740155 14 10 1 0 0 1 1 1 0 740155 14 10") == init(0)
expect restore(snapshot(debt_game)).ch_debt == 25 and restore(snapshot(debt_game)).ch_hint_used

# Fourth pass. Decoy offsets vary, so sorted pick gaps no longer encode
# the exact answer (fixed offsets made gaps 2-then-3 mean "smallest").
expect buttons_of({ ..game, ch_seed: 7, ch_round: 5, ch_start: 740000, ch_span: 30, ch_answer: 20 }) == "Buttons: [answer 17] [answer 20] [answer 15] [hint] [next] [restart] [quit] [help]"
expect buttons_of({ ..game, ch_seed: 1, ch_answer: 2 }) == "Buttons: [answer 2] [answer 3] [answer 6] [hint] [next] [restart] [quit] [help]"
# A calculator result from before the round hides mid-round, so it cannot
# sit beside the question as its answer; it returns between rounds.
calc_game : Model
calc_game = update(example(init(0)), 1, "challenge")
expect !Str.contains(Str.join_with(display_lines(calc_game), "\n"), "Business days: 10") and Str.contains(Str.join_with(display_lines(calc_game), "\n"), "Grade F")
expect Str.contains(Str.join_with(display_lines(update(calc_game, 1, "10")), "\n"), "Business days: 10")
expect Str.contains(Str.join_with(display_lines(debt_game), "\n"), "Debt 25")
# A hint caps the round grade at B and unpaid debt caps the campaign
# grade at C, in messages and score lines alike.
expect round_grade_capped(3, Bool.True) == "B" and round_grade_capped(3, Bool.False) == "S" and grade_capped(800, 25) == "C" and grade_capped(800, 0) == "S" and grade_capped(100, 25) == "D"
expect Str.contains(update(debt_game, 1, "10").message, "grade B") and !Str.contains(update(debt_game, 1, "10").message, "grade S")
expect Str.contains(Str.join_with(display_lines({ ..campaign, ch_debt: 25 }), "\n"), "Grade C") and Str.contains(update({ ..campaign, ch_debt: 25 }, 1, "quit").message, "grade C")
# Losing eases into a same-tier retry from a new seed (answer 9, not the
# lost round's 10), which can be won and then escalates as usual.
retry : Model
retry = update(lost, 1, "next")
expect retry.ch_round == 1 and retry.ch_seed == 20261202 and retry.ch_answer == 9 and restore(snapshot(retry)).ch_answer == 9
expect update(retry, 1, "9").ch_status == 2 and update(retry, 1, "9").ch_score == 100 and update(update(retry, 1, "9"), 1, "next").ch_round == 2
# Junk input is a loud ERROR with zero state change, snapshot included.
expect Str.contains(update(game, 1, "challenge extra").message, "ERROR:") and snapshot(update(game, 1, "challenge extra")) == snapshot(game)
expect Str.contains(update(game, 1, "guess ten").message, "ERROR:") and snapshot(update(game, 1, "guess ten")) == snapshot(game)
expect Str.contains(update(example(init(0)), 1, "between nope 2026-12-15").message, "ERROR:") and snapshot(update(example(init(0)), 1, "between nope 2026-12-15")) == snapshot(example(init(0)))
# Snapshot parts cannot be appended, duplicated or reordered to wipe
# debt, change the seed or overwrite an active game.
expect snapshot(debt_game) == "challenge-state 20261201 1 0 0 3 1 0 740155 14 10 0 0 0 0 0 0 0 0 0 0 1 0 25 0"
expect restore("${legacy_won}; challenge-debt 0") == init(0) and restore("${legacy_won}; challenge-seed 7") == init(0)
expect restore("${legacy_won}; ${legacy_won}") == init(0) and restore("${legacy_won}; between 2026-12-01 2026-12-15") == init(0)
expect restore("challenge-seed 7; challenge-seed 8") == init(0) and restore("challenge-debt 25; challenge-debt 0") == init(0)
# The largest host seed wraps instead of overflowing on quit, restart
# and reset, and its button row still deals.
expect Str.contains(buttons_of(update(max_seed, 1, "challenge")), "Buttons: [answer")
expect update(update(max_seed, 1, "challenge"), 1, "quit").ch_seed == 1 and update(update(max_seed, 1, "challenge"), 1, "restart").ch_seed == 1
expect update(update(update(max_seed, 1, "challenge"), 1, "hint"), 1, "reset").ch_seed == 1 and update(update(update(max_seed, 1, "challenge"), 1, "hint"), 1, "reset").ch_debt == 25
# Endless rounds restore past the old round-200 cap; forged rounds past
# the hash cycle, or huge enough to overflow a naive score bound, do not.
expect restore("challenge-state 20261201 201 0 0 3 1 0 740155 246 175 0 0 0 0 0 0 0 0 0 0 0 0 0 0").ch_round == 201
expect restore("challenge-state 20261201 100001 0 0 3 1 0 740155 246 175 0 0 0 0 0 0 0 0 0 0 0 0 0 0") == init(0)
expect restore("challenge-state 20261201 18446744073709551615 0 0 3 1 0 740155 246 175 0 0 0 0 0 0 0 0 0 0 0 0 0 0") == init(0)
