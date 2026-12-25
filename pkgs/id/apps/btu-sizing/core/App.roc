import kit.Commands
import kit.Panel
import shared.Portions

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

## A room's heating load. Lengths are centimetres and window area is in
## hundredths of a square metre, so every figure is a whole number. A room
## side of 0 means no room has been entered yet. `insulation` is good,
## standard or poor, and `delta` is the design temperature difference
## between inside and outside in whole degrees Celsius.
Model : {
    length : U64,
    width : U64,
    height : U64,
    insulation : Str,
    delta : U64,
    windows : U64,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Room BTU & Heater Sizing"
app_id = "btu-sizing"
help = "Game: play, then buy <btu> (or + / - then buy) for the smallest size that covers the load; hint costs 15 award points; undo takes back one move; next restarts after a win or loss; quit leaves the game. Calculator: room 5 4 2.6; insulation good, standard or poor; delta 25; windows 3.5."

## The rule of thumb this app uses: at a 20 C design difference a room
## needs 80, 100 or 130 BTU/h per cubic metre for good, standard or poor
## insulation, and each square metre of window adds 120 BTU/h. Both scale
## in proportion to the difference.
window_rate : U64
window_rate = 120

## Common room-heater and mini-split sizes, in BTU/h.
sizes : List(U64)
sizes = [5000, 6000, 8000, 10000, 12000, 14000, 18000, 24000, 30000, 36000]

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "The load is a rule-of-thumb heating estimate. ${help}", { reset: init, example, apply })

init : U64 -> Model
init = |_seed| {
    length: 0,
    width: 0,
    height: 0,
    insulation: "standard",
    delta: 20,
    windows: 0,
    message: start_message,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 5000,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 5000,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

start_message = "Type play for the 8-job heater challenge, or enter a room like room 5 4 2.6."

## The worked example: a 5 by 4 by 2.6 m room, standard insulation, a
## 20 C difference and no windows. It resets the calculator fields but
## keeps a finished campaign; mid-job it is refused like any calculator
## command, so a stale result cannot answer the job.
example : Model -> Model
example = |model| {
    if model.game_status == 1 {
        refuse(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - buy, hint, undo, or quit first.")
    } else {
        base = { ..model, length: 0, width: 0, height: 0, insulation: "standard", delta: 20, windows: 0 }
        apply(base, ["room", "5", "4", "2.6"])
    }
}

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message: message }

## Accepted commands leave a message that depends only on the state, so a
## restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = if model.length == 0 {
        start_message
    } else {
        "Heating load: ${load(model).to_str()} BTU/h."
    }
    { ..model, ok: Bool.True, message: message }
}

## Word and key aliases all canonicalise to the same game moves, so the
## legacy "btu ..." snapshot fields never change. Anything else is a
## calculator command, refused while a job is running.
apply : Model, List(Str) -> Model
apply = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if command == "play" or command == "start" or command == "begin" or command == "next" or command == "again" {
        handle_next(model, words)
    } else if command == "buy" or command == "guess" or command == "order" {
        handle_buy(model, words)
    } else if command == "enter" or command == "go" or command == "submit" {
        handle_buy(model, ["buy"])
    } else if command == "hint" or command == "clue" {
        handle_hint(model, words)
    } else if command == "undo" {
        if count == 1 {
            game_undo(model)
        } else {
            refuse(model, "Type undo on its own to take back one move.")
        }
    } else if command == "+" or command == "up" or command == "right" or command == "more" or command == "w" or command == "d" {
        adjust_pick(model, Bool.True)
    } else if command == "-" or command == "down" or command == "left" or command == "less" or command == "s" or command == "a" {
        adjust_pick(model, Bool.False)
    } else if command == "score" {
        { ..model, ok: Bool.True, message: score_text(model) }
    } else if command == "quit" or command == "stop" {
        quit_game(model)
    } else if model.game_status == 1 and count == 1 and is_number_word(command) {
        handle_buy(model, ["buy", command])
    } else if model.game_status == 1 {
        refuse(model, "The calculator is paused during job ${model.game_level.to_str()}/8 - buy, hint, undo, or quit first.")
    } else {
        apply_calc(model, words)
    }
}

