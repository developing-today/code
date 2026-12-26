import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText

## Wallpaper roll estimator.
##
## Rolls come from two independent readings of the same wall:
##
## - the strip reading cuts vertical drops, ceil(wall length / roll width),
##   each as tall as the wall plus one pattern repeat so seams match, and
##   divides that strip length by the roll length;
## - the area reading divides the wall area left after opening deductions
##   by the roll area.
##
## The plan buys the larger of the two, so dropped openings never claim
## fewer rolls than the strips still demand. Every input is a fixed-point
## integer, so no step passes through floating point.
##
## Arcade pass: `challenge` deals 5 escalating rooms (wall, roll, repeat
## and openings as the calculator models them); `answer <rolls>` must name
## the exact whole rolls the plan above buys. The calculator and the
## legacy snapshot are untouched while no challenge is active.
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

Model : {
    length : U64,
    height : U64,
    width : U64,
    roll : U64,
    repeat : U64,
    openings : U64,
    message : Str,
    ok : Bool,
    ch_active : Bool,
    ch_set : U64,
    ch_round : U64,
    ch_score : U64,
    ch_banked : U64,
    ch_lives : U64,
    ch_done : Bool,
    ch_won : Bool,
    ch_hinted : Bool,
    ch_correct : U64,
    ch_guess : U64,
    ch_seed : U64,
    ch_debt : U64,
}

## One challenge room, in the calculator's hundredths fixed point.
ChRoom : {
    length : U64,
    height : U64,
    width : U64,
    roll : U64,
    repeat : U64,
    openings : U64,
}

title = "Wallpaper Rolls"
app_id = "wallpaper-rolls"
help = "Enter total wall length, wall height, roll width, roll length, pattern repeat and opening area in metres: roll 14 2.4 0.53 10.05 0.53 1.5"

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

