import lib.RocText

# Quiet March: two caravans race for one bridge with sealed plans.
#
# A road of seven cells runs between the caravans; cell 3 is the bridge. Each
# round both sides seal a plan of two destination cells and a bid from their
# purse, which starts at 10. Side A types its plan first and the view hides
# it until side B has sealed theirs; then both resolve at once. A side whose
# plan touches the bridge claims it, and when both do the higher bid wins and
# an equal bid leaves it empty. Every bid is spent, won or lost. The bridge
# scores a point; the first side to 3 points wins, and after 7 rounds the
# higher score wins or the game is drawn.
#
# A plan is typed as three numbers: two cells from 0 to 6 and a bid, such as
# "2 3 4". "reset" starts again. Snapshots replay the sealed plans.
# Typing "cpu" before the first plan makes caravan B a deterministic
# CPU rival (escalating bids, match-point surges, save/bluff rounds
# while ahead) so a solo player gets a real game.

Plan : { moves : List(U64), bid : U64 }
Resolution : { valid : Bool, first_moves : List(U64), second_moves : List(U64), bridge : Str }

Model : {
    seed : U64,
    round : U64,
    score_a : U64,
    score_b : U64,
    purse_a : U64,
    purse_b : U64,
    sealed : List(U64),
    last : Resolution,
    phase : Str,
    winner : Str,
    cpu : Bool,
    path : Str,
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
}

bridge_cell : U64
bridge_cell = 3

target : U64
target = 3

last_round : U64
last_round = 7

purse : U64
purse = 10

empty : Resolution
empty = { valid: Bool.False, first_moves: [], second_moves: [], bridge: "" }

valid_plan : Plan -> Bool
valid_plan = |plan| List.len(plan.moves) == 2 and List.all(plan.moves, |cell| cell < 7)

# Resolve both immutable plans together. Only contention at the central bridge
# is adjudicated by bids; a tie deliberately leaves it unoccupied.
resolve : Plan, Plan -> Resolution
resolve = |first, second|
    if !valid_plan(first) or !valid_plan(second) {
        empty
    } else {
        first_bridge = List.any(first.moves, |cell| cell == bridge_cell)
        second_bridge = List.any(second.moves, |cell| cell == bridge_cell)
        bridge =
            if first_bridge and second_bridge {
                if first.bid > second.bid { "A" } else if second.bid > first.bid { "B" } else { "" }
            } else if first_bridge {
                "A"
            } else if second_bridge {
                "B"
            } else {
                ""
            }
        { valid: Bool.True, first_moves: first.moves, second_moves: second.moves, bridge }
    }

init : U64 -> Model
init = |seed| {
    seed,
    round: 1,
    score_a: 0,
    score_b: 0,
    purse_a: purse,
    purse_b: purse,
    sealed: [],
    last: empty,
    phase: "in_progress",
    winner: "",
    cpu: Bool.False,
    path: "",
}

## ---- typed plans --------------------------------------------------------------


## Whitespace-separated words of the line.
words : Str -> List(Str)
words = |line| {
    out = List.fold(Str.to_utf8(line), { done: [], word: [] }, |acc, b|
        if b == 32 or b == 9 or b == 10 or b == 13 {
            if List.len(acc.word) == 0 { acc } else { { done: List.append(acc.done, RocText.text_of(acc.word)), word: [] } }
        } else {
            { ..acc, word: List.append(acc.word, b) }
        })
    if List.len(out.word) == 0 { out.done } else { List.append(out.done, RocText.text_of(out.word)) }
}

## Two cells and a bid, or an empty list when the line is not a plan.
parse_plan : Str -> List(U64)
parse_plan = |line| {
    parts = words(line)
    numbers = List.map(parts, |w| U64.from_str(w) ?? 1000)
    if List.len(parts) == 3 and List.all(numbers, |n| n < 1000) { numbers } else { [] }
}

## ---- rounds -------------------------------------------------------------------