is_number_word : Str -> Bool
is_number_word = |word| match whole(word, 5) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if command == "room" and count == 4 {
        l = Portions.amount(Commands.arg(words, 1), 2)
        w = Portions.amount(Commands.arg(words, 2), 2)
        h = Portions.amount(Commands.arg(words, 3), 2)
        if l < 50 or l > 5000 or w < 50 or w > 5000 {
            refuse(model, "Length and width run from 0.5 to 50 m, with at most two decimals.")
        } else if h < 150 or h > 1000 {
            refuse(model, "Height runs from 1.5 to 10 m, with at most two decimals.")
        } else {
            settle({ ..model, length: l, width: w, height: h })
        }
    } else if command == "insulation" and count == 2 {
        level = Commands.arg(words, 1)
        if level == "good" or level == "standard" or level == "poor" {
            settle({ ..model, insulation: level })
        } else {
            refuse(model, "Insulation is good, standard or poor.")
        }
    } else if command == "delta" and count == 2 {
        d = whole(Commands.arg(words, 1), 2) ?? 0
        if d >= 1 and d <= 60 {
            settle({ ..model, delta: d })
        } else {
            refuse(model, "Enter the design temperature difference as 1 to 60 whole degrees C.")
        }
    } else if command == "windows" and count == 2 {
        area = Portions.amount(Commands.arg(words, 1), 2)
        if area > 10000 {
            refuse(model, "Window area runs from 0 to 100 square metres, with at most two decimals.")
        } else {
            settle({ ..model, windows: area })
        }
    } else {
        refuse(model, help)
    }
}

## Whole numbers of at most `width` digits, with no sign or leading zero.
whole : Str, U64 -> Try(U64, [Bad])
whole = |text, width| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    first = List.first(bytes) ?? 0
    if size == 0 or size > width or (size > 1 and first == 48) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Bad)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + b.to_u64() - 48))
    }
}

## BTU/h per cubic metre at the reference difference.
rate : Str -> U64
rate = |level| if level == "good" { 80 } else if level == "poor" { 130 } else { 100 }

## Volume in cubic centimetres.
volume : Model -> U64
volume = |model| model.length * model.width * model.height

## Each part is rounded half up on its own, then the parts are added.
## Cubic centimetres are a millionth of a cubic metre, and the rate is per
## 20 C, so the room part divides by 20,000,000.
room_load : Model -> U64
room_load = |model| (volume(model) * rate(model.insulation) * model.delta + 10000000) / 20000000

window_load : Model -> U64
window_load = |model| (model.windows * window_rate * model.delta + 1000) / 2000

load : Model -> U64
load = |model| room_load(model) + window_load(model)

## One BTU/h is 0.29307107 W, rounded half up to a whole watt.
watts : U64 -> U64
watts = |btu| (btu * 29307107 + 50000000) / 100000000

## The smallest standard size that covers the load, if any does.
size_for : U64 -> Try(U64, [TooBig])
size_for = |btu| {
    fits = List.keep_if(sizes, |s| s >= btu)
    match List.first(fits) {
        Ok(s) => Ok(s)
        Err(_) => Err(TooBig)
    }
}

## --- Heater challenge -----------------------------------------------------
## Eight escalating rooms. Buy the smallest standard size that covers the
## heating load: too small leaves the room cold, too big wastes money.
## Three tries per job, three lives per campaign, hints shave the award.
## Status: 0 idle, 1 playing, 2 won, 3 lost. Lengths are centimetres and
## window areas hundredths of a square metre, as in the calculator.

job_length : U64 -> U64
job_length = |level| if level == 1 { 400 } else if level == 2 { 500 } else if level == 3 { 500 } else if level == 4 { 600 } else if level == 5 { 600 } else if level == 6 { 700 } else if level == 7 { 700 } else { 900 }

job_width : U64 -> U64
job_width = |level| if level == 1 { 400 } else if level == 2 { 400 } else if level == 3 { 400 } else if level == 4 { 400 } else if level == 5 { 500 } else if level == 6 { 500 } else if level == 7 { 500 } else { 600 }

job_height : U64 -> U64
job_height = |level| if level == 1 { 260 } else if level == 2 { 260 } else if level == 3 { 270 } else if level == 4 { 270 } else if level == 5 { 280 } else if level == 6 { 280 } else if level == 7 { 300 } else { 300 }