## While a room is in play the calculator plan is hidden: a plan entered
## before (or during) the room with the room's own dimensions would
## otherwise read the answer straight off the screen.
panel : Model -> Panel.Data
panel = |model| {
    calc = if model.ch_active and !model.ch_done { [] } else { lines(model) }
    { app_id, title, lines: List.concat(calc, arcade_lines(model)), message: model.message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example, challenge or help")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |seed| {
    length: 0,
    height: 0,
    width: 0,
    roll: 0,
    repeat: 0,
    openings: 0,
    message: help,
    ok: Bool.True,
    ch_active: Bool.False,
    ch_set: 0,
    ch_round: 0,
    ch_score: 0,
    ch_banked: 0,
    ch_lives: 0,
    ch_done: Bool.False,
    ch_won: Bool.False,
    ch_hinted: Bool.False,
    ch_correct: 0,
    ch_guess: 1,
    ch_seed: seed % 1000000,
    ch_debt: 0,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Measure every length in metres and opening area in square metres. Use 0 for an unpatterned or unbroken wall. ${help} Arcade: challenge starts 5 rooms; answer <rolls> (or just <rolls> during a room) the exact rolls to buy, or adjust the guess with up/down/up5/down5 and submit; hint (-25), next or again after a win/lose; again or challenge mid-set restarts the same set. The calculator is locked while a room is in play.", { reset: init, example, apply })

example : Model -> Model
example = |model|
    if model.ch_active and !model.ch_done {
        { ..model, ok: Bool.False, message: "Calculator locked while a room is in play - work the room out, or answer it first. ${ch_prompt(model)}" }
    } else {
        apply(model, ["roll", "14", "2.4", "0.53", "10.05", "0.53", "1.5"])
    }

## Smallest accepted measurement in hundredths: 0.01 m.
smallest = 1
## Largest accepted length in hundredths: 9999.99 m.
largest = 999999
## Largest accepted pattern repeat in hundredths: 1000.00 m.
largest_repeat = 100000

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" or cmd == "answer" or cmd == "hint" or cmd == "next" or cmd == "again" or cmd == "up" or cmd == "down" or cmd == "up5" or cmd == "down5" or cmd == "submit" {
        apply_challenge(model, words)
    } else if model.ch_active and !model.ch_done and List.len(words) == 1 and Portions.amount(cmd, 0) != Portions.invalid {
        ch_answer(model, ["answer", cmd])
    } else if model.ch_active and !model.ch_done {
        ## No calculator oracle (and no silent unknown command) mid-room:
        ## every rejection is free and leaves score, lives and guess alone.
        { ..model, ok: Bool.False, message: "Calculator locked while a room is in play - answer <rolls>, adjust with up/down/up5/down5 then submit, or hint (-25). ${ch_prompt(model)}" }
    } else {
        apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    length = Portions.amount(Commands.arg(words, 1), 2)
    height = Portions.amount(Commands.arg(words, 2), 2)
    width = Portions.amount(Commands.arg(words, 3), 2)
    roll = Portions.amount(Commands.arg(words, 4), 2)
    repeat = Portions.amount(Commands.arg(words, 5), 2)
    openings = Portions.amount(Commands.arg(words, 6), 2)
    bad = Portions.invalid
    shape = Commands.arg(words, 0)
    if shape != "roll" or List.len(words) != 7 {
        { ..model, ok: Bool.False, message: help }
    } else if length == bad or height == bad or width == bad or roll == bad {
        { ..model, ok: Bool.False, message: "Use lengths from 0.01 to 9999.99 with at most two decimal places." }
    } else if repeat == bad or openings == bad {
        { ..model, ok: Bool.False, message: "Use a repeat and opening area from 0 to 9999.99 with at most two decimal places." }
    } else if length < smallest or height < smallest or width < smallest or roll < smallest {
        { ..model, ok: Bool.False, message: "Wall length, wall height, roll width and roll length must each be at least 0.01." }
    } else if length > largest or height > largest or width > largest or roll > largest {
        { ..model, ok: Bool.False, message: "Use lengths from 0.01 to 9999.99 with at most two decimal places." }
    } else if repeat > largest_repeat {
        { ..model, ok: Bool.False, message: "Use a pattern repeat from 0 to 1000.00." }
    } else if openings > largest {
        { ..model, ok: Bool.False, message: "Use an opening area from 0 to 9999.99 square metres." }
    } else {
        wall = length * height
        opened = openings * 100
        if opened >= wall {
            { ..model, ok: Bool.False, message: "Openings must be smaller than the wall area." }
        } else {
            {
                ..model,
                length,
                height,
                width,
                roll,
                repeat,
                openings,
                ok: Bool.True,
                message: "Strips and area agree on whole rolls; the larger count is bought.",
            }
        }
    }
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

## Square centimetres shown as square metres to two decimal places,
## rounding half up on the third decimal.
area_text : U64 -> Str
area_text = |cm2| hundredths((cm2 + 50) / 100)

ceil_div : U64, U64 -> U64
ceil_div = |total, step| (total + step - 1) / step

## Rolls from the strip reading: drops of roll width, each one pattern
## repeat taller than the wall, divided by the roll length.
strip_rolls : U64, U64, U64, U64, U64 -> U64
strip_rolls = |length, height, width, roll, repeat| {
    drops = ceil_div(length, width)
    strip = drops * (height + repeat)
    ceil_div(strip, roll)
}

## Rolls from the area reading: wall area minus deductions, divided by
## the roll area.
area_rolls : U64, U64, U64, U64, U64 -> U64
area_rolls = |length, height, width, roll, openings| {
    wall = length * height
    roll_area = roll * width
    ceil_div(wall - openings * 100, roll_area)
}

plan : Model -> [TooMany, Planned(U64)]
plan = |m| {
    strips = strip_rolls(m.length, m.height, m.width, m.roll, m.repeat)
    area = area_rolls(m.length, m.height, m.width, m.roll, m.openings)
    rolls = if strips > area { strips } else { area }
    if rolls > 1000000 {
        TooMany
    } else {
        Planned(rolls)
    }
}

lines : Model -> List(Str)
lines = |m| {
    if !m.ok {
        []
    } else if m.width == 0 {
        []
    } else {
        match plan(m) {
            TooMany => ["This plan needs more than a million rolls; check the roll size."]
            Planned(rolls) => {
                covered = m.length * m.height - m.openings * 100
                available = rolls * (m.roll * m.width)
                buy = if rolls == 1 { "Buy 1 roll" } else { "Buy ${rolls.to_str()} rolls" }
                [
                    buy,
                    "Drops: ${ceil_div(m.length, m.width).to_str()} at ${hundredths(m.height + m.repeat)} m",
                    "Covered area: ${area_text(covered)} sq m",
                    "Roll coverage: ${area_text(available)} sq m",
                    "Left over: ${area_text(available - covered)} sq m",
                ]
            }
        }
    }
}

## Arcade challenge: 5 escalating rooms. Set 1 runs a plain wall, then a
## pattern repeat, a wider roll with openings, and two long walls; the
## answers by the plan's own max(strip, area) reading are 5, 6, 8, 11, 15
## rolls. Later sets lengthen every wall by 0.53 m, raise it by 0.05 m
## and add 0.25 sq m of openings per set, so `next` rooms need more rolls.
## The init seed shifts every wall by a further 0-3 of those length/height
## steps (seed 0 is the canonical set above), so a fresh seat does not
## deal the memorised rooms; the seed rides in the challenge snapshot.
ch_params : U64, U64, U64 -> ChRoom
ch_params = |set, round, seed| {
    tier = if set == 0 { 0 } else { set - 1 }
    grow = tier + seed % 4
    base = match round {
        0 => { length: 1060, height: 240, width: 53, roll: 1005, repeat: 0, openings: 0 }
        1 => { length: 1060, height: 240, width: 53, roll: 1005, repeat: 53, openings: 0 }
        2 => { length: 1540, height: 260, width: 70, roll: 1000, repeat: 64, openings: 200 }
        3 => { length: 1855, height: 270, width: 53, roll: 1005, repeat: 32, openings: 320 }
        _ => { length: 2120, height: 300, width: 53, roll: 1005, repeat: 53, openings: 450 }
    }
    {
        ..base,
        length: base.length + grow * 53,
        height: base.height + grow * 5,
        openings: base.openings + tier * 25,
    }
}

## Exact rolls to buy for a room: the calculator's larger reading.
ch_answer_for : ChRoom -> U64
ch_answer_for = |r| {
    strips = strip_rolls(r.length, r.height, r.width, r.roll, r.repeat)
    areas = area_rolls(r.length, r.height, r.width, r.roll, r.openings)
    if strips > areas { strips } else { areas }
}

## Correct answers earn 100 plus a 20-per-room escalation bonus, so a
## clean set scores 100 + 120 + 140 + 160 + 180 = 700.
ch_points : U64 -> U64
ch_points = |round| 100 + round * 20

ch_grade : U64 -> Str
ch_grade = |score|
    if score >= 650 { "S" } else if score >= 550 { "A" } else if score >= 450 { "B" } else if score >= 350 { "C" } else { "D" }

ch_prompt : Model -> Str
ch_prompt = |m|
    if m.ch_done and m.ch_won {
        "YOU WIN! All 5 rooms cleared. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}. Type next or again for a harder set (score banks)."
    } else if m.ch_done {
        "GAME OVER - out of lives. Score: ${m.ch_score.to_str()} Grade: D. Type next or again for a harder set (score banks)."
    } else {
        r = ch_params(m.ch_set, m.ch_round, m.ch_seed)
        "Room ${(m.ch_round + 1).to_str()}/5: wall ${hundredths(r.length)} m long x ${hundredths(r.height)} m high, rolls ${hundredths(r.width)} m wide x ${hundredths(r.roll)} m long, pattern repeat ${hundredths(r.repeat)} m, openings ${hundredths(r.openings)} sq m. Enter answer <rolls>, or adjust Guess: ${m.ch_guess.to_str()} rolls with up/down/up5/down5 and submit."
    }

## Hint intermediate: the strip total and the two areas, before either
## reading is divided into whole rolls.
ch_hint_text : Model -> Str
ch_hint_text = |m| {
    r = ch_params(m.ch_set, m.ch_round, m.ch_seed)
    drops = ceil_div(r.length, r.width)
    strip_total = drops * (r.height + r.repeat)
    covered = r.length * r.height - r.openings * 100
    "strips: ${drops.to_str()} drops at ${hundredths(r.height + r.repeat)} m = ${hundredths(strip_total)} m of strip; area: ${area_text(covered)} sq m to cover, ${area_text(r.roll * r.width)} sq m per roll. Buy the larger reading in whole rolls."
}

## Declared buttons, verbatim commands, state-aware: every button shown
## is live in that state, and a room can be played button-only by
## adjusting the guess and submitting it. The same commands work typed
## in the text box / terminal.
ch_buttons : Model -> Str
ch_buttons = |m|
    if m.ch_active and !m.ch_done {
        hint_btn = if m.ch_hinted { "" } else { " [hint]" }
        "Buttons: [down5] [down] [up] [up5] [submit]${hint_btn} [help]"
    } else if m.ch_active {
        "Buttons: [next] [example] [help] [reset]"
    } else if m.width == 0 {
        "Buttons: [challenge] [example] [help]"
    } else {
        "Buttons: [challenge] [example] [help] [reset]"
    }

arcade_lines : Model -> List(Str)
arcade_lines = |m| {
    goal = "GOAL: clear 5 rooms - work out the exact whole rolls to buy for each wall. 3 lives; harder rooms earn a bigger bonus. Grade: S at 650, A 550, B 450, C 350."
    if m.ch_active {
        status = "Challenge set ${m.ch_set.to_str()} - Room ${(if m.ch_round >= 5 { 5 } else { m.ch_round + 1 }).to_str()}/5  Score: ${m.ch_score.to_str()}  Banked: ${m.ch_banked.to_str()}  Lives: ${m.ch_lives.to_str()}  Guess: ${m.ch_guess.to_str()}"
        grade = "Grade pace: S 650+  A 550+  B 450+  C 350+  D below - win all 5 rooms to bank the grade."
        life_danger = if !m.ch_done and m.ch_lives == 1 { ["DANGER: 1 life left!"] } else { [] }
        pace_danger = if !m.ch_done and m.ch_round == 4 and m.ch_score + ch_points(4) - m.ch_debt < 650 { ["DANGER: final room - below win pace for an S grade (650 out of reach)."] } else { [] }
        danger = List.concat(life_danger, pace_danger)
        hint_line = if m.ch_hinted and !m.ch_done { ["Hint: ${ch_hint_text(m)}"] } else { [] }
        List.concat([goal, status, grade, ch_prompt(m)], List.concat(danger, List.concat(hint_line, [ch_buttons(m)])))
    } else {
        [goal, ch_buttons(m)]
    }
}

ch_start : Model, U64, U64 -> Model
ch_start = |model, set, banked| {
    started = {
        ..model,
        ok: Bool.True,
        ch_active: Bool.True,
        ch_set: set,
        ch_round: 0,
        ch_score: 0,
        ch_banked: banked,
        ch_lives: 3,
        ch_done: Bool.False,
        ch_won: Bool.False,
        ch_hinted: Bool.False,
        ch_correct: 0,
        ch_guess: 1,
        ch_debt: 0,
        message: "",
    }
    { ..started, message: "Challenge started! ${ch_prompt(started)}" }
}

## Next harder set, capped so a snapshot always restores the set in play.
ch_next_set : U64 -> U64
ch_next_set = |set| if set >= 999 { 999 } else { set + 1 }

apply_challenge : Model, List(Str) -> Model
apply_challenge = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type challenge to start the 5-room wallpaper challenge." }
        } else if model.ch_active and model.ch_done {
            ## Refuse rather than discard an unbanked score or drop back
            ## to the easy set and farm it against a banked total.
            { ..model, ok: Bool.False, message: "Set finished - type next or again to bank ${model.ch_score.to_str()} and start a harder set, or reset to clear everything." }
        } else if model.ch_active {
            ## Restart preserves the setup: same set, same banked total.
            ch_start(model, model.ch_set, model.ch_banked)
        } else {
            ch_start(model, 1, model.ch_banked)
        }
    } else if cmd == "next" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type next after a win or lose to bank the score and start a harder set." }
        } else if model.ch_active and model.ch_done {
            ch_start(model, ch_next_set(model.ch_set), model.ch_banked + model.ch_score)
        } else {
            { ..model, ok: Bool.False, message: "Finish the current challenge first (or type challenge to start one)." }
        }
    } else if cmd == "again" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type again after a win or lose for a harder set, or to start a challenge." }
        } else if model.ch_active and model.ch_done {
            ch_start(model, ch_next_set(model.ch_set), model.ch_banked + model.ch_score)
        } else if model.ch_active {
            ch_start(model, model.ch_set, model.ch_banked)
        } else {
            ch_start(model, 1, model.ch_banked)
        }
    } else if !model.ch_active or model.ch_done {
        { ..model, ok: Bool.False, message: "No challenge room in play. Type challenge to start, or next after a win/lose." }
    } else if cmd == "hint" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type hint for the strips and area intermediate (-25 points, once per room)." }
        } else {
            ch_hint(model)
        }
    } else if cmd == "submit" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type submit to answer with the current guess of ${model.ch_guess.to_str()} rolls. ${ch_prompt(model)}" }
        } else {
            ch_answer(model, ["answer", model.ch_guess.to_str()])
        }
    } else if cmd == "up" or cmd == "down" or cmd == "up5" or cmd == "down5" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Type ${cmd} alone to adjust the guess. ${ch_prompt(model)}" }
        } else {
            ch_adjust(model, cmd)
        }
    } else {
        ch_answer(model, words)
    }
}

