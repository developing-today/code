import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import primitives.Cohort

## Doubling Cube Drills: money-play cube decisions in short bear-offs.
##
## Each drill shows ten positions. Both sides have only a few checkers left
## on their home boards (points 1 to 6), so no gammons are possible. You
## are on roll with the cube centered at 1, and you answer one of:
##
## - `nd`: no double, play on.
## - `dt`: double, and the opponent should take.
## - `dp`: double, and the opponent should pass.
##
## Every position carries two exact cubeful equities for you, in
## thousandths of a point per unit of the cube: `nd` (no double, cube still
## centered) and `dt` (double and take, opponent owns the cube at 2).
## Double and pass is always +1.000. They were computed exactly for money
## play by a full search over every roll, every legal move and every cube
## state, with each side choosing its best move and cube action, when the
## bank was built (and the browser test recomputes them independently).
##
## The right answer follows from those numbers: if `dt` is above +1.000
## the take is wrong, so doubling wins +1.000, and you should double unless
## `nd` is higher still; otherwise double when `dt` beats `nd`. Every
## bank position is clear by at least 0.030.
##
## Scoring: 100 points per right answer plus 25 per best-streak step,
## minus debt. A paid hint, an undo, and re-dealing a drill already in
## progress each add capped debt; debt survives restart, `new`, `next`
## and `quit`, and any debt caps the grade at B, so a revealed answer
## cannot be farmed into an S. Level 1 is ten positions with a pass mark
## of eight; `next` escalates through longer drills. Grades run S to F.
## A refused command changes nothing but the notice line.

Spot : { me : List(U64), opp : List(U64), nd : I64, dt : I64 }

Model : {
    seed : U64,
    order : List(U64),
    answers : List(Str),
    score : U64,
    streak : U64,
    best_streak : U64,
    notice : U64,
    debt : U64,
    hints : U64,
    hinted : Bool,
    quit : Bool,
    difficulty : Str,
}