job_insulation : U64 -> Str
job_insulation = |level| if level == 3 or level == 6 or level == 8 { "poor" } else { "standard" }

job_delta : U64 -> U64
job_delta = |level| if level == 4 or level == 5 { 25 } else if level == 7 or level == 8 { 30 } else { 20 }

job_windows : U64 -> U64
job_windows = |level| if level == 1 { 200 } else if level == 2 { 0 } else if level == 3 { 200 } else if level == 4 { 300 } else if level == 5 { 400 } else if level == 6 { 500 } else if level == 7 { 500 } else { 600 }

## Budget in dollars; a heater costs a dollar per 10 BTU/h, so the exact
## size always fits with shrinking slack.
job_budget : U64 -> U64
job_budget = |level| if level == 1 { 650 } else if level == 2 { 750 } else if level == 3 { 950 } else if level == 4 { 1150 } else if level == 5 { 1350 } else if level == 6 { 1550 } else if level == 7 { 1950 } else { 3800 }

## The job room as a calculator model, so the game load is exactly the
## calculator load for the same inputs.
job_model : U64 -> Model
job_model = |level| { ..init(0),
    length: job_length(level),
    width: job_width(level),
    height: job_height(level),
    insulation: job_insulation(level),
    delta: job_delta(level),
    windows: job_windows(level),
}

job_load : U64 -> U64
job_load = |level| load(job_model(level))

## The exact buy: the smallest standard size that covers the load. Every
## job load is under the largest size, so the fallback never fires.
job_answer : U64 -> U64
job_answer = |level| match size_for(job_load(level)) {
    Ok(s) => s
    Err(TooBig) => 36000
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    if m.game_status == 0 or !m.has_prev {
        refuse(m, "Nothing to undo. Undo takes back one game move.")
    } else {
        back = { ..m,
            game_level: m.prev_level,
            game_score: m.prev_score,
            game_lives: m.prev_lives,
            game_tries: m.prev_tries,
            game_pick: m.prev_pick,
            game_hints: m.prev_hints,
            game_streak: m.prev_streak,
            game_status: m.prev_status,
            has_prev: Bool.False,
            ok: Bool.True,
            message: "Undid the last move.",
        }
        { ..back, message: "Undid the last move. ${score_text(back)}" }
    }
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 5000,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Job 1/8: buy the smallest heater that covers the load - no cold room, no waste. + / - steps the size, buy commits it.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        refuse(model, "Type play or next on its own to start a campaign.")
    } else if model.game_status == 1 {
        refuse(model, "Finish job ${model.game_level.to_str()}/8 first: buy, hint, undo, or quit. Next restarts after a win or loss.")
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    refuse(m, "No game running. Type play to start the 8-job challenge.")
} else {
    { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 5000,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

## The next standard size up, or the same size at the top of the list.
size_up : U64 -> U64
size_up = |pick| match List.first(List.keep_if(sizes, |s| s > pick)) {
    Ok(s) => s
    Err(_) => pick
}

## The next standard size down, or the same size at the bottom.
size_down : U64 -> U64
size_down = |pick| List.fold(sizes, pick, |acc, s| if s < pick { s } else { acc })

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        refuse(model, "Type play first, then + / - steps your heater size.")
    } else {
        pick = if up { size_up(model.game_pick) } else { size_down(model.game_pick) }
        if pick == model.game_pick {
            refuse(model, "Pick stays at ${model.game_pick.to_str()} BTU/h; sizes run from 5000 to 36000 BTU/h.")
        } else {
            cost = pick / 10
            budget = job_budget(model.game_level)
            warning = if cost > budget { " Warning: that is over the $${budget.to_str()} budget." } else { "" }
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} BTU/h = $${cost.to_str()} (budget $${budget.to_str()}). Buy to commit.${warning}",
            }
        }
    }
}