## Adjusting the guess is free and never consumes a life; it clamps at
## 1 and at the largest answer the game accepts, saying so when clamped.
ch_adjust : Model, Str -> Model
ch_adjust = |model, cmd| {
    guess = model.ch_guess
    adjusted =
        if cmd == "up" {
            if guess >= 99999 { 99999 } else { guess + 1 }
        } else if cmd == "up5" {
            if guess >= 99994 { 99999 } else { guess + 5 }
        } else if cmd == "down" {
            if guess <= 1 { 1 } else { guess - 1 }
        } else if guess <= 5 {
            1
        } else {
            guess - 5
        }
    moved = { ..model, ok: Bool.True, ch_guess: adjusted, message: "" }
    if adjusted == guess {
        { ..moved, message: "Guess stays at ${adjusted.to_str()} rolls (limit). ${ch_prompt(moved)}" }
    } else {
        { ..moved, message: "Guess: ${adjusted.to_str()} rolls - submit to answer. ${ch_prompt(moved)}" }
    }
}

## A hint always costs the full 25: any part the current score cannot
## cover (the old floor made the first hint free) becomes debt taken
## from the next correct answer.
ch_hint : Model -> Model
ch_hint = |model|
    if model.ch_hinted {
        { ..model, ok: Bool.True, message: "Hint already used this room (no extra charge). Hint: ${ch_hint_text(model)} ${ch_prompt(model)}" }
    } else if model.ch_score >= 25 {
        score = model.ch_score - 25
        {
            ..model,
            ok: Bool.True,
            ch_score: score,
            ch_hinted: Bool.True,
            message: "Hint (-25): ${ch_hint_text(model)} Score: ${score.to_str()}. ${ch_prompt(model)}",
        }
    } else {
        debt = model.ch_debt + 25 - model.ch_score
        {
            ..model,
            ok: Bool.True,
            ch_score: 0,
            ch_debt: debt,
            ch_hinted: Bool.True,
            message: "Hint (-25 from your next correct answer): ${ch_hint_text(model)} Score: 0, hint debt: ${debt.to_str()}. ${ch_prompt(model)}",
        }
    }

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| {
    guess = Portions.amount(Commands.arg(words, 1), 0)
    if List.len(words) != 2 or guess == 0 or guess > 99999 {
        { ..model, ok: Bool.False, message: "Enter answer <rolls>, e.g. answer 5. ${ch_prompt(model)}" }
    } else {
        want = ch_answer_for(ch_params(model.ch_set, model.ch_round, model.ch_seed))
        if guess == want {
            points = ch_points(model.ch_round)
            earned = points - model.ch_debt
            score = model.ch_score + earned
            debt_note = if model.ch_debt > 0 { " (${points.to_str()} minus ${model.ch_debt.to_str()} hint debt)" } else { "" }
            if model.ch_round >= 4 {
                won_model = {
                    ..model,
                    ok: Bool.True,
                    ch_round: 5,
                    ch_score: score,
                    ch_done: Bool.True,
                    ch_won: Bool.True,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    ch_guess: want,
                    ch_debt: 0,
                    message: "",
                }
                { ..won_model, message: "Correct! +${earned.to_str()} points${debt_note}. ${ch_prompt(won_model)}" }
            } else {
                advanced = {
                    ..model,
                    ok: Bool.True,
                    ch_round: model.ch_round + 1,
                    ch_score: score,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    ch_guess: want,
                    ch_debt: 0,
                    message: "",
                }
                { ..advanced, message: "Correct! +${earned.to_str()} points${debt_note}. Score: ${score.to_str()}. ${ch_prompt(advanced)}" }
            }
        } else {
            lives = if model.ch_lives > 0 { model.ch_lives - 1 } else { 0 }
            direction = if guess > want { "too many rolls" } else { "too few rolls" }
            tried = { ..model, ch_guess: guess }
            if lives == 0 {
                lost = {
                    ..tried,
                    ok: Bool.False,
                    ch_lives: 0,
                    ch_done: Bool.True,
                    ch_won: Bool.False,
                    message: "",
                }
                { ..lost, message: "Wrong - ${direction}. The room needed ${want.to_str()} rolls. ${ch_prompt(lost)}" }
            } else if lives == 1 {
                { ..tried, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. DANGER: 1 life left! ${ch_prompt(tried)}" }
            } else {
                { ..tried, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. Lives left: ${lives.to_str()}. ${ch_prompt(tried)}" }
            }
        }
    }
}

bool_num : Bool -> U64
bool_num = |b| if b { 1 } else { 0 }

## Additive snapshot: the legacy 10-field ch1 form gains guess, seed and
## hint debt. Legacy snapshots still restore (guess 1, seed 0, and a
## floored free hint becomes the debt it should have been); inactive
## snapshots stay byte-identical to the legacy calculator format.
ch_snapshot : Model -> Str
ch_snapshot = |m|
    "ch1 ${m.ch_set.to_str()} ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_banked.to_str()} ${m.ch_lives.to_str()} ${bool_num(m.ch_done).to_str()} ${bool_num(m.ch_won).to_str()} ${bool_num(m.ch_hinted).to_str()} ${m.ch_correct.to_str()} ${m.ch_guess.to_str()} ${m.ch_seed.to_str()} ${m.ch_debt.to_str()}"

snapshot : Model -> Str
snapshot = |m| {
    legacy = if m.width == 0 { "" } else {
        "roll ${hundredths(m.length)} ${hundredths(m.height)} ${hundredths(m.width)} ${hundredths(m.roll)} ${hundredths(m.repeat)} ${hundredths(m.openings)}"
    }
    if !m.ch_active {
        legacy
    } else if Str.is_empty(legacy) {
        ch_snapshot(m)
    } else {
        "${legacy};${ch_snapshot(m)}"
    }
}

apply_ch_snapshot : Model, Str -> Model
apply_ch_snapshot = |base, text| {
    words = Str.split_on(text, " ")
    set = Portions.amount(Commands.arg(words, 1), 0)
    round = Portions.amount(Commands.arg(words, 2), 0)
    score = Portions.amount(Commands.arg(words, 3), 0)
    banked = Portions.amount(Commands.arg(words, 4), 0)
    lives = Portions.amount(Commands.arg(words, 5), 0)
    done = Portions.amount(Commands.arg(words, 6), 0)
    won = Portions.amount(Commands.arg(words, 7), 0)
    hinted = Portions.amount(Commands.arg(words, 8), 0)
    correct = Portions.amount(Commands.arg(words, 9), 0)
    legacy_form = List.len(words) == 10
    guess = if legacy_form { 1 } else { Portions.amount(Commands.arg(words, 10), 0) }
    seed = if legacy_form { 0 } else { Portions.amount(Commands.arg(words, 11), 0) }
    debt = if legacy_form { 0 } else { Portions.amount(Commands.arg(words, 12), 0) }
    ## Reachable-state invariants, computed on capped values so a forged
    ## field cannot overflow the check itself: correct answers advance
    ## the round one-for-one, the score is the rooms' points minus 25
    ## per hint taken (debt still owed counts as taken), a win keeps at
    ## least one life and a loss has none.
    correct_c = if correct <= 5 { correct } else { 0 }
    set_c = if set <= 999 { set } else { 0 }
    debt_c = if debt <= 25 { debt } else { 0 }
    hinted_c = if hinted <= 1 { hinted } else { 0 }
    max_points = correct_c * 100 + 10 * correct_c * (if correct_c == 0 { 0 } else { correct_c - 1 })
    paid = if score <= max_points + debt_c { max_points + debt_c - score } else { 999999 }
    restored_debt = if legacy_form and hinted == 1 and paid == 0 { 25 } else { debt }
    valid = Commands.arg(words, 0) == "ch1"
        and (legacy_form or List.len(words) == 13)
        and set >= 1
        and set <= 999
        and round <= 5
        and correct == round
        and banked % 5 == 0
        and banked <= 700 * set_c
        and lives <= 3
        and done <= 1
        and won <= 1
        and hinted <= 1
        and guess >= 1
        and guess <= 99999
        and seed <= 999999
        and (debt == 0 or debt == 25)
        and (debt == 0 or (correct == 0 and score == 0 and hinted == 1))
        and score <= max_points + debt_c
        and paid % 25 == 0
        and paid / 25 <= correct_c + hinted_c
        and (legacy_form or hinted == 0 or paid >= 25)
        and (won == 0 or (done == 1 and round == 5 and lives >= 1 and hinted == 0))
        and (done == 0 or won == 1 or (lives == 0 and round < 5))
        and (done == 1 or (lives >= 1 and round < 5))
    if !valid {
        base
    } else {
        restored = {
            ..base,
            ok: Bool.True,
            ch_active: Bool.True,
            ch_set: set,
            ch_round: round,
            ch_score: score,
            ch_banked: banked,
            ch_lives: lives,
            ch_done: done == 1,
            ch_won: won == 1,
            ch_hinted: hinted == 1,
            ch_correct: correct,
            ch_guess: guess,
            ch_seed: seed,
            ch_debt: restored_debt,
            message: "",
        }
        canonical = if legacy_form {
            "ch1 ${set.to_str()} ${round.to_str()} ${score.to_str()} ${banked.to_str()} ${lives.to_str()} ${done.to_str()} ${won.to_str()} ${hinted.to_str()} ${correct.to_str()}"
        } else {
            ch_snapshot(restored)
        }
        if canonical == text {
            { ..restored, message: ch_prompt(restored) }
        } else {
            base
        }
    }
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ";")
    first = List.get(parts, 0) ?? ""
    base = if Str.starts_with(first, "roll ") { update(init(0), 1, first) } else { init(0) }
    if List.len(parts) == 2 and base.ok {
        apply_ch_snapshot(base, List.get(parts, 1) ?? "")
    } else if Str.starts_with(text, "ch1 ") {
        apply_ch_snapshot(init(0), text)
    } else {
        base
    }
}

## Oracle: the worked example is hand-computed below, not derived from
## the implementation.
##
## Wall 14.00 m by 2.40 m is 33.60 sq m; a 1.50 sq m window leaves
## 32.10 sq m, which at 5.3265 sq m per roll needs 7 rolls by area.
## Drops: ceil(14.00 / 0.53) = 27 strips, each 2.40 + 0.53 = 2.93 m,
## so 79.11 m of strip at 10.05 m per roll needs 8 rolls. The plan buys
## 8 rolls: 42.612 sq m of coverage, 10.512 sq m left over.
expect lines(example(init(0))) == [
    "Buy 8 rolls",
    "Drops: 27 at 2.93 m",
    "Covered area: 32.10 sq m",
    "Roll coverage: 42.61 sq m",
    "Left over: 10.51 sq m",
]
## Unpatterned, unbroken wall: 20 drops of 2.40 m are 48.00 m of strip,
## 5 rolls by strip and ceil(25.44 / 5.3265) = 5 by area.
expect lines(restore("roll 10.6 2.4 0.53 10.05 0 0")) == [
    "Buy 5 rolls",
    "Drops: 20 at 2.40 m",
    "Covered area: 25.44 sq m",
    "Roll coverage: 26.63 sq m",
    "Left over: 1.19 sq m",
]
## The same wall with one 0.53 m repeat: 27 drops of 2.93 m, 6 rolls.
expect lines(restore("roll 10.6 2.4 0.53 10.05 0.53 0")) == [
    "Buy 6 rolls",
    "Drops: 20 at 2.93 m",
    "Covered area: 25.44 sq m",
    "Roll coverage: 31.96 sq m",
    "Left over: 6.52 sq m",
]
## Deductions can only lower the area reading; strips still fix 2 rolls.
expect lines(restore("roll 2 3 0.53 10.05 0 4")) == [
    "Buy 2 rolls",
    "Drops: 4 at 3.00 m",
    "Covered area: 2.00 sq m",
    "Roll coverage: 10.65 sq m",
    "Left over: 8.65 sq m",
]
## The smallest accepted measurements still buy one roll.
expect lines(restore("roll 0.01 0.01 0.01 0.01 0 0.00")) == [
    "Buy 1 roll",
    "Drops: 1 at 0.01 m",
    "Covered area: 0.00 sq m",
    "Roll coverage: 0.00 sq m",
    "Left over: 0.00 sq m",
]
## No wall area is left when deductions cover the wall.
expect !restore("roll 14 2.4 0.53 10.05 0.53 33.6").ok
expect !restore("roll 0 2.4 0.53 10.05 0.53 0").ok
expect !restore("roll 14 0 0.53 10.05 0.53 0").ok
expect !restore("roll 14 2.4 0 10.05 0.53 0").ok
expect !restore("roll 14 2.4 0.53 0 0.53 0").ok
expect !restore("roll 14 2.4 0.53 10.05 x 0").ok
expect !restore("roll 14 2.4 0.53 10.05 0.53").ok
expect !update(init(0), 1, "paint 14 2.4 0.53 10.05 0.53 1.5").ok
## A foreign snapshot restores a fresh empty plan rather than a wrong one.
expect snapshot(restore("paint 14 2.4 0.53 10.05 0.53 1.5")) == ""
expect !restore("roll 14.001 2.4 0.53 10.05 0.53 0").ok
expect !restore("roll 10000 2.4 0.53 10.05 0.53 0").ok
## A hundredth-of-a-metre roll cannot cover a ten-kilometre wall.
expect lines(restore("roll 9999.99 9999.99 0.01 0.01 0 0")) == ["This plan needs more than a million rolls; check the roll size."]
expect snapshot(restore("roll 1.5 2.4 0.53 10.05 0.53 0.25")) == "roll 1.50 2.40 0.53 10.05 0.53 0.25"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Wallpaper Rolls")
expect Str.contains(stdio_view(example(init(0))), "Buy 8 rolls")

## Arcade oracle: challenge start prompt (room 1 is the unpatterned
## 10.60 x 2.40 m wall above: 20 drops, 5 rolls), goal and buttons in view.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and
        m.ch_active and
        m.ch_set == 1 and
        m.ch_round == 0 and
        m.ch_lives == 3 and
        m.ch_score == 0 and
        Str.contains(m.message, "Room 1/5: wall 10.60 m long x 2.40 m high") and
        Str.contains(m.message, "pattern repeat 0.00 m, openings 0.00 sq m") and
        Str.contains(view(m), "GOAL: clear 5 rooms") and
        Str.contains(view(m), "Grade pace: S 650+") and
        Str.contains(view(m), "Buttons: [down5] [down] [up] [up5] [submit] [hint] [help]") and
        Str.contains(view(init(0)), "GOAL: clear 5 rooms") and
        Str.contains(view(init(0)), "Buttons: [challenge] [example] [help]") and
        !update(init(0), 1, "answer 5").ok and
        !update(init(0), 1, "hint").ok
}