Game := {}.{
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- position bank -------------------------------------------------------------

## Checker counts on points 1 to 6 for the player on roll (`me`) and the
## opponent (`opp`), with the exact equities for the player on roll.
bank : List(Spot)
bank = [
    { me: [1, 1, 0, 0, 1, 0], opp: [0, 2, 1, 0, 1, 0], nd: 900, dt: 1749 },
    { me: [0, 0, 2, 1, 1, 0], opp: [0, 0, 3, 1, 0, 0], nd: 629, dt: 874 },
    { me: [2, 0, 0, 2, 0, 0], opp: [0, 0, 0, 0, 1, 1], nd: -141, dt: -395 },
    { me: [0, 0, 0, 3, 0, 0], opp: [0, 0, 0, 1, 0, 1], nd: 102, dt: 0 },
    { me: [0, 0, 1, 1, 0, 1], opp: [0, 0, 0, 0, 1, 1], nd: 247, dt: 304 },
    { me: [0, 0, 0, 1, 1, 0], opp: [0, 2, 0, 2, 0, 0], nd: 874, dt: 1696 },
    { me: [0, 0, 0, 0, 0, 2], opp: [1, 1, 0, 0, 0, 1], nd: 498, dt: 761 },
    { me: [0, 0, 1, 0, 2, 0], opp: [0, 3, 0, 0, 0, 0], nd: 48, dt: -60 },
    { me: [1, 0, 0, 2, 0, 1], opp: [0, 0, 0, 0, 1, 2], nd: 626, dt: 831 },
    { me: [0, 1, 0, 1, 0, 2], opp: [0, 1, 3, 0, 0, 0], nd: -53, dt: -314 },
    { me: [1, 3, 0, 0, 0, 0], opp: [2, 1, 0, 0, 1, 0], nd: 885, dt: 1593 },
    { me: [0, 0, 0, 0, 0, 2], opp: [0, 1, 0, 0, 1, 0], nd: -219, dt: -503 },
    { me: [3, 0, 0, 0, 0, 1], opp: [0, 0, 2, 0, 1, 1], nd: 841, dt: 1473 },
    { me: [1, 3, 0, 0, 0, 0], opp: [0, 0, 0, 0, 0, 2], nd: 791, dt: 1390 },
    { me: [3, 0, 0, 0, 0, 0], opp: [0, 0, 0, 0, 1, 1], nd: 722, dt: 1444 },
    { me: [0, 1, 0, 0, 1, 0], opp: [0, 0, 0, 0, 2, 0], nd: 843, dt: 1675 },
    { me: [0, 0, 0, 0, 0, 2], opp: [1, 3, 0, 0, 0, 0], nd: 466, dt: 703 },
    { me: [3, 1, 0, 0, 0, 0], opp: [1, 0, 1, 0, 1, 0], nd: 809, dt: 1617 },
    { me: [2, 0, 1, 0, 0, 0], opp: [0, 2, 0, 0, 0, 1], nd: 809, dt: 1617 },
    { me: [2, 0, 0, 0, 0, 2], opp: [1, 0, 2, 1, 0, 0], nd: 90, dt: -24 },
    { me: [0, 0, 3, 0, 1, 0], opp: [1, 0, 2, 1, 0, 0], nd: 207, dt: 176 },
    { me: [0, 0, 2, 0, 1, 0], opp: [1, 1, 2, 0, 0, 0], nd: 509, dt: 852 },
    { me: [0, 0, 1, 2, 0, 1], opp: [0, 0, 0, 2, 1, 0], nd: -166, dt: -454 },
    { me: [0, 0, 1, 1, 1, 0], opp: [0, 0, 1, 2, 0, 0], nd: 597, dt: 937 },
    { me: [1, 0, 0, 1, 1, 1], opp: [0, 0, 2, 0, 0, 1], nd: -172, dt: -451 },
    { me: [2, 0, 2, 0, 0, 0], opp: [0, 0, 0, 2, 0, 0], nd: 71, dt: 103 },
    { me: [0, 0, 1, 0, 2, 0], opp: [3, 0, 1, 0, 0, 0], nd: 123, dt: 82 },
    { me: [0, 0, 0, 1, 0, 1], opp: [0, 0, 1, 0, 0, 1], nd: 523, dt: 915 },
    { me: [0, 1, 0, 0, 1, 1], opp: [0, 4, 0, 0, 0, 0], nd: 413, dt: 580 },
    { me: [0, 0, 0, 0, 1, 1], opp: [1, 1, 0, 0, 1, 0], nd: 675, dt: 1156 },
]

## Level is carried by the drill length: 10, 12, 15, 18, then 20.
length_for : U64 -> U64
length_for = |level|
    if level < 2 { 10 }
    else if level == 2 { 12 }
    else if level == 3 { 15 }
    else if level == 4 { 18 }
    else { 20 }

level_of : Model -> U64
level_of = |model| {
    total = List.len(model.order)
    if total < 11 { 1 }
    else if total < 13 { 2 }
    else if total < 16 { 3 }
    else if total < 19 { 4 }
    else { 5 }
}

## Pass at four fifths, rounded up: 8/10, 10/12, 12/15, 15/18, 16/20.
pass_for : Model -> U64
pass_for = |model| (List.len(model.order) * 4 + 4) / 5

debt_cap : U64
debt_cap = 600

add_debt : U64, U64 -> U64
add_debt = |debt, cost| if debt + cost > debt_cap { debt_cap } else { debt + cost }

## ---- deal ----------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 1, 0)

deal : U64, U64, U64 -> Model
deal = |seed, level, debt| {
    seed,
    order: List.take_first(shuffle(RocList.range(0, List.len(bank)), seed), length_for(level)),
    answers: [],
    score: 0,
    streak: 0,
    best_streak: 0,
    notice: 0,
    debt,
    hints: 0,
    hinted: Bool.False,
    quit: Bool.False,
    difficulty: "normal",
}

## A seeded Fisher-Yates shuffle with a small linear congruential generator;
## the seed is reduced first so the products stay well inside 64 bits.
shuffle : List(U64), U64 -> List(U64)
shuffle = |items, seed| {
    steps = List.map_with_index(items, |_v, i| List.len(items) - 1 - i)
    ## Seeds below the modulus (seed 0 included) deal exactly as before;
    ## the high part stops seeds a modulus apart dealing the same drill.
    start = seed % 2147483647 + 1 + (seed / 2147483647 % 100000) * 7919
    dealt = List.fold(steps, { pile: items, rng: start }, |prev, i| {
        rng = (prev.rng * 48271 + 31) % 2147483647
        j = rng % (i + 1)
        a = List.get(prev.pile, i) ?? 0
        b = List.get(prev.pile, j) ?? 0
        { pile: put(put(prev.pile, i, b), j, a), rng }
    })
    dealt.pile
}

spot_at : U64 -> Spot
spot_at = |index| List.get(bank, index) ?? { me: [], opp: [], nd: 0, dt: 0 }

## The right answer for a position, from its equities.
best_action : Spot -> Str
best_action = |spot| {
    if spot.dt > 1000 {
        if spot.nd < 1000 { "dp" } else { "nd" }
    } else if spot.dt > spot.nd {
        "dt"
    } else {
        "nd"
    }
}

pips : List(U64) -> U64
pips = |counts| List.fold(RocList.range(0, List.len(counts)), 0, |acc, i| acc + (List.get(counts, i) ?? 0) * (i + 1))

finished : Model -> Bool
finished = |model| model.quit or List.len(model.answers) >= List.len(model.order)

current_spot : Model -> Spot
current_spot = |model| spot_at(List.get(model.order, List.len(model.answers)) ?? 0)

## ---- moves ---------------------------------------------------------------------

## The Buttons row, in click order. Labels are the exact typed commands.
buttons : Model -> List(Str)
buttons = |model|
    if finished(model) {
        ["next", "restart"]
    } else {
        hint_button = if model.hinted or model.hints >= 5 { [] } else { ["hint"] }
        undo_button = if List.is_empty(model.answers) { [] } else { ["undo"] }
        restart_button = if progress(model) { ["restart"] } else { [] }
        List.concat(List.concat(List.concat(["nd", "dt", "dp"], hint_button), undo_button), List.concat(restart_button, ["quit"]))
    }

## Anything worth farming: an answer seen, a hint bought, or a quit.
progress : Model -> Bool
progress = |model| !List.is_empty(model.answers) or model.hints > 0 or model.quit

## Copy a model with new notice/debt/hints/hinted/quit fields.
rebuild : Model, U64, U64, U64, Bool, Bool -> Model
rebuild = |model, notice, debt, hints, hinted, quit| {
    seed: model.seed,
    order: model.order,
    answers: model.answers,
    score: model.score,
    streak: model.streak,
    best_streak: model.best_streak,
    notice,
    debt,
    hints,
    hinted,
    quit,
    difficulty: "normal",
}

## A refusal changes only the notice code; see notice_line for the text.
refused : Model, U64 -> Model
refused = |model, code| rebuild(model, code, model.debt, model.hints, model.hinted, model.quit)

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = Str.join_with(List.map(args, RocText.lowercase), " ")
    first = RocText.lowercase(List.get(args, 0) ?? "")
    choice = canonical(command)
    if choice != "" {
        dispatch(model, choice)
    } else if command == "hint" or command == "undo" or command == "z" or command == "restart" or command == "reset" or command == "next" or command == "quit" {
        dispatch(model, command)
    } else if first == "new" {
        if List.len(args) == 2 {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => deal(seed, level_of(model), if progress(model) { add_debt(model.debt, 40) } else { model.debt })
                Err(_) => refused(model, 7)
            }
        } else {
            refused(model, 7)
        }
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if first == "nd" or first == "dt" or first == "dp" or first == "hint" or first == "undo" or first == "z" or first == "restart" or first == "reset" or first == "next" or first == "quit" or first == "no" or first == "take" or first == "pass" or first == "1" or first == "2" or first == "3" {
        refused(model, 2)
    } else {
        refused(model, 1)
    }
}