hint_text : Model, U64 -> Str
hint_text = |m, which| {
    level = m.game_level
    room = job_model(level)
    cubic = (volume(room) + 5000) / 10000
    if which == 1 {
        "Hint 1/3: the room is ${hundredths(cubic)} m3 and ${job_insulation(level)} insulation is ${rate(job_insulation(level)).to_str()} BTU/h per m3 at 20 C."
    } else if which == 2 {
        "Hint 2/3: the room part is ${room_load(room).to_str()} BTU/h and the windows add ${window_load(room).to_str()} BTU/h."
    } else {
        "Hint 3/3: add the parts, then buy the smallest listed size that is at least the total."
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        refuse(model, "Type hint on its own.")
    } else if model.game_status != 1 {
        refuse(model, "Type play first; hints belong to a running job.")
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "${hint_text(model, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "${hint_text(model, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_buy : Model, List(Str) -> Model
handle_buy = |model, words| {
    if model.game_status != 1 {
        refuse(model, "Type play to start a job, then buy the exact heater size.")
    } else if List.len(words) > 2 {
        refuse(model, "Buy a standard size: buy <btu>, or + / - then buy.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { whole(Commands.arg(words, 1), 5) ?? 0 }
        if !List.any(sizes, |s| s == pick) {
            refuse(model, "Buy a standard size (5000 to 36000 BTU/h): buy <btu>, or + / - then buy. That try was not used.")
        } else {
            settle_buy(save_prev(model), pick)
        }
    }
}

settle_buy : Model, U64 -> Model
settle_buy = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    needed = job_load(level)
    if pick == exact {
        award = 100 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} BTU/h covers the ${needed.to_str()} BTU/h load for $${(exact / 10).to_str()}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 5000,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} BTU/h covers the ${needed.to_str()} BTU/h load for $${(exact / 10).to_str()}! +${award.to_str()} points. The next room is bigger; check its budget and pick.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too small: ${pick.to_str()} BTU/h is ${(needed - pick).to_str()} BTU/h short of the ${needed.to_str()} BTU/h load - the room stays cold."
        } else {
            "Too big: ${pick.to_str()} BTU/h overshoots the ${needed.to_str()} BTU/h load; $${((pick - exact) / 10).to_str()} wasted over the ${exact.to_str()} BTU/h size."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            danger = if tries == 1 and model.game_lives == 1 {
                " DANGER: last try and last life - a miss ends the campaign!"
            } else if tries == 1 {
                " DANGER: last try on this job - a miss costs a life."
            } else {
                ""
            }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Step with + / - or buy a new size.${danger}",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            danger = if lives == 1 { " DANGER: one life left." } else { "" }
            { ..model,
                game_pick: 5000,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact size was ${exact.to_str()} BTU/h. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.${danger}",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact size was ${exact.to_str()} BTU/h. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        level = m.game_level
        cost = m.game_pick / 10
        budget = job_budget(level)
        head = [
            "Job ${level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            "Room ${hundredths(job_length(level))} x ${hundredths(job_width(level))} x ${hundredths(job_height(level))} m - ${job_insulation(level)} - delta ${job_delta(level).to_str()} C - windows ${hundredths(job_windows(level))} m2",
            "Rule: ${rate(job_insulation(level)).to_str()} BTU/h per m3 at 20 C; windows 120/m2; scale by delta/20.",
            "Sizes: 5000 6000 8000 10000 12000 14000 18000 24000 30000 36000",
            "Budget $${budget.to_str()}. Pick: ${m.game_pick.to_str()} BTU/h = $${cost.to_str()}. Buy the exact size!",
        ]
        warned = if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try and last life - a miss ends the campaign!")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else {
            head
        }
        if cost > budget {
            List.append(warned, "Warning: your pick is over budget - step down with - first.")
        } else {
            warned
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 jobs - buy the smallest heater that covers each load.",
            "Type play to start. Calculator: room 5 4 2.6",
        ]
    }
}

## What every host shows: game status, then the calculator rows
## (suppressed mid-job so a stale result cannot answer the job), then the
## button row the default-controls deck, text box and terminal all drive.
display_lines : Model -> List(Str)
display_lines = |m| {
    rows = if m.game_status == 1 { [] } else { lines(m) }
    List.append(List.concat(game_lines(m), rows), button_row)
}

lines : Model -> List(Str)
lines = |model| {
    settings = [
        "Insulation: ${model.insulation} (${rate(model.insulation).to_str()} BTU/h per m3 at 20 C)",
        "Design difference: ${model.delta.to_str()} C",
        "Windows: ${hundredths(model.windows)} m2, adds ${window_load(model).to_str()} BTU/h",
    ]
    if model.length == 0 {
        List.prepend(settings, "Room: not entered yet")
    } else {
        total = load(model)
        cubic = (volume(model) + 5000) / 10000
        room = "Room: ${hundredths(model.length)} x ${hundredths(model.width)} x ${hundredths(model.height)} m, ${hundredths(cubic)} m3"
        size_line = match size_for(total) {
            Ok(s) => "Equipment size: ${s.to_str()} BTU/h"
            Err(TooBig) => "Equipment size: over 36000 BTU/h, so split the load across units"
        }
        heat = "Heating load: ${total.to_str()} BTU/h (${watts(total).to_str()} W)"
        List.concat(List.prepend(settings, room), [heat, size_line])
    }
}

## Hundredths as a decimal with the trailing zeros of the fraction dropped.
hundredths : U64 -> Str
hundredths = |value| {
    whole_part = value / 100
    cents = value % 100
    if cents == 0 {
        whole_part.to_str()
    } else if cents % 10 == 0 {
        "${whole_part.to_str()}.${(cents / 10).to_str()}"
    } else if cents < 10 {
        "${whole_part.to_str()}.0${cents.to_str()}"
    } else {
        "${whole_part.to_str()}.${cents.to_str()}"
    }
}

## Legacy snapshots stay exactly
## `btu <length> <width> <height> <insulation> <delta> <windows>` in metres,
## degrees and square metres, with dashes for a room not entered yet. A
## running or finished campaign appends one "game ..." record carrying the
## score, lives, tries, pick, hints, streak, status and the one-step undo
## state, so host saves restore the whole game additively.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str), U64 -> Bool
game_valid = |words, start| {
    level = Portions.amount(Commands.arg(words, start + 1), 0)
    score = Portions.amount(Commands.arg(words, start + 2), 0)
    lives = Portions.amount(Commands.arg(words, start + 3), 0)
    tries = Portions.amount(Commands.arg(words, start + 4), 0)
    pick = Portions.amount(Commands.arg(words, start + 5), 0)
    hints = Portions.amount(Commands.arg(words, start + 6), 0)
    streak = Portions.amount(Commands.arg(words, start + 7), 0)
    status = Portions.amount(Commands.arg(words, start + 8), 0)
    List.len(words) == start + 18
        and Commands.arg(words, start) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and List.any(sizes, |s| s == pick)
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, start + 9), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, start + 11), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 12), 0) <= 3
        and List.any(sizes, |s| s == Portions.amount(Commands.arg(words, start + 13), 0))
        and Portions.amount(Commands.arg(words, start + 14), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 15), 0) <= 8
        and Portions.amount(Commands.arg(words, start + 16), 0) <= 3
        and Portions.amount(Commands.arg(words, start + 17), 0) <= 1
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or level == 8)
        and (status != 3 or (lives == 0 and tries == 0))
}