## Arcade oracle: exact answers earn 100 plus the escalation bonus
## (room 1: 5 rolls, +100; room 2 adds one repeat: 6 rolls, +120).
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 5")
    m2 = update(m1, 1, "answer 6")
    m1.ok and
        m1.ch_score == 100 and
        m1.ch_round == 1 and
        m1.ch_correct == 1 and
        Str.contains(m1.message, "Correct! +100 points") and
        Str.contains(m1.message, "pattern repeat 0.53 m") and
        m2.ok and
        m2.ch_score == 220 and
        m2.ch_round == 2 and
        m2.ch_lives == 3 and
        Str.contains(m2.message, "Correct! +120 points") and
        Str.contains(m2.message, "rolls 0.70 m wide x 10.00 m long")
}

## Arcade oracle: wrong answers cost a life with too-many/too-few
## feedback, and DANGER shows at 1 life.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 9")
    m2 = update(m1, 1, "answer 2")
    !m1.ok and
        m1.ch_lives == 2 and
        m1.ch_round == 0 and
        Str.contains(m1.message, "too many rolls") and
        !m2.ok and
        m2.ch_lives == 1 and
        Str.contains(m2.message, "too few rolls") and
        Str.contains(m2.message, "DANGER: 1 life left") and
        Str.contains(view(m2), "DANGER: 1 life left!") and
        !update(m0, 1, "answer rolls").ok and
        update(m0, 1, "answer rolls").ch_lives == 3
}