purse_of : Model, Bool -> U64
purse_of = |m, first| if first { m.purse_a } else { m.purse_b }

acceptable : Model, List(U64) -> Bool
acceptable = |m, plan| {
    first = List.len(m.sealed) == 0
    a = List.get(plan, 0) ?? 9
    b = List.get(plan, 1) ?? 9
    bid = List.get(plan, 2) ?? 1000
    List.len(plan) == 3 and a < 7 and b < 7 and bid <= purse_of(m, first)
}

settle : Model, List(U64), List(U64) -> Model
settle = |m, first, second| {
    a = { moves: List.take_first(first, 2), bid: List.get(first, 2) ?? 0 }
    b = { moves: List.take_first(second, 2), bid: List.get(second, 2) ?? 0 }
    out = resolve(a, b)
    score_a = if out.bridge == "A" { m.score_a + 1 } else { m.score_a }
    score_b = if out.bridge == "B" { m.score_b + 1 } else { m.score_b }
    winner =
        if score_a >= target { "A" }
        else if score_b >= target { "B" }
        else if m.round >= last_round {
            if score_a > score_b { "A" } else if score_b > score_a { "B" } else { "draw" }
        } else { "" }
    {
        ..m,
        round: if winner == "" { m.round + 1 } else { m.round },
        score_a,
        score_b,
        purse_a: m.purse_a - a.bid,
        purse_b: m.purse_b - b.bid,
        sealed: [],
        last: out,
        phase: if winner == "" { "in_progress" } else { "finished" },
        winner,
    }
}

plan_text : List(U64) -> Str
plan_text = |plan| Str.join_with(List.map(plan, |n| n.to_str()), " ")

# CPU caravan B: contests the bridge with bids that escalate by
# round and by how far A has scored, surges at match point, and
# saves its purse with a bluff round while ahead. Deterministic in
# (seed, round, scores, purses) so snapshot replay is canonical.
cpu_plan : Model -> List(U64)
cpu_plan = |m|
    if m.score_b > m.score_a and m.round % 3 == 0 {
        [0, 6, 0]
    } else {
        surge = if m.score_a + 1 >= target or m.score_b + 1 >= target { 2 } else { 0 }
        want = 1 + (m.round - 1) / 2 + m.score_a + surge
        bid = if want < m.purse_b { want } else { m.purse_b }
        [bridge_cell, (m.round + m.seed) % 7, bid]
    }

update : Model, U64, Str -> Model
update = |m, _player, event|
    if event == "reset" {
        init(m.seed)
    } else if m.phase != "in_progress" {
        m
    } else if event == "cpu" and m.path == "" {
        { ..m, cpu: !m.cpu }
    } else {
        plan = parse_plan(event)
        if !acceptable(m, plan) {
            m
        } else {
            path = if m.path == "" { plan_text(plan) } else { "${m.path};${plan_text(plan)}" }
            if m.cpu and List.len(m.sealed) == 0 {
                settle({ ..m, path }, plan, cpu_plan(m))
            } else if List.len(m.sealed) == 0 {
                { ..m, sealed: plan, path }
            } else {
                settle({ ..m, path }, m.sealed, plan)
            }
        }
    }

## ---- view -----------------------------------------------------------------------

road : Model -> Str
road = |m| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6], |c| {
        owner = if c == bridge_cell and m.last.bridge != "" { m.last.bridge } else if c == bridge_cell { "=" } else { "." }
        owner
    })
    Str.join_with(cells, "")
}

notice : Model -> Str
notice = |m|
    if m.phase == "finished" {
        if m.winner == "draw" { "The march ends in a draw." } else { "Caravan ${m.winner} wins the march!" }
    } else if m.cpu {
        "Solo vs CPU caravan B: seal two cells and a bid, such as 2 3 4."
    } else if List.len(m.sealed) == 0 {
        "Caravan A: seal two cells and a bid, such as 2 3 4. (type cpu for solo)"
    } else {
        "Caravan A has sealed its plan. Caravan B: seal two cells and a bid."
    }