with_game : Model, List(Str), U64 -> Model
with_game = |m, words, start| {
    applied = { ..m,
        game_level: Portions.amount(Commands.arg(words, start + 1), 0),
        game_score: Portions.amount(Commands.arg(words, start + 2), 0),
        game_lives: Portions.amount(Commands.arg(words, start + 3), 0),
        game_tries: Portions.amount(Commands.arg(words, start + 4), 0),
        game_pick: Portions.amount(Commands.arg(words, start + 5), 0),
        game_hints: Portions.amount(Commands.arg(words, start + 6), 0),
        game_streak: Portions.amount(Commands.arg(words, start + 7), 0),
        game_status: Portions.amount(Commands.arg(words, start + 8), 0),
        prev_level: Portions.amount(Commands.arg(words, start + 9), 0),
        prev_score: Portions.amount(Commands.arg(words, start + 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, start + 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, start + 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, start + 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, start + 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, start + 15), 0),
        prev_status: Portions.amount(Commands.arg(words, start + 16), 0),
        has_prev: Portions.amount(Commands.arg(words, start + 17), 0) == 1,
        ok: Bool.True,
        message: "",
    }
    { ..applied, message: score_text(applied) }
}

snapshot : Model -> Str
snapshot = |m| {
    l = if m.length == 0 { "-" } else { hundredths(m.length) }
    w = if m.length == 0 { "-" } else { hundredths(m.width) }
    h = if m.length == 0 { "-" } else { hundredths(m.height) }
    base = "btu ${l} ${w} ${h} ${m.insulation} ${m.delta.to_str()} ${hundredths(m.windows)}"
    if m.game_status == 0 {
        base
    } else {
        "${base} ${game_text(m)}"
    }
}