## Arcade oracle: hint costs 25 once per room and reveals the strips/area
## intermediate (room 2: 20 drops at 2.93 m = 58.60 m of strip, 25.44 sq m
## to cover at 5.33 sq m per roll); at score 0 the 25 becomes debt
## taken from the next correct answer, never a free hint.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 5")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    m0 = update(update(init(0), 1, "challenge"), 1, "hint")
    m2.ok and
        m2.ch_score == 75 and
        m2.ch_hinted and
        Str.contains(m2.message, "Hint (-25): strips: 20 drops at 2.93 m = 58.60 m of strip") and
        Str.contains(m2.message, "area: 25.44 sq m to cover, 5.33 sq m per roll") and
        Str.contains(view(m2), "Hint: strips: 20 drops") and
        m3.ch_score == 75 and
        Str.contains(m3.message, "no extra charge") and
        m0.ch_score == 0 and
        m0.ch_debt == 25 and
        update(m0, 1, "answer 5").ch_score == 75 and
        update(m0, 1, "answer 5").ch_debt == 0
}

## Arcade oracle: full win path. Hand-computed by max(strip, area):
## room 1: 20 drops x 2.40 = 48.00 m, strip 5, area 5 -> 5;
## room 2: 20 x 2.93 = 58.60 m, strip 6, area 5 -> 6;
## room 3: 22 drops x 3.24 = 71.28 m at 10.00 m, strip 8, area 6 -> 8;
## room 4: 35 x 3.02 = 105.70 m, strip 11, area 9 -> 11;
## room 5: 40 x 3.53 = 141.20 m, strip 15, area 12 -> 15.
## Points 100 + 120 + 140 + 160 + 180 = 700, grade S.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 5")
    m3 = update(m2, 1, "answer 6")
    m4 = update(m3, 1, "answer 8")
    m5 = update(m4, 1, "answer 11")
    m6 = update(m5, 1, "answer 15")
    m6.ok and
        m6.ch_done and
        m6.ch_won and
        m6.ch_correct == 5 and
        m6.ch_score == 700 and
        m6.ch_lives == 3 and
        Str.contains(m6.message, "YOU WIN! All 5 rooms cleared. Score: 700 Grade: S") and
        Str.contains(view(m6), "YOU WIN") and
        !update(m6, 1, "answer 15").ok
}