last_line : Model -> Str
last_line = |m|
    if !m.last.valid {
        "No round resolved yet."
    } else {
        held = if m.last.bridge == "" { "the bridge stayed empty" } else { "caravan ${m.last.bridge} took the bridge" }
        "Last round: A went ${plan_text(m.last.first_moves)}, B went ${plan_text(m.last.second_moves)}; ${held}."
    }

view : Model -> Str
view = |m|
    "QUIET MARCH  Round ${m.round.to_str()} of ${last_round.to_str()}  A ${m.score_a.to_str()} (purse ${m.purse_a.to_str()})  B ${m.score_b.to_str()} (purse ${m.purse_b.to_str()})\nRoad 0123456: ${road(m)}\n${last_line(m)}\n${notice(m)}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    outcome = if m.phase == "finished" { m.winner } else { "in_progress" }
    sealed = if List.len(m.sealed) == 0 { "false" } else { "true" }
    cpu = if m.cpu { "true" } else { "false" }
    result = "{\"app_id\":\"quiet-march\",\"result_kind\":\"completion\",\"players\":[\"A\",\"B\"],\"outcome\":\"${outcome}\",\"summary\":\"Quiet March round ${m.round.to_str()}: A ${m.score_a.to_str()}, B ${m.score_b.to_str()}\"}"
    "{\"round\":${m.round.to_str()},\"score_a\":${m.score_a.to_str()},\"score_b\":${m.score_b.to_str()},\"purse_a\":${m.purse_a.to_str()},\"purse_b\":${m.purse_b.to_str()},\"sealed\":${sealed},\"cpu\":${cpu},\"bridge\":\"${m.last.bridge}\",\"phase\":\"${m.phase}\",\"winner\":\"${m.winner}\",\"app_result\":${result}}"
}

wants : Model -> Str
wants = |_m| "{}"

## ---- snapshot -----------------------------------------------------------------

## Sealed plans in order, separated by semicolons.
snapshot : Model -> Str
snapshot = |m| "${if m.cpu { "QM2" } else { "QM1" }}:${m.seed.to_str()}:${m.path}"

split_on : Str, U8 -> List(Str)
split_on = |text, sep| {
    out = List.fold(Str.to_utf8(text), { done: [], part: [] }, |acc, b|
        if b == sep { { done: List.append(acc.done, RocText.text_of(acc.part)), part: [] } } else { { ..acc, part: List.append(acc.part, b) } })
    List.append(out.done, RocText.text_of(out.part))
}

restore : Str -> Model
restore = |text| {
    parts = split_on(text, 58)
    prefix = List.first(parts) ?? ""
    if List.len(parts) != 3 or (prefix != "QM1" and prefix != "QM2") {
        init(0)
    } else {
        seed = U64.from_str(List.get(parts, 1) ?? "") ?? 0
        tape = List.get(parts, 2) ?? ""
        plans = if tape == "" { [] } else { split_on(tape, 59) }
        start = { ..init(seed), cpu: prefix == "QM2" }
        replay = List.fold(plans, start, |m, p| update(m, 1, p))
        if snapshot(replay) == text { replay } else { init(0) }
    }
}

## ---- tests ------------------------------------------------------------------------

# Independent decision table: expected bridge results are literal outcomes,
# not computed by duplicating resolve's bid comparison.
bridge_cases : List({ first : Plan, second : Plan, expected : Str })
bridge_cases = [
    { first: { moves: [2, 3], bid: 4 }, second: { moves: [3, 4], bid: 4 }, expected: "" },
    { first: { moves: [2, 3], bid: 5 }, second: { moves: [3, 4], bid: 2 }, expected: "A" },
    { first: { moves: [2, 3], bid: 1 }, second: { moves: [3, 4], bid: 6 }, expected: "B" },
    { first: { moves: [1, 2], bid: 0 }, second: { moves: [3, 4], bid: 99 }, expected: "B" },
]