## Restore replays the calculator fields through the same commands a
## person types, so it accepts exactly what those commands accept, then
## reattaches a validated game record when one is present. Anything else,
## including a corrupt game record, restores fresh.
restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, " ")
    if (List.len(parts) != 7 and List.len(parts) != 25) or (List.first(parts) ?? "") != "btu" {
        init(0)
    } else {
        field = |i| List.get(parts, i) ?? ""
        s1 = apply(init(0), ["insulation", field(4)])
        s2 = if s1.ok { apply(s1, ["delta", field(5)]) } else { s1 }
        s3 = if s2.ok { apply(s2, ["windows", field(6)]) } else { s2 }
        s4 = if !s3.ok or field(1) == "-" { s3 } else { apply(s3, ["room", field(1), field(2), field(3)]) }
        if List.len(parts) == 25 {
            if s4.ok and game_valid(parts, 7) {
                restored = with_game(s4, parts, 7)
                if snapshot(restored) == text { restored } else { init(0) }
            } else {
                init(0)
            }
        } else if s4.ok and snapshot(s4) == text {
            s4
        } else {
            init(0)
        }
    }
}

## Oracle: the issue's worked example by hand. 5 x 4 x 2.6 m is 52 m3; at
## 100 BTU/h per m3 that is 5,200 BTU/h, 5,200 x 0.29307107 = 1,523.97 W,
## and the next standard size up is 6,000 BTU/h.
expect lines(example(init(0))) == [
    "Room: 5 x 4 x 2.6 m, 52 m3",
    "Insulation: standard (100 BTU/h per m3 at 20 C)",
    "Design difference: 20 C",
    "Windows: 0 m2, adds 0 BTU/h",
    "Heating load: 5200 BTU/h (1524 W)",
    "Equipment size: 6000 BTU/h",
]
expect example(init(0)).message == "Heating load: 5200 BTU/h."
## Poor insulation at a 30 C difference with 3.5 m2 of windows:
## 52 x 130 x 30 / 20 = 10,140, plus 3.5 x 120 x 30 / 20 = 630, is 10,770.
expect {
    m = List.fold(["room 5 4 2.6", "insulation poor", "delta 30", "windows 3.5"], init(0), |s, line| update(s, 1, line))
    lines(m) == [
        "Room: 5 x 4 x 2.6 m, 52 m3",
        "Insulation: poor (130 BTU/h per m3 at 20 C)",
        "Design difference: 30 C",
        "Windows: 3.5 m2, adds 630 BTU/h",
        "Heating load: 10770 BTU/h (3156 W)",
        "Equipment size: 12000 BTU/h",
    ]
}
## Good insulation in a small room: 3 x 3 x 2.4 = 21.6 m3, x 80 = 1,728.
expect load(update(update(init(0), 1, "room 3 3 2.4"), 1, "insulation good")) == 1728
## A load exactly on a size uses that size; a very large room needs more
## than one unit.
expect size_for(6000) == Ok(6000)
expect size_for(6001) == Ok(8000)
expect size_for(36001) == Err(TooBig)
expect Str.contains(Str.join_with(lines(update(init(0), 1, "room 20 15 4")), "\n"), "split the load")
## Before a room is entered there is no load to show.
expect List.first(lines(init(0))) == Ok("Room: not entered yet")
## Typed errors leave the state as it was.
expect {
    m = example(init(0))
    bad = update(m, 1, "room 0.4 4 2.6")
    !bad.ok and bad.length == 500
}
expect !update(init(0), 1, "room 5 4 10.01").ok
expect !update(init(0), 1, "room 5 4 1.49").ok
expect update(init(0), 1, "room 50 50 10").ok
expect !update(init(0), 1, "room 5 4").ok
expect !update(init(0), 1, "room 5 four 2.6").ok
expect !update(init(0), 1, "insulation great").ok
expect !update(init(0), 1, "delta 0").ok
expect !update(init(0), 1, "delta 61").ok
expect update(init(0), 1, "delta 60").delta == 60
expect !update(init(0), 1, "windows 100.01").ok
expect !update(init(0), 1, "windows -1").ok
expect update(init(0), 1, "windows 0").ok
expect !update(init(0), 1, "").ok
## Snapshot and restore round-trip exactly; anything else restores fresh.
expect {
    m = List.fold(["room 4.25 3.1 2.45", "insulation good", "delta 35", "windows 2.05"], init(0), |s, line| update(s, 1, line))
    restore(snapshot(m)) == m
}
expect snapshot(init(0)) == "btu - - - standard 20 0"
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("btu 5 4 2.6 standard 20 0.0") == init(0)
expect restore("btu 5 4 2.6 nice 20 0") == init(0)
expect Str.contains(view(example(init(0))), "BTU")