## Exact commands only, shared by typing and by button clicks.
dispatch : Model, Str -> Model
dispatch = |model, command| {
    if command == "nd" or command == "dt" or command == "dp" {
        if finished(model) { refused(model, 3) } else { answer(model, command) }
    } else if command == "hint" {
        if finished(model) {
            refused(model, 3)
        } else if model.hinted {
            refused(model, 8)
        } else if model.hints >= 5 {
            refused(model, 9)
        } else {
            rebuild(model, 0, add_debt(model.debt, 30), model.hints + 1, Bool.True, model.quit)
        }
    } else if command == "undo" or command == "z" {
        if model.quit {
            refused(model, 10)
        } else if finished(model) {
            refused(model, 3)
        } else if List.is_empty(model.answers) {
            refused(model, 4)
        } else {
            undo_answer(model)
        }
    } else if command == "restart" or command == "reset" {
        if progress(model) {
            deal(model.seed, level_of(model), add_debt(model.debt, 40))
        } else {
            refused(model, 6)
        }
    } else if command == "next" {
        if finished(model) {
            level = level_of(model)
            deal(model.seed % 1000000000 + 7919 * level + 104729, if level >= 5 { 5 } else { level + 1 }, model.debt)
        } else {
            refused(model, 5)
        }
    } else if command == "quit" {
        if model.quit {
            refused(model, 10)
        } else if finished(model) {
            refused(model, 3)
        } else {
            rebuild(model, 0, model.debt, model.hints, model.hinted, Bool.True)
        }
    } else {
        refused(model, 1)
    }
}

## Accepted spellings of the three answers; anything else maps to "".
canonical : Str -> Str
canonical = |command| {
    if command == "nd" or command == "no" or command == "no double" or command == "no-double" or command == "1" {
        "nd"
    } else if command == "dt" or command == "take" or command == "double take" or command == "double, take" or command == "double/take" or command == "double-take" or command == "2" {
        "dt"
    } else if command == "dp" or command == "pass" or command == "double pass" or command == "double, pass" or command == "double/pass" or command == "double-pass" or command == "3" {
        "dp"
    } else {
        ""
    }
}

answer : Model, Str -> Model
answer = |model, choice| {
    if choice == "" or finished(model) {
        model
    } else {
        right = best_action(current_spot(model)) == choice
        streak = if right { model.streak + 1 } else { 0 }
        {
            seed: model.seed,
            order: model.order,
            answers: List.append(model.answers, choice),
            score: if right { model.score + 1 } else { model.score },
            streak,
            best_streak: if streak > model.best_streak { streak } else { model.best_streak },
            notice: 0,
            debt: model.debt,
            hints: model.hints,
            hinted: Bool.False,
            quit: model.quit,
            difficulty: "normal",
        }
    }
}

## Undo replays the drill without its last answer, so score and streaks
## are recomputed exactly. The review already revealed that answer, so
## undo adds debt and spent hints stay spent; neither is refunded.
undo_answer : Model -> Model
undo_answer = |model| {
    replayed = List.fold(List.drop_last(model.answers, 1), deal(model.seed, level_of(model), add_debt(model.debt, 50)), answer)
    rebuild(replayed, 0, replayed.debt, model.hints, Bool.False, Bool.False)
}

## Debt is deducted but never erased by the floor at zero: it stays on
## the model until future points cover it.
points : Model -> U64
points = |model| {
    earned = model.score * 100 + model.best_streak * 25
    if earned > model.debt { earned - model.debt } else { 0 }
}