## Arcade oracle: lose path - three wrong answers end the game at 0 lives
## and reveal the room's rolls.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 99")
    m3 = update(m2, 1, "answer 99")
    m4 = update(m3, 1, "answer 99")
    !m4.ok and
        m4.ch_lives == 0 and
        m4.ch_done and
        !m4.ch_won and
        Str.contains(m4.message, "The room needed 5 rolls") and
        Str.contains(m4.message, "GAME OVER - out of lives") and
        Str.contains(view(m4), "GAME OVER")
}

## Arcade oracle: next after a win banks the score and starts a harder
## set (set 2 room 1: 11.13 x 2.45 m, 21 drops x 2.45 = 51.45 m of strip,
## strip 6, area 6 -> 6 rolls); next mid-game refuses.
expect {
    m1 = update(init(0), 1, "challenge")
    refused = update(m1, 1, "next")
    m2 = update(m1, 1, "answer 5")
    m3 = update(m2, 1, "answer 6")
    m4 = update(m3, 1, "answer 8")
    m5 = update(m4, 1, "answer 11")
    m6 = update(m5, 1, "answer 15")
    m7 = update(m6, 1, "next")
    m8 = update(m7, 1, "answer 6")
    !refused.ok and
        refused.ch_round == 0 and
        m7.ok and
        m7.ch_set == 2 and
        m7.ch_banked == 700 and
        m7.ch_score == 0 and
        m7.ch_lives == 3 and
        m7.ch_round == 0 and
        Str.contains(m7.message, "Room 1/5: wall 11.13 m long x 2.45 m high") and
        m8.ok and
        m8.ch_score == 100 and
        m8.ch_banked == 700
}