## Game oracle: the eight jobs escalate and their exact sizes are stable.
## Loads by hand: 4400, 5200, 7260, 8550, 11100, 13340, 16650, 32670.
expect [job_load(1), job_load(2), job_load(3), job_load(4), job_load(5), job_load(6), job_load(7), job_load(8)] == [4400, 5200, 7260, 8550, 11100, 13340, 16650, 32670]
expect [job_answer(1), job_answer(2), job_answer(3), job_answer(4), job_answer(5), job_answer(6), job_answer(7), job_answer(8)] == [5000, 6000, 8000, 10000, 12000, 14000, 18000, 36000]

## Game oracle: a clean playthrough wins the campaign, then next restarts.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "buy 5000")
    m3 = update(m2, 1, "buy 6000")
    m4 = update(m3, 1, "buy 8000")
    m5 = update(m4, 1, "buy 10000")
    m6 = update(m5, 1, "buy 12000")
    m7 = update(m6, 1, "buy 14000")
    m8 = update(m7, 1, "buy 18000")
    won = update(m8, 1, "buy 36000")
    again = update(won, 1, "next")
    m1.game_status == 1 and m1.game_level == 1 and m2.game_score == 150
        and won.game_status == 2 and won.game_score == 4280 and won.game_streak == 8
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(m1), "[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(view(init(0)), "[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]")
        and Str.contains(stdio_view(m1), "Job 1/8")
        and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and again.game_lives == 3
}

## Game oracle: nine oversized buys burn three lives and lose, with a
## DANGER warning on the last try; next retries fresh.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "buy 6000")
    m2 = update(m1, 1, "buy 6000")
    m3 = update(m2, 1, "buy 6000")
    m4 = update(m3, 1, "buy 6000")
    m5 = update(m4, 1, "buy 6000")
    m6 = update(m5, 1, "buy 6000")
    m7 = update(m6, 1, "buy 6000")
    m8 = update(m7, 1, "buy 6000")
    lost = update(m8, 1, "buy 6000")
    retry = update(lost, 1, "next")
    Str.contains(m1.message, "Too big") and Str.contains(m1.message, "$100 wasted")
        and m2.game_tries == 1 and Str.contains(view(m2), "DANGER: last try")
        and Str.contains(m2.message, "DANGER: last try")
        and m3.game_lives == 2 and m3.game_tries == 3 and m3.game_level == 1
        and m8.game_tries == 1 and m8.game_lives == 1
        and Str.contains(view(m8), "DANGER: last try and last life")
        and lost.game_status == 3 and lost.game_lives == 0 and lost.game_score == 0
        and Str.contains(view(lost), "GAME OVER")
        and retry.game_status == 1 and retry.game_lives == 3 and retry.game_score == 0
}