grade : Model -> Str
grade = |model| {
    total = List.len(model.order)
    raw =
        if !finished(model) { "-" }
        else if model.quit { "F" }
        else if model.score >= total { "S" }
        else if model.score * 10 >= total * 9 { "A" }
        else if model.score >= pass_for(model) { "B" }
        else if model.score * 10 >= total * 6 { "C" }
        else if model.score * 10 >= total * 4 { "D" }
        else if model.score * 10 >= total * 2 { "E" }
        else { "F" }
    if model.debt > 0 and (raw == "S" or raw == "A") { "B" } else { raw }
}

## A primary click on row 0 presses the Buttons row left to right, so
## every button works by click alone, in every phase.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid = tap.release and tap.is_click and tap.button == "primary"
        picked = List.get(buttons(model), tap.x) ?? ""
        if !valid or tap.y != 0 or picked == "" {
            refused(model, 11)
        } else {
            dispatch(model, picked)
        }
    }
    Err(_) => refused(model, 11)
}

## ---- text ----------------------------------------------------------------------

## Signed thousandths as a decimal, like +0.629 or -1.250.
equity : I64 -> Str
equity = |v| {
    sign = if v < 0 { "-" } else { "+" }
    a = if v < 0 { 0 - v } else { v }
    frac = (a % 1000).to_str()
    "${sign}${(a / 1000).to_str()}.${Str.join_with(List.repeat("0", 3 - Str.count_utf8_bytes(frac)), "")}${frac}"
}

action_name : Str -> Str
action_name = |choice| {
    if choice == "nd" {
        "no double"
    } else if choice == "dt" {
        "double/take"
    } else if choice == "dp" {
        "double/pass"
    } else {
        "?"
    }
}

## Why the right answer is right, in one sentence.
explain : Spot -> Str
explain = |spot| {
    nd = equity(spot.nd)
    dt = equity(spot.dt)
    best = best_action(spot)
    if best == "dp" {
        "Double/pass: D/T ${dt} is worse than +1.000 for the opponent, so they should pass, and +1.000 beats ND ${nd}."
    } else if best == "dt" {
        "Double/take: D/T ${dt} beats ND ${nd}, and the opponent loses less than 1.000 by taking."
    } else if spot.dt > 1000 {
        "No double: ND ${nd} is worth more than the +1.000 that a double would win."
    } else {
        "No double: ND ${nd} beats D/T ${dt}, so doubling now gives away more than it gains."
    }
}

## Points 6 to 1 from left to right, with a dot for an empty point.
board_row : Str, List(U64) -> Str
board_row = |label, counts| {
    cells = List.map([5, 4, 3, 2, 1, 0], |i| {
        n = List.get(counts, i) ?? 0
        if n == 0 { "  ." } else { RocText.pad_left(n.to_str(), 3) }
    })
    "${label}${Str.join_with(cells, "")}  pips ${pips(counts).to_str()}"
}

## Race feedback that never reveals the answer: who leads on pips.
race_line : Spot -> Str
race_line = |spot| {
    me = pips(spot.me)
    opp = pips(spot.opp)
    if me < opp { "Race: you lead by ${(opp - me).to_str()} pips." }
    else if opp < me { "Race: they lead by ${(me - opp).to_str()} pips." }
    else { "Race: level on pips." }
}

checkers : List(U64) -> U64
checkers = |counts| List.fold(counts, 0, |total, n| total + n)

## A bought hint: checker counts and the decision rule, never the
## equities or the answer for this position.
hint_line : Spot -> Str
hint_line = |spot| "Hint (debt +30): you have ${checkers(spot.me).to_str()} checkers to bear off, they have ${checkers(spot.opp).to_str()}. Fewer checkers and a pip lead favour doubling; double only when double/take beats no double, and expect a pass when taking loses more than 1.000."

notice_line : Model -> Str
notice_line = |model|
    if model.notice == 1 { "Notice: unknown command - use a button from the Buttons row, exactly as written." }
    else if model.notice == 2 { "Notice: extra words refused - type one button command on its own." }
    else if model.notice == 3 { "Notice: drill over - use [next] or [restart]." }
    else if model.notice == 4 { "Notice: nothing to undo yet." }
    else if model.notice == 5 { "Notice: finish the drill before [next]." }
    else if model.notice == 6 { "Notice: already at the start of this drill." }
    else if model.notice == 7 { "Notice: use new <seed> with one whole number." }
    else if model.notice == 8 { "Notice: hint already bought for this position." }
    else if model.notice == 9 { "Notice: no hints left in this drill." }
    else if model.notice == 10 { "Notice: quit is final - use [next] or [restart]." }
    else if model.notice == 11 { "Notice: that click is not a button on row 0." }
    else { "" }

review_line : Model -> Str
review_line = |model| {
    count = List.len(model.answers)
    if count == 0 {
        if model.quit { "You quit before answering; unanswered positions stay hidden." }
        else { "Answer the cube decision for the position above." }
    } else {
        spot = spot_at(List.get(model.order, count - 1) ?? 0)
        choice = List.get(model.answers, count - 1) ?? ""
        verdict = if best_action(spot) == choice { "Right" } else { "Wrong" }
        "Last (${count.to_str()}): you said ${action_name(choice)}. ${verdict}. ND ${equity(spot.nd)}, D/T ${equity(spot.dt)}, D/P +1.000. ${explain(spot)}"
    }
}

