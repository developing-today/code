import lib.RocJson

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
## `nd` is higher still; otherwise double when `dt` beats `nd`. The bank
## holds ten positions of each kind, each clear by at least 0.030.
##
## Scoring: one point per right answer, with a streak that resets on a
## wrong one. The drill ends after ten answers; eight or more right is a
## pass. Every answer is a pure transition, and anything else (an unknown
## command, an answer after the drill ends) leaves the state unchanged.

Spot : { me : List(U64), opp : List(U64), nd : I64, dt : I64 }

Model : {
    seed : U64,
    order : List(U64),
    answers : List(Str),
    score : U64,
    streak : U64,
    best_streak : U64,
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

drill_length : U64
drill_length = 10

pass_mark : U64
pass_mark = 8

## ---- deal ----------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    seed,
    order: List.take_first(shuffle(range(0, List.len(bank)), seed), drill_length),
    answers: [],
    score: 0,
    streak: 0,
    best_streak: 0,
}

## A seeded Fisher-Yates shuffle with a small linear congruential generator;
## the seed is reduced first so the products stay well inside 64 bits.
shuffle : List(U64), U64 -> List(U64)
shuffle = |items, seed| {
    steps = List.map_with_index(items, |_v, i| List.len(items) - 1 - i)
    start = seed % 2147483647 + 1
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
pips = |counts| List.fold(range(0, List.len(counts)), 0, |acc, i| acc + (List.get(counts, i) ?? 0) * (i + 1))

finished : Model -> Bool
finished = |model| List.len(model.answers) >= List.len(model.order)

current_spot : Model -> Spot
current_spot = |model| spot_at(List.get(model.order, List.len(model.answers)) ?? 0)

## ---- moves ---------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = Str.join_with(List.map(args, lower), " ")
    if command == "restart" {
        if List.is_empty(model.answers) { model } else { init(model.seed) }
    } else if List.len(args) == 2 and lower(List.get(args, 0) ?? "") == "new" {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(seed) => init(seed)
            Err(_) => model
        }
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        answer(model, canonical(command))
    }
}

## Accepted spellings of the three answers; anything else maps to "".
canonical : Str -> Str
canonical = |command| {
    if command == "nd" or command == "no" or command == "no double" {
        "nd"
    } else if command == "dt" or command == "take" or command == "double take" or command == "double/take" {
        "dt"
    } else if command == "dp" or command == "pass" or command == "double pass" or command == "double/pass" {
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
        }
    }
}

## A primary click on the answer bar (row 0) picks an answer: x = 0 is no
## double, 1 is double/take and 2 is double/pass.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        valid = string_field(event, "type") == "pointer" and string_field(event, "event") == "release" and bool_field(event, "is_click") and string_field(event, "button") == "primary" and has_numeric_field(event, "x") and has_numeric_field(event, "y")
        x = number_field(event, "x")
        if !valid or number_field(event, "y") != 0 or x > 2 {
            model
        } else {
            answer(model, List.get(["nd", "dt", "dp"], x) ?? "")
        }
    }
    Err(_) => model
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
        if n == 0 { "  ." } else { pad_left(n.to_str(), 3) }
    })
    "${label}${Str.join_with(cells, "")}  pips ${pips(counts).to_str()}"
}

review_line : Model -> Str
review_line = |model| {
    count = List.len(model.answers)
    if count == 0 {
        "Answer the cube decision for the position above."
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
    title = "CUBE DRILLS seed=${model.seed.to_str()} - score ${model.score.to_str()}/${count.to_str()} - streak ${model.streak.to_str()} (best ${model.best_streak.to_str()})"
    bar = "[ nd ] [ dt ] [ dp ]   no double / double, take / double, pass"
    body =
        if finished(model) {
            verdict = if model.score >= pass_mark { "PASSED" } else { "NOT PASSED" }
            ["DRILL OVER: ${verdict} with ${model.score.to_str()}/${total.to_str()} right (pass mark ${pass_mark.to_str()}), best streak ${model.best_streak.to_str()}"]
        } else {
            spot = current_spot(model)
            [
                "Position ${(count + 1).to_str()}/${total.to_str()} - you are on roll, cube centered at 1, money play",
                "         6  5  4  3  2  1",
                board_row("Them:  ", spot.opp),
                board_row("You:   ", spot.me),
            ]
        }
    help = "nd | dt | dp (or: no double, take, pass), restart, new <seed>"
    Str.join_with(List.concat(List.concat([bar, title], body), [review_line(model), help]), "\n")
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
records = |model| {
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
    outcome = if !done { "in_progress" } else if model.score >= pass_mark { "won" } else { "lost" }
    encode(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("cube-drills") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "length", value: RocJson.Number(List.len(model.order).to_str()) },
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
                    { key: "summary", value: RocJson.String("${model.score.to_str()}/${count.to_str()} right, best streak ${model.best_streak.to_str()}") },
                ]),
            },
        ]),
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the ten positions and the
## answers replay the drill. The score and streaks are kept as a check.
snapshot : Model -> Str
snapshot = |model| encode(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "answers", value: RocJson.Array(List.map(model.answers, |a| RocJson.String(a))) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
    ]),
)