## Game oracle: key/word aliases, +/- pick then buy, hint, one-step undo,
## bare-number buy, refused next mid-job, invalid buys spend no try, and
## an undersized buy reports the exact shortfall.
expect {
    m1 = update(init(0), 1, "start")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "w")
    m4 = update(m3, 1, "down")
    m5 = update(m4, 1, "d")
    m6 = update(m5, 1, "left")
    m7 = update(m6, 1, "hint")
    m8 = update(m7, 1, "undo")
    m9 = update(m8, 1, "guess 6000")
    m10 = update(m9, 1, "undo")
    bad = update(m10, 1, "buy 7000")
    bad2 = update(m10, 1, "buy abc")
    refused = update(m10, 1, "next")
    done = update(m10, 1, "5000")
    small = update(done, 1, "buy 5000")
    m2.game_pick == 6000 and m6.game_pick == 6000
        and m7.game_hints == 1 and Str.contains(m7.message, "41.6 m3")
        and m8.game_hints == 0 and m8.game_pick == 6000
        and m9.game_tries == 2 and Str.contains(m9.message, "Too big")
        and m10.game_tries == 3 and m10.game_score == 0
        and !bad.ok and bad.game_tries == 3 and !bad2.ok and bad2.game_tries == 3
        and !refused.ok and refused.game_level == 1
        and done.game_level == 2 and done.game_score == 150
        and small.game_tries == 2 and Str.contains(small.message, "Too small")
        and Str.contains(small.message, "200 BTU/h short")
}

## Game oracle: +/- then buy commits the pick; hints cap at three and
## shave the award (100 + 50 for the spare tries - 45 = 105).
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "+")
    m3 = update(m2, 1, "-")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "hint")
    m6 = update(m5, 1, "hint")
    m7 = update(m6, 1, "hint")
    done = update(m7, 1, "buy")
    m2.game_pick == 6000 and m3.game_pick == 5000
        and Str.contains(m5.message, "4160 BTU/h")
        and Str.contains(m5.message, "240 BTU/h")
        and m7.game_hints == 3 and Str.contains(m7.message, "No hints left")
        and done.game_level == 2 and done.game_score == 105
}

## Game oracle: the calculator is paused mid-job (example included), quit
## hands it back, and an over-budget pick warns before buying.
expect {
    m1 = update(init(0), 1, "play")
    paused = update(m1, 1, "room 5 4 2.6")
    ex = update(m1, 1, "example")
    big = update(m1, 1, "buy 36000")
    quit = update(m1, 1, "quit")
    calc = update(quit, 1, "room 5 4 2.6")
    !paused.ok and paused.game_status == 1 and paused.length == 0
        and !ex.ok and ex.game_status == 1
        and Str.contains(view(big), "Warning: your pick is over budget")
        and quit.game_status == 0 and snapshot(quit) == "btu - - - standard 20 0"
        and calc.ok and load(calc) == 5200
        and Str.contains(update(quit, 1, "score").message, "No game running")
}

## Game oracle: snapshot round-trips game-only and calculator+game states
## (undo state included); corrupt game records fall back cleanly and the
## legacy 7-field snapshot still restores exactly.
expect {
    g1 = update(example(init(0)), 1, "play")
    g2 = update(g1, 1, "buy 6000")
    g_snap = snapshot(g2)
    g_back = restore(g_snap)
    h1 = update(init(0), 1, "play")
    h2 = update(h1, 1, "buy 6000")
    h3 = update(h2, 1, "hint")
    h_snap = snapshot(h3)
    h_back = restore(h_snap)
    h_undone = update(h_back, 1, "undo")
    legacy = restore("btu 4.25 3.1 2.45 good 35 2.05")
    Str.starts_with(g_snap, "btu 5 4 2.6 standard 20 0 game 1 ")
        and snapshot(g_back) == g_snap and g_back.game_tries == 2 and g_back.length == 500
        and Str.starts_with(h_snap, "btu - - - standard 20 0 game 1 ")
        and snapshot(h_back) == h_snap
        and h_back.game_hints == 1 and h_undone.game_hints == 0 and h_undone.game_tries == 2
        and restore("btu - - - standard 20 0 game 9 0 3 3 5000 0 0 1 0 0 0 0 5000 0 0 0 0") == init(0)
        and restore("btu - - - standard 20 0 game 1 0 3 3 7000 0 0 1 0 0 0 0 5000 0 0 0 0") == init(0)
        and legacy.game_status == 0 and legacy.length == 425
        and snapshot(legacy) == "btu 4.25 3.1 2.45 good 35 2.05"
        and restore("btu 5 4 2.6 standard 20 0") == example(init(0))
}