view : Model -> Str
view = |model| {
    count = List.len(model.answers)
    total = List.len(model.order)
    bar = "Buttons: ${Str.join_with(List.map(buttons(model), |b| "[${b}]"), " ")}"
    title = "CUBE DRILLS seed=${model.seed.to_str()} level ${level_of(model).to_str()} - score ${model.score.to_str()}/${count.to_str()} - ${points(model).to_str()} pts (debt ${model.debt.to_str()}) - streak ${model.streak.to_str()} (best ${model.best_streak.to_str()}) - hints used ${model.hints.to_str()}/5"
    goal = "GOAL: ${pass_for(model).to_str()}/${total.to_str()} right to pass. DANGER: a wrong answer resets the streak; hint +30, undo +50 and re-dealing +40 debt (cap 600) survives restart/new/next/quit and caps the grade at B."
    body =
        if finished(model) {
            verdict = if model.quit { "QUIT - LOST" } else if model.score >= pass_for(model) { "PASSED" } else { "NOT PASSED" }
            ["DRILL OVER: ${verdict} grade ${grade(model)} with ${model.score.to_str()}/${total.to_str()} right (pass mark ${pass_for(model).to_str()}), best streak ${model.best_streak.to_str()}, ${points(model).to_str()} pts, debt ${model.debt.to_str()}"]
        } else {
            spot = current_spot(model)
            [
                "Position ${(count + 1).to_str()}/${total.to_str()} - you are on roll, cube centered at 1, money play",
                "         6  5  4  3  2  1",
                board_row("Them:  ", spot.opp),
                board_row("You:   ", spot.me),
                race_line(spot),
            ]
        }
    hint = if model.hinted and !finished(model) { [hint_line(current_spot(model))] } else { [] }
    notice = if model.notice == 0 { [] } else { [notice_line(model)] }
    help = "Also typed: 1/2/3, no double, double, take, double, pass, z for undo, reset for restart, new <seed> (level and debt carry)"
    Str.join_with(List.concat(List.concat(List.concat([bar, title, goal], body), hint), List.concat(List.concat([review_line(model)], notice), [help])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

counts_json : List(U64) -> RocJson
counts_json = |counts| RocJson.Array(List.map(counts, |n| RocJson.Number(n.to_str())))

## The public projection: the current position without its equities or
## answer, and every answered position with its equities and verdict.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| {
    count = List.len(model.answers)
    current =
        if finished(model) {
            RocJson.Null
        } else {
            spot = current_spot(model)
            RocJson.Object([
                { key: "number", value: RocJson.Number((count + 1).to_str()) },
                { key: "me", value: counts_json(spot.me) },
                { key: "opp", value: counts_json(spot.opp) },
                { key: "me_pips", value: RocJson.Number(pips(spot.me).to_str()) },
                { key: "opp_pips", value: RocJson.Number(pips(spot.opp).to_str()) },
            ])
        }
    answered = List.map_with_index(model.answers, |choice, i| {
        spot = spot_at(List.get(model.order, i) ?? 0)
        RocJson.Object([
            { key: "me", value: counts_json(spot.me) },
            { key: "opp", value: counts_json(spot.opp) },
            { key: "answer", value: RocJson.String(choice) },
            { key: "best", value: RocJson.String(best_action(spot)) },
            { key: "right", value: RocJson.Bool(best_action(spot) == choice) },
            { key: "nd", value: RocJson.Number(spot.nd.to_str()) },
            { key: "dt", value: RocJson.Number(spot.dt.to_str()) },
        ])
    })
    done = finished(model)
    outcome = if !done { "in_progress" } else if !model.quit and model.score >= pass_for(model) { "won" } else { "lost" }
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("cube-drills") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "length", value: RocJson.Number(List.len(model.order).to_str()) },
            { key: "level", value: RocJson.Number(level_of(model).to_str()) },
            { key: "pass_mark", value: RocJson.Number(pass_for(model).to_str()) },
            { key: "debt", value: RocJson.Number(model.debt.to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "quit", value: RocJson.Bool(model.quit) },
            { key: "grade", value: RocJson.String(grade(model)) },
            { key: "points", value: RocJson.Number(points(model).to_str()) },
            { key: "current", value: current },
            { key: "answered", value: RocJson.Array(answered) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "streak", value: RocJson.Number(model.streak.to_str()) },
            { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
            { key: "finished", value: RocJson.Bool(done) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("cube-drills") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("${model.score.to_str()}/${count.to_str()} right, grade ${grade(model)}, best streak ${model.best_streak.to_str()}, debt ${model.debt.to_str()}") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and level fix the positions and
## the answers replay the drill. Score and streaks are kept as a check.
## Level, debt, hints, hinted, quit and notice are additive: a legacy
## snapshot without them restores as level 1 with no debt or hints.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "answers", value: RocJson.from_strings(model.answers) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
        { key: "level", value: RocJson.Number(level_of(model).to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "hinted", value: RocJson.Number(if model.hinted { "1" } else { "0" }) },
        { key: "quit", value: RocJson.Number(if model.quit { "1" } else { "0" }) },
        { key: "notice", value: RocJson.Number(model.notice.to_str()) },
    ]),
    "{}",
)

## Re-deal and replay; a non-canonical answer, a field outside its
## reachable bounds, or a score or streak that disagrees with the
## replay restores a fresh seed-zero drill.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        level = RocJson.get_number_u64_or(doc, "level", 1)
        debt = RocJson.get_number_u64_or(doc, "debt", 0)
        hints = RocJson.get_number_u64_or(doc, "hints", 0)
        hinted = RocJson.get_number_u64_or(doc, "hinted", 0)
        quit = RocJson.get_number_u64_or(doc, "quit", 0)
        notice = RocJson.get_number_u64_or(doc, "notice", 0)
        answers = RocJson.get_strings_or(doc, "answers", [])
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !RocJson.has_number_u64(doc, "seed") or level < 1 or level > 5 or debt > debt_cap or debt % 10 != 0 or hints > 5 or hinted > 1 or quit > 1 or notice > 11 or List.len(answers) > length_for(level) {
            init(0)
        } else {
            replayed = List.fold(answers, { model: deal(RocJson.get_number_u64_or(doc, "seed", 0), level, debt), ok: Bool.True }, |acc, choice| {
                next = answer(acc.model, choice)
                { model: next, ok: acc.ok and (choice == "nd" or choice == "dt" or choice == "dp") and List.len(next.answers) == List.len(acc.model.answers) + 1 }
            })
            m = replayed.model
            notice_ok =
                if notice == 3 { List.len(answers) >= length_for(level) or quit == 1 }
                else if notice == 4 { List.is_empty(answers) and quit == 0 }
                else if notice == 5 { List.len(answers) < length_for(level) and quit == 0 }
                else if notice == 6 { List.is_empty(answers) and hints == 0 and quit == 0 }
                else if notice == 8 { hinted == 1 and quit == 0 }
                else if notice == 9 { hints >= 5 and hinted == 0 and quit == 0 and List.len(answers) < length_for(level) }
                else if notice == 10 { quit == 1 }
                else { Bool.True }
            consistent = replayed.ok and notice_ok and !(hints * 30 > debt) and (hinted == 0 or hints >= 1) and (hinted == 0 or List.len(answers) < length_for(level)) and (quit == 0 or List.len(answers) < length_for(level)) and RocJson.get_number_u64_or(doc, "score", 0) == m.score and RocJson.get_number_u64_or(doc, "streak", 0) == m.streak and RocJson.get_number_u64_or(doc, "best_streak", 0) == m.best_streak
            if consistent { rebuild(m, notice, debt, hints, hinted == 1, quit == 1) } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

put : List(U64), U64, U64 -> List(U64)
put = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}


## ---- deterministic test oracle -------------------------------------------------

right_answers : Model -> List(Str)
right_answers = |model| List.map(model.order, |i| best_action(spot_at(i)))

## A wrong answer for each position: the next one round the cycle.
wrong_answers : Model -> List(Str)
wrong_answers = |model| List.map(right_answers(model), |a| if a == "nd" { "dt" } else if a == "dt" { "dp" } else { "nd" })

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Finish a drill with exactly k right answers, the rest wrong.
scored : Model, U64 -> Model
scored = |model, k| play(model, List.concat(List.take_first(right_answers(model), k), List.drop_first(wrong_answers(model), k)))

## The bank holds ten positions of each kind, every position has at least
## two checkers a side on points 1 to 6, and every decision is clear by at
## least 0.030 between the right answer and the next best.
expect List.len(List.keep_if(bank, |s| best_action(s) == "nd")) == 10
expect List.len(List.keep_if(bank, |s| best_action(s) == "dt")) == 10
expect List.len(List.keep_if(bank, |s| best_action(s) == "dp")) == 10
expect List.all(bank, |s| List.len(s.me) == 6 and List.len(s.opp) == 6 and List.fold(s.me, 0, |t, n| t + n) >= 2 and List.fold(s.opp, 0, |t, n| t + n) >= 2)
expect List.all(bank, |s| {
    take = if s.dt < 1000 { s.dt } else { 1000 }
    best = best_action(s)
    if best == "nd" {
        s.nd - take >= 30
    } else if best == "dt" {
        s.dt - s.nd >= 30 and 1000 - s.dt >= 30
    } else {
        1000 - s.nd >= 30 and s.dt - 1000 >= 30
    }
})

## The same seed deals the same ten distinct positions; different seeds
## usually differ.
expect init(5) == init(5)
expect List.len(init(5).order) == 10
expect List.all(RocList.range(0, 20), |seed| {
    order = init(seed).order
    List.all(order, |i| i < 30 and List.len(List.keep_if(order, |j| j == i)) == 1)
})
expect init(1).order != init(2).order
expect init(18446744073709551615).order != []
## Seed 0 deals the legacy drill; a seed one modulus up no longer copies it.
expect init(0).order == [8, 3, 27, 20, 22, 7, 11, 29, 25, 6]
expect init(2147483647).order != init(0).order

## Equities format as signed decimals.
expect equity(629) == "+0.629"
expect equity(-141) == "-0.141"
expect equity(1749) == "+1.749"
expect equity(0) == "+0.000"
expect equity(-1005) == "-1.005"
expect pips([1, 0, 0, 2, 0, 1]) == 15

## Refused moves show a notice and change nothing else: unknown words,
## extra-arg junk, unavailable buttons and off-button clicks alike.
expect {
    m = init(3)
    List.all(["", "double", "nd nd", "nd junk", "hint junk", "quit junk", "new", "new x", "new 8 junk", "restart", "undo", "next", Pointer.click("secondary", 0, 0), Pointer.click("primary", 9, 0), Pointer.click("primary", 0, 1), "{not json"], |bad| {
        after = update(m, 0, bad)
        after.notice != 0 and after.answers == m.answers and after.score == m.score and after.debt == m.debt and after.hints == m.hints and Str.contains(view(after), "Notice:")
    })
}

## Right answers all the way win with grade S; answers after the drill
## are refused with a notice, not silently dropped.
expect {
    m0 = init(7)
    done = play(m0, right_answers(m0))
    done.score == 10 and done.streak == 10 and done.best_streak == 10 and finished(done) and grade(done) == "S" and points(done) == 1250 and update(done, 0, "nd").notice == 3 and update(done, 0, "nd").answers == done.answers and Str.contains(records(done), "\"outcome\":\"won\"")
}

## Wrong answers score nothing, grade F and lose; a wrong answer
## resets the streak, and nine right is grade A.
expect {
    m0 = init(7)
    done = play(m0, wrong_answers(m0))
    done.score == 0 and done.best_streak == 0 and grade(done) == "F" and Str.contains(records(done), "\"outcome\":\"lost\"")
}
expect {
    m0 = init(9)
    right = right_answers(m0)
    wrong = wrong_answers(m0)
    moves = List.concat(List.concat(List.take_first(right, 3), List.sublist(wrong, { start: 3, len: 1 })), List.drop_first(right, 4))
    done = play(m0, moves)
    done.score == 9 and done.streak == 6 and done.best_streak == 6 and grade(done) == "A" and Str.contains(records(done), "\"outcome\":\"won\"")
}

## Every grade from S to F is reachable in a level-1 drill.
expect List.map([10, 9, 8, 7, 5, 3, 1], |k| grade(scored(init(7), k))) == ["S", "A", "B", "C", "D", "E", "F"]

## Button clicks alone can win and lose, then press [next] or [restart].
expect {
    m0 = init(11)
    xs = List.map(right_answers(m0), |a| if a == "nd" { 0 } else if a == "dt" { 1 } else { 2 })
    won = play(m0, List.map(xs, |x| Pointer.click("primary", x, 0)))
    lost = play(m0, List.map(wrong_answers(m0), |a| Pointer.click("primary", if a == "nd" { 0 } else if a == "dt" { 1 } else { 2 }, 0)))
    next = update(won, 0, Pointer.click("primary", 0, 0))
    retry = update(won, 0, Pointer.click("primary", 1, 0))
    won == play(m0, right_answers(m0)) and grade(won) == "S" and lost.score == 0 and grade(lost) == "F"
    and level_of(next) == 2 and List.len(next.order) == 12 and retry.seed == m0.seed and retry.answers == [] and retry.debt == 40
}

## The records never show the current position's equities or answer.
expect {
    m0 = init(4)
    List.all(RocList.range(0, 10), |k| {
        m = play(m0, List.take_first(right_answers(m0), k))
        text = records(m)
        current_part = Str.split_on(text, "\"answered\"")
        head = List.get(current_part, 0) ?? ""
        !Str.contains(head, "\"nd\"") and !Str.contains(head, "\"dt\"") and !Str.contains(head, "\"best\"")
    })
}

## Snapshot and restore round-trip at every step, and a restored drill
## finishes with the same result.
expect {
    m0 = init(21)
    moves = List.concat(List.take_first(wrong_answers(m0), 2), List.drop_first(right_answers(m0), 2))
    steps = List.fold(moves, [m0], |acc, move| List.append(acc, update(List.last(acc) ?? m0, 0, move)))
    List.all(steps, |m| restore(snapshot(m)) == m) and play(restore(snapshot(List.get(steps, 5) ?? m0)), List.drop_first(moves, 5)) == (List.last(steps) ?? m0)
}

## Additive fields round-trip; legacy snapshots still restore, and
## unreachable or non-canonical snapshots restore a fresh seed-zero drill.
expect {
    hinted = update(init(5), 0, "hint")
    quit_model = update(update(init(5), 0, "nd"), 0, "quit")
    noticed = update(init(5), 0, "bogus")
    level2 = update(play(init(5), right_answers(init(5))), 0, "next")
    List.all([hinted, quit_model, noticed, level2], |m| restore(snapshot(m)) == m)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0}") == init(3)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[\"junk\"],\"score\":0,\"streak\":0,\"best_streak\":0}") == init(0)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0,\"debt\":601}") == init(0)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0,\"debt\":35}") == init(0)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0,\"hints\":1,\"hinted\":1}") == init(0)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0,\"level\":0}") == init(0)
    and restore("{\"version\":1,\"seed\":3,\"answers\":[],\"score\":0,\"streak\":0,\"best_streak\":0,\"notice\":99}") == init(0)
}
expect restore("{}") == init(0)
expect restore("{\"version\":1,\"seed\":3,\"answers\":[\"nd\"],\"score\":5,\"streak\":0,\"best_streak\":0}") == init(0)