expect List.all(bridge_cases, |case| resolve(case.first, case.second).bridge == case.expected)
expect {
    a = { moves: [2, 3], bid: 4 }
    b = { moves: [3, 4], bid: 4 }
    once = resolve(a, b)
    twice = resolve(a, b)
    once == twice and once.bridge == "" and once.first_moves == [2, 3] and once.second_moves == [3, 4]
}
expect !resolve({ moves: [2], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 7], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 3], bid: 4 }, { moves: [3, 4, 5], bid: 4 }).valid

play : Model, List(Str) -> Model
play = |m, lines| List.fold(lines, m, |s, line| update(s, 1, line))

# A seals first and the view hides the plan; B's plan resolves the round.
expect {
    half = update(init(0), 1, "2 3 4")
    full = update(half, 2, "3 4 2")
    half.sealed == [2, 3, 4] and half.round == 1 and !Str.contains(view(half), "2 3 4")
    and Str.contains(view(half), "Caravan A has sealed its plan.")
    and full.round == 2 and full.score_a == 1 and full.score_b == 0 and full.purse_a == 6 and full.purse_b == 8
    and full.last.bridge == "A" and full.sealed == [] and Str.contains(view(full), "caravan A took the bridge")
}

# Bad plans and overspending are refused.
expect {
    fresh = init(0)
    update(fresh, 1, "2 7 1") == fresh and update(fresh, 1, "2 3") == fresh and update(fresh, 1, "2 3 11") == fresh
    and update(fresh, 1, "a b c") == fresh and update(fresh, 1, "2 3 4 5") == fresh and update(fresh, 1, "  2   3  10 ").sealed == [2, 3, 10]
}

# First to three bridges wins; afterwards input is ignored.
expect {
    won = play(init(0), ["3 3 2", "0 1 0", "3 3 2", "0 1 0", "3 3 2", "0 1 0"])
    won.phase == "finished" and won.winner == "A" and won.score_a == 3 and won.round == 3 and won.purse_a == 4
    and update(won, 1, "3 3 0") == won and Str.contains(view(won), "Caravan A wins the march!")
    and Str.contains(records(won), "\"outcome\":\"A\"") and update(won, 1, "reset") == init(0)
}

# Seven rounds of ties end in a draw.
expect {
    tie = play(init(0), List.repeat("3 3 0", 14))
    tie.phase == "finished" and tie.winner == "draw" and tie.round == 7 and tie.score_a == 0 and tie.score_b == 0
    and Str.contains(view(tie), "The march ends in a draw.")
}

# Solo CPU: B answers immediately, bids escalate, match point surges,
# and a leading CPU saves its purse on a bluff round.
expect {
    solo = update(update(init(0), 1, "cpu"), 1, "2 3 4")
    solo.cpu and solo.round == 2 and solo.score_a == 1 and solo.purse_b == 9 and solo.sealed == []
    and update(update(init(0), 1, "cpu"), 1, "cpu") == init(0)
    and Str.contains(view(update(init(0), 1, "cpu")), "Solo vs CPU")
}
expect {
    surge = update({ ..init(0), cpu: Bool.True, score_a: 2, round: 5, path: "3 3 0" }, 1, "3 3 6")
    bluff = update({ ..init(0), cpu: Bool.True, score_b: 1, round: 3, path: "3 3 0" }, 1, "3 3 0")
    solo = play(update(init(4), 1, "cpu"), ["3 3 3", "3 3 3"])
    surge.score_b == 1 and surge.purse_b == 3
    and bluff.score_a == 1 and bluff.purse_b == 10
    and restore(snapshot(solo)) == solo
}

# Snapshots replay the sealed plans, half-sealed rounds included.
expect {
    half = play(init(4), ["2 3 4", "3 4 2", "1 3 5"])
    snapshot(half) == "QM1:4:2 3 4;3 4 2;1 3 5" and restore(snapshot(half)) == half
    and restore("QM1:0:") == init(0) and restore("QM1:0:2 3 99") == init(0) and restore("bad") == init(0)
}