## Arcade oracle: snapshot round-trips mid-challenge, with and without a
## calculation underneath; inactive snapshots stay byte-identical, and
## mid-room the calculator is locked and its plan hidden (no oracle).
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 5")
    m2 = update(m1, 1, "hint")
    back = restore(snapshot(m2))
    with_calc = update(update(example(init(0)), 1, "challenge"), 1, "answer 5")
    back2 = restore(snapshot(with_calc))
    calc_mid_game = update(m1, 1, "roll 14 2.4 0.53 10.05 0.53 1.5")
    snapshot(m2) == "ch1 1 1 75 0 3 0 0 1 1 5 0 0" and
        back.ch_active and
        back.ch_round == 1 and
        back.ch_score == 75 and
        back.ch_hinted and
        snapshot(back) == snapshot(m2) and
        Str.contains(view(back), "Room 2/5") and
        snapshot(with_calc) == "roll 14.00 2.40 0.53 10.05 0.53 1.50;ch1 1 1 100 0 3 0 0 0 1 5 0 0" and
        back2.length == 1400 and
        back2.ch_score == 100 and
        snapshot(back2) == snapshot(with_calc) and
        !calc_mid_game.ok and
        Str.contains(calc_mid_game.message, "Calculator locked") and
        calc_mid_game.ch_lives == 3 and
        !(Str.contains(view(with_calc), "Buy 8 rolls")) and
        calc_mid_game.ch_active and
        calc_mid_game.ch_score == 100 and
        snapshot(example(init(0))) == "roll 14.00 2.40 0.53 10.05 0.53 1.50" and
        snapshot(init(0)) == "" and
        !restore("roll 14.00 2.40 0.53 10.05 0.53 1.50").ch_active and
        restore(snapshot(example(init(0)))) == example(init(0)) and
        snapshot(update(m2, 1, "reset")) == ""
}

## Arcade oracle: a bare number during a room answers it (room 1 needs
## 5 rolls); outside a challenge it keeps the calculator error.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "5")
    wrong = update(m0, 1, "9")
    outside = update(init(0), 1, "7")
    m1.ok and
        m1.ch_score == 100 and
        m1.ch_round == 1 and
        m1.ch_correct == 1 and
        Str.contains(m1.message, "Correct! +100 points") and
        !wrong.ok and
        wrong.ch_lives == 2 and
        wrong.ch_round == 0 and
        Str.contains(wrong.message, "too many rolls") and
        !outside.ok and
        !outside.ch_active and
        outside.ch_score == 0
}

## Arcade oracle: again starts a challenge when no set is finished
## (including a mid-game restart) and acts as next after a win or lose,
## banking the score into a harder set.
expect {
    started = update(init(0), 1, "again")
    mid = update(update(started, 1, "answer 5"), 1, "again")
    w1 = update(started, 1, "answer 5")
    w2 = update(w1, 1, "answer 6")
    w3 = update(w2, 1, "answer 8")
    w4 = update(w3, 1, "answer 11")
    w5 = update(w4, 1, "answer 15")
    after_win = update(w5, 1, "again")
    l1 = update(started, 1, "answer 99")
    l2 = update(l1, 1, "answer 99")
    l3 = update(l2, 1, "answer 99")
    after_lose = update(l3, 1, "again")
    started.ok and
        started.ch_active and
        started.ch_set == 1 and
        started.ch_round == 0 and
        mid.ok and
        mid.ch_set == 1 and
        mid.ch_round == 0 and
        mid.ch_score == 0 and
        mid.ch_lives == 3 and
        after_win.ok and
        after_win.ch_set == 2 and
        after_win.ch_banked == 700 and
        after_win.ch_score == 0 and
        after_win.ch_round == 0 and
        after_lose.ok and
        after_lose.ch_set == 2 and
        after_lose.ch_banked == 0 and
        after_lose.ch_lives == 3 and
        after_lose.ch_round == 0 and
        !update(init(0), 1, "again please").ok
}

## Arcade oracle: final-room pace DANGER. Hinting every room reaches
## room 5 on 420 points (hint debt, then 75, 170, 285 before each
## answer), and 420 + 180 cannot reach the 650 S grade; a clean run
## reaches it on 520 and shows no pace warning.
expect {
    h1 = update(update(init(0), 1, "challenge"), 1, "hint")
    h2 = update(h1, 1, "answer 5")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "answer 6")
    h5 = update(h4, 1, "hint")
    h6 = update(h5, 1, "answer 8")
    h7 = update(h6, 1, "hint")
    hinted = update(h7, 1, "answer 11")
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 5")
    c3 = update(c2, 1, "answer 6")
    c4 = update(c3, 1, "answer 8")
    clean = update(c4, 1, "answer 11")
    hinted.ch_round == 4 and
        hinted.ch_score == 420 and
        Str.contains(view(hinted), "DANGER: final room - below win pace for an S grade") and
        clean.ch_round == 4 and
        clean.ch_score == 520 and
        !(Str.contains(view(clean), "DANGER: final room"))
}

## Arcade oracle: button-only win. The declared Buttons row adjusts the
## guess (free, no life spent) and submits it: 1 up x4 submit = 5, then
## the guess starts at the last answer, so up submit = 6, up up submit
## = 8, up x3 submit = 11, up5 down submit = 15. Clean set, grade S,
## and the finished view offers only live buttons.
expect {
    b0 = update(init(0), 1, "challenge")
    b1 = update(b0, 1, "up")
    b2 = update(b1, 1, "up")
    b3 = update(b2, 1, "up")
    b4 = update(b3, 1, "up")
    b5 = update(b4, 1, "submit")
    b6 = update(update(b5, 1, "up"), 1, "submit")
    b7 = update(update(update(b6, 1, "up"), 1, "up"), 1, "submit")
    b8 = update(update(update(update(b7, 1, "up"), 1, "up"), 1, "up"), 1, "submit")
    b9 = update(update(update(b8, 1, "up5"), 1, "down"), 1, "submit")
    b4.ch_guess == 5 and
        b4.ch_lives == 3 and
        b4.ch_score == 0 and
        b5.ch_score == 100 and
        b5.ch_guess == 5 and
        b9.ch_done and
        b9.ch_won and
        b9.ch_score == 700 and
        Str.contains(b9.message, "YOU WIN! All 5 rooms cleared. Score: 700 Grade: S") and
        Str.contains(view(b9), "Buttons: [next] [example] [help] [reset]") and
        !(Str.contains(view(b9), "[submit]"))
}