## The Buttons row is verbatim and state-aware in every phase; typed
## commands match it case-insensitively, comma spellings included.
expect {
    m0 = init(2)
    played = update(m0, 0, "take")
    hinted = update(m0, 0, "HINT")
    done = play(m0, right_answers(m0))
    Str.contains(view(m0), "Buttons: [nd] [dt] [dp] [hint] [quit]")
    and Str.contains(view(m0), "GOAL: 8/10") and Str.contains(view(m0), "DANGER:")
    and Str.contains(view(m0), "Position 1/10") and Str.contains(view(m0), "Race:")
    and Str.contains(view(played), "Buttons: [nd] [dt] [dp] [hint] [undo] [restart] [quit]")
    and Str.contains(view(played), "Last (1): you said double/take.") and Str.contains(view(played), "D/P +1.000")
    and Str.contains(view(hinted), "Buttons: [nd] [dt] [dp] [restart] [quit]")
    and Str.contains(view(hinted), "Hint (debt +30):")
    and Str.contains(view(done), "Buttons: [next] [restart]") and Str.contains(view(done), "grade S")
    and update(m0, 0, "ND").answers == update(m0, 0, "nd").answers
    and update(m0, 0, "Double, Take").answers == ["dt"]
    and update(m0, 0, "1").answers == ["nd"] and update(m0, 0, "2").answers == ["dt"] and update(m0, 0, "3").answers == ["dp"]
}