## Re-deal and replay; an answer that does not apply, or a score or streak
## that disagrees with the replay, restores a fresh seed-zero drill.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if number_field(doc, "version") != 1 or !has_numeric_field(doc, "seed") {
            init(0)
        } else {
            replayed = List.fold(strings_field(doc, "answers"), { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, choice| {
                next = answer(acc.model, choice)
                { model: next, ok: acc.ok and List.len(next.answers) == List.len(acc.model.answers) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and number_field(doc, "score") == m.score and number_field(doc, "streak") == m.streak and number_field(doc, "best_streak") == m.best_streak
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

put : List(U64), U64, U64 -> List(U64)
put = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

pad_left : Str, U64 -> Str
pad_left = |text, width| {
    len = Str.count_utf8_bytes(text)
    if len >= width { text } else { "${Str.join_with(List.repeat(" ", width - len), "")}${text}" }
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

right_answers : Model -> List(Str)
right_answers = |model| List.map(model.order, |i| best_action(spot_at(i)))

## A wrong answer for each position: the next one round the cycle.
wrong_answers : Model -> List(Str)
wrong_answers = |model| List.map(right_answers(model), |a| if a == "nd" { "dt" } else if a == "dt" { "dp" } else { "nd" })

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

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
expect List.all(range(0, 20), |seed| {
    order = init(seed).order
    List.all(order, |i| i < 30 and List.len(List.keep_if(order, |j| j == i)) == 1)
})
expect init(1).order != init(2).order
expect init(18446744073709551615).order != []

## Equities format as signed decimals.
expect equity(629) == "+0.629"
expect equity(-141) == "-0.141"
expect equity(1749) == "+1.749"
expect equity(0) == "+0.000"
expect equity(-1005) == "-1.005"
expect pips([1, 0, 0, 2, 0, 1]) == 15

## Illegal moves leave the state unchanged.
expect {
    m = init(3)
    List.all(["", "double", "nd nd", "new", "new x", "restart", click("secondary", 0, 0), click("primary", 3, 0), click("primary", 0, 1), "{not json"], |bad| update(m, 0, bad) == m)
}

## Right answers all the way pass with a streak of ten; the drill then
## rejects further answers.
expect {
    m0 = init(7)
    done = play(m0, right_answers(m0))
    done.score == 10 and done.streak == 10 and done.best_streak == 10 and finished(done) and update(done, 0, "nd") == done and Str.contains(records(done), "\"outcome\":\"won\"")
}

## Wrong answers score nothing and lose; a wrong answer resets the streak.
expect {
    m0 = init(7)
    done = play(m0, wrong_answers(m0))
    done.score == 0 and done.best_streak == 0 and Str.contains(records(done), "\"outcome\":\"lost\"")
}
expect {
    m0 = init(9)
    right = right_answers(m0)
    wrong = wrong_answers(m0)
    moves = List.concat(List.concat(List.take_first(right, 3), List.sublist(wrong, { start: 3, len: 1 })), List.drop_first(right, 4))
    done = play(m0, moves)
    done.score == 9 and done.streak == 6 and done.best_streak == 6 and Str.contains(records(done), "\"outcome\":\"won\"")
}

## Clicks on the answer bar answer like the typed commands.
expect {
    m0 = init(11)
    xs = List.map(right_answers(m0), |a| if a == "nd" { 0 } else if a == "dt" { 1 } else { 2 })
    by_click = play(m0, List.map(xs, |x| click("primary", x, 0)))
    by_click == play(m0, right_answers(m0))
}

## The records never show the current position's equities or answer.
expect {
    m0 = init(4)
    List.all(range(0, 10), |k| {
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
expect restore("{}") == init(0)
expect restore("{\"version\":1,\"seed\":3,\"answers\":[\"nd\"],\"score\":5,\"streak\":0,\"best_streak\":0}") == init(0)

## The view shows the position, the answer bar and, after an answer, the review.
expect {
    m0 = init(2)
    v0 = view(m0)
    v1 = view(update(m0, 0, "take"))
    Str.contains(v0, "Position 1/10") and Str.contains(v0, "[ nd ] [ dt ] [ dp ]") and Str.contains(v1, "Last (1): you said double/take.") and Str.contains(v1, "D/P +1.000")
}

## Restart deals the same drill again; new picks another seed.
expect {
    m0 = init(6)
    played = update(m0, 0, "nd")
    update(played, 0, "restart") == m0 and update(played, 0, "new 8") == init(8)
}