## Arcade oracle: button-only lose, guess clamping and free rejections.
## Down at guess 1 stays put; submitting 1 three times (too few for the
## 5-roll room) spends all 3 lives. Extra words on button commands are
## rejected with a notice and spend nothing.
expect {
    l0 = update(init(0), 1, "challenge")
    clamped = update(l0, 1, "down")
    jumped = update(update(l0, 1, "up5"), 1, "down5")
    l1 = update(l0, 1, "submit")
    l2 = update(l1, 1, "submit")
    l3 = update(l2, 1, "submit")
    clamped.ok and
        clamped.ch_guess == 1 and
        Str.contains(clamped.message, "Guess stays at 1 rolls (limit)") and
        jumped.ch_guess == 1 and
        !l1.ok and
        l1.ch_lives == 2 and
        Str.contains(l1.message, "too few rolls") and
        l3.ch_done and
        !l3.ch_won and
        l3.ch_lives == 0 and
        Str.contains(l3.message, "GAME OVER - out of lives. Score: 0 Grade: D") and
        Str.contains(view(l3), "Buttons: [next] [example] [help] [reset]") and
        !update(l0, 1, "up please").ok and
        update(l0, 1, "up please").ch_guess == 1 and
        !update(l0, 1, "submit now").ok and
        update(l0, 1, "submit now").ch_lives == 3 and
        !update(l0, 1, "hint extra").ok and
        update(l0, 1, "hint extra").ch_score == 0 and
        !update(init(0), 1, "submit").ok and
        !update(init(0), 1, "up").ok
}

## Arcade oracle: no calculator oracle mid-room, and restart preserves
## the setup instead of farming the easy set. After banking set 1 and
## starting set 2, challenge/again restart set 2 with the bank intact;
## roll, example and unknown commands are locked with a free notice.
## On a finished set, challenge refuses rather than discarding the
## unbanked score.
expect {
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "answer 5")
    w3 = update(w2, 1, "answer 6")
    w4 = update(w3, 1, "answer 8")
    w5 = update(w4, 1, "answer 11")
    won = update(w5, 1, "answer 15")
    refused = update(won, 1, "challenge")
    set2 = update(won, 1, "next")
    played = update(set2, 1, "answer 6")
    restarted = update(played, 1, "challenge")
    restarted2 = update(played, 1, "again")
    locked_roll = update(played, 1, "roll 11.13 2.45 0.53 10.05 0.53 0.25")
    locked_example = update(played, 1, "example")
    locked_unknown = update(played, 1, "paint the wall")
    !refused.ok and
        refused.ch_score == 700 and
        refused.ch_set == 1 and
        set2.ch_set == 2 and
        set2.ch_banked == 700 and
        restarted.ok and
        restarted.ch_set == 2 and
        restarted.ch_banked == 700 and
        restarted.ch_round == 0 and
        restarted.ch_score == 0 and
        restarted.ch_lives == 3 and
        restarted2.ch_set == 2 and
        restarted2.ch_banked == 700 and
        !locked_roll.ok and
        Str.contains(locked_roll.message, "Calculator locked") and
        locked_roll.ch_lives == 3 and
        locked_roll.ch_score == 100 and
        !locked_example.ok and
        Str.contains(locked_example.message, "Calculator locked") and
        !locked_unknown.ok and
        Str.contains(locked_unknown.message, "Calculator locked") and
        update(won, 1, "roll 14 2.4 0.53 10.05 0.53 1.5").ok
}

## Arcade oracle: the init seed deals different rooms. Seed 1 grows
## room 1 to 11.13 x 2.45 m (21 drops, 6 rolls, as set 2 room 1), the
## seed rides in the snapshot, and seed 4 wraps to the canonical rooms.
expect {
    s1 = update(init(1), 1, "challenge")
    s2 = update(s1, 1, "answer 6")
    back = restore(snapshot(s2))
    s4 = update(init(4), 1, "challenge")
    Str.contains(s1.message, "Room 1/5: wall 11.13 m long x 2.45 m high") and
        s2.ok and
        s2.ch_score == 100 and
        snapshot(s2) == "ch1 1 1 100 0 3 0 0 0 1 6 1 0" and
        back.ch_seed == 1 and
        back.ch_round == 1 and
        snapshot(back) == snapshot(s2) and
        Str.contains(s4.message, "Room 1/5: wall 10.60 m long x 2.40 m high")
}

## Arcade oracle: legacy snapshots restore, forged ones do not. The
## 10-field form keeps its state (a floored free hint becomes debt);
## states no play sequence can reach - a win with no correct rooms or
## no lives, points never earned, a banked total no set paid, an
## unpaid hint, correct/round mismatch - restore as no challenge.
expect {
    legacy = restore("ch1 1 1 75 0 3 0 0 1 1")
    legacy_free_hint = restore("ch1 1 0 0 0 3 0 0 1 0")
    legacy_lost = restore("ch1 1 0 0 0 0 1 0 0 0")
    legacy.ch_active and
        legacy.ch_score == 75 and
        legacy.ch_hinted and
        legacy.ch_guess == 1 and
        legacy.ch_seed == 0 and
        snapshot(legacy) == "ch1 1 1 75 0 3 0 0 1 1 1 0 0" and
        legacy_free_hint.ch_active and
        legacy_free_hint.ch_hinted and
        legacy_free_hint.ch_debt == 25 and
        legacy_lost.ch_active and
        legacy_lost.ch_done and
        !legacy_lost.ch_won and
        !restore("ch1 1 5 700 0 3 1 1 0 0 15 0 0").ch_active and
        !restore("ch1 1 5 700 0 0 1 1 0 5 15 0 0").ch_active and
        !restore("ch1 1 0 700 0 3 0 0 0 0 1 0 0").ch_active and
        !restore("ch1 1 1 100 999995 3 0 0 0 1 5 0 0").ch_active and
        !restore("ch1 1 0 0 0 3 0 0 1 0 1 0 0").ch_active and
        !restore("ch1 1 2 220 0 3 0 0 0 1 6 0 0").ch_active and
        !restore("ch1 1 1 100 0 3 0 0 0 1 5 0 0 extra").ch_active and
        restore("ch1 1 5 700 0 3 1 1 0 5 15 0 0").ch_won
}