## Restart preserves seed and level but charges debt; `new` keeps level
## and debt too, and is free only before any progress.
expect {
    m0 = init(6)
    played = update(m0, 0, "nd")
    restarted = update(played, 0, "restart")
    redealt = update(played, 0, "new 8")
    restarted.seed == m0.seed and restarted.order == m0.order and restarted.answers == [] and restarted.debt == 40
    and redealt.seed == 8 and redealt.debt == 40 and level_of(redealt) == 1
    and update(m0, 0, "new 8") == init(8)
}

## `next` escalates 10, 12, 15, 18, 20 and then holds at level 5,
## carrying debt with it.
expect {
    l1 = play(init(6), right_answers(init(6)))
    l2 = update(l1, 0, "next")
    l3 = update(play(l2, right_answers(l2)), 0, "next")
    l4 = update(play(l3, right_answers(l3)), 0, "next")
    l5 = update(play(l4, right_answers(l4)), 0, "next")
    l6 = update(play(l5, right_answers(l5)), 0, "next")
    List.map([l2, l3, l4, l5, l6], |m| List.len(m.order)) == [12, 15, 18, 20, 20]
    and pass_for(l2) == 10 and pass_for(l5) == 16 and update(init(6), 0, "next").notice == 5
}

## Hints cost capped debt, once per position and five per drill; the
## debt survives restart and caps the grade even on a perfect drill.
expect {
    m0 = init(6)
    hinted = update(m0, 0, "hint")
    right = right_answers(m0)
    five = play(m0, ["hint", List.get(right, 0) ?? "", "hint", List.get(right, 1) ?? "", "hint", List.get(right, 2) ?? "", "hint", List.get(right, 3) ?? "", "hint", List.get(right, 4) ?? ""])
    perfect = play(hinted, right)
    hinted.debt == 30 and points(hinted) == 0 and update(hinted, 0, "hint").notice == 8 and update(hinted, 0, "hint").debt == 30
    and five.hints == 5 and five.debt == 150 and update(five, 0, "hint").notice == 9
    and update(hinted, 0, "restart").debt == 70 and update(hinted, 0, "restart").hints == 0
    and perfect.score == 10 and grade(perfect) == "B" and points(perfect) == 1220
    and update(perfect, 0, "next").debt == 30
}

## Undo charges debt, keeps spent hints spent, and cannot farm an S.
expect {
    m0 = init(6)
    played = play(m0, List.take_first(right_answers(m0), 1))
    undone = update(played, 0, "undo")
    hinted = play(m0, ["hint", List.get(right_answers(m0), 0) ?? ""])
    perfect = play(undone, right_answers(m0))
    undone.answers == [] and undone.debt == 50 and update(m0, 0, "undo").notice == 4
    and update(hinted, 0, "undo").debt == 80 and update(hinted, 0, "undo").hints == 1
    and perfect.score == 10 and grade(perfect) == "B" and points(perfect) == 1200
}

## Quit is a final loss: no undo or answer unlocks it, unanswered
## positions stay hidden, and `next` still carries the debt onward.
expect {
    m0 = init(6)
    quit_model = update(play(m0, List.take_first(right_answers(m0), 8)), 0, "quit")
    quit_model.quit and grade(quit_model) == "F" and Str.contains(records(quit_model), "\"outcome\":\"lost\"")
    and Str.contains(records(quit_model), "\"current\":null")
    and update(quit_model, 0, "undo").notice == 10 and update(quit_model, 0, "nd").notice == 3
    and update(quit_model, 0, "quit").notice == 10 and level_of(update(quit_model, 0, "next")) == 2
    and update(quit_model, 0, "restart").debt == 40
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
