# Mirror Market: trade reflections until your row of stalls mirrors the north row.
#
# A street market has a row of stalls on each side. Every stall hangs a sign
# with its ware (a letter) and the way the sign faces (< or >). Your south row
# must be the reflection of the north row: the same stalls read right to left,
# with every sign turned the other way.
#
# A trade picks two stalls and mirrors the span between them: the stalls in it
# swap ends and every sign in it turns around. Picking the same stall twice
# turns just that one sign. Trading the same pair twice puts the display back.
#
# The Tutorial is one fixed four-stall street, two trades from solved. Normal
# (five stalls) and Hard (six) are dealt from the seed: the north row is
# shuffled, the south row starts as its reflection and is mixed by Par random
# trades, more if it would end one trade from solved. Mixing by trades is the
# proof that every street has a legal solution.
#
# Stall values are the ware times two plus the facing: 0 for < and 1 for >.
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocText
import lib.RocList

Model : {
    seed : U64, difficulty : U64, north : List(U64), south : List(U64), goal : List(U64),
    par : U64, cursor : U64, pick : U64, stack : List(U64), phase : Str, path : Str, hints : U64,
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

max_path : U64
max_path = 600

seed_count : U64
seed_count = 90


## ---- reflections ---------------------------------------------------------------

## Turn a sign around.
turn : U64 -> U64
turn = |v| if v % 2 == 0 { v + 1 } else { v - 1 }

## Mirror the stalls from lo to hi: they swap ends and every sign turns.
mirror_span : List(U64), U64, U64 -> List(U64)
mirror_span = |row, lo, hi| List.map_with_index(row, |v, k| if k >= lo and k <= hi { turn(List.get(row, lo + hi - k) ?? 0) } else { v })

## The north row read right to left with every sign turned.
target_of : List(U64) -> List(U64)
target_of = |north| {
    n = List.len(north)
    List.map_with_index(north, |_v, i| turn(List.get(north, n - 1 - i) ?? 0))
}

## One trade from the goal.
near : List(U64), List(U64) -> Bool
near = |row, goal| {
    n = List.len(row)
    List.any(RocList.indices(n), |i| List.any(RocList.indices(n), |j| j >= i and mirror_span(row, i, j) == goal))
}

## ---- dealing --------------------------------------------------------------------

Dealt : { rng : U64, row : List(U64) }

shuffle : List(U64), U64, List(U64) -> Dealt
shuffle = |pool, rng, acc|
    if List.is_empty(pool) {
        { rng, row: acc }
    } else {
        d = Rng.park_miller_sample(rng, List.len(pool))
        picked = List.get(pool, d.index) ?? 0
        rest = List.concat(List.take_first(pool, d.index), List.drop_first(pool, d.index + 1))
        shuffle(rest, d.rng, List.append(acc, picked))
    }

face : List(U64), U64, U64, List(U64) -> Dealt
face = |wares, i, rng, acc|
    if i >= List.len(wares) {
        { rng, row: acc }
    } else {
        d = Rng.park_miller_sample(rng, 2)
        face(wares, i + 1, d.rng, List.append(acc, (List.get(wares, i) ?? 0) * 2 + d.index))
    }

Scrambled : { row : List(U64), used : U64 }

## Random trades, never the same pair twice in a row, until `left` are used and
## the row is neither solved nor one trade from solved.
scramble : List(U64), List(U64), U64, U64, U64, U64 -> Scrambled
scramble = |row, goal, rng, left, last_lo, last_hi|
    if left == 0 and row != goal and !near(row, goal) {
        { row, used: 0 }
    } else {
        n = List.len(row)
        a = Rng.park_miller_sample(rng, n)
        b = Rng.park_miller_sample(a.rng, n)
        lo = if a.index < b.index { a.index } else { b.index }
        hi = if a.index < b.index { b.index } else { a.index }
        if lo == last_lo and hi == last_hi {
            scramble(row, goal, b.rng, left, last_lo, last_hi)
        } else {
            rest = scramble(mirror_span(row, lo, hi), goal, b.rng, if left > 0 { left - 1 } else { 0 }, lo, hi)
            { row: rest.row, used: rest.used + 1 }
        }
    }

Deal : { north : List(U64), south : List(U64), par : U64 }

tutorial_north : List(U64)
tutorial_north = [1, 2, 5, 6]

deal : U64, U64 -> Deal
deal = |seed, difficulty|
    if difficulty == 1 {
        goal = target_of(tutorial_north)
        { north: tutorial_north, south: mirror_span(mirror_span(goal, 1, 2), 0, 3), par: 2 }
    } else {
        n = if difficulty == 2 { 5 } else { 6 }
        k = if difficulty == 2 { 3 } else { 5 }
        wares = shuffle(RocList.indices(n), seed * 3 + difficulty + 1, [])
        faced = face(wares.row, 0, wares.rng, [])
        goal = target_of(faced.row)
        mixed = scramble(goal, goal, faced.rng, k, n, n)
        { north: faced.row, south: mixed.row, par: mixed.used }
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    {
        seed: s, difficulty, north: dealt.north, south: dealt.south, goal: target_of(dealt.north),
        par: dealt.par, cursor: 0, pick: List.len(dealt.north), stack: [], phase: "in_progress", path: "", hints: 0,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules ------------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Tutorial" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

stalls : Model -> U64
stalls = |m| List.len(m.south)

trades : Model -> U64
trades = |m| List.len(m.stack)

picking : Model -> Bool
picking = |m| m.pick < stalls(m)

matching : Model -> U64
matching = |m| List.count_if(RocList.indices(stalls(m)), |i| List.get(m.south, i) == List.get(m.goal, i))

## ---- play -------------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    n = stalls(m)
    cursor = if key == "a" { (m.cursor + n - 1) % n } else { (m.cursor + 1) % n }
    { ..m, cursor, path: "${m.path}${key}" }
}

## Hint: pick the span whose mirror leaves the most stalls matching
## (smallest span on ties) and stage it: pick/cursor set, X makes the trade.
hint : Model -> Model
hint = |m| {
    n = stalls(m)
    best = List.fold(RocList.indices(n), { lo: 0, hi: 0, gain: 0 - 1.I64 }, |acc, lo|
        List.fold(RocList.indices(n), acc, |inner, hi|
            if hi < lo {
                inner
            } else {
                gain = List.count_if(RocList.indices(n), |i| List.get(mirror_span(m.south, lo, hi), i) == List.get(m.goal, i)).to_i64_wrap()
                if gain > inner.gain { { lo, hi, gain } } else { inner }
            }))
    { ..m, pick: best.lo, cursor: best.hi, hints: m.hints + 1, path: "${m.path}h" }
}

## X picks one end of a span; X again mirrors the span to the cursor.
choose : Model -> Model
choose = |m|
    if !picking(m) {
        { ..m, pick: m.cursor, path: "${m.path}x" }
    } else {
        lo = if m.pick < m.cursor { m.pick } else { m.cursor }
        hi = if m.pick < m.cursor { m.cursor } else { m.pick }
        south = mirror_span(m.south, lo, hi)
        traded = { ..m, south, pick: stalls(m), stack: List.append(m.stack, lo * 16 + hi), path: "${m.path}x" }
        if south == m.goal { { ..traded, phase: "won" } } else { traded }
    }

## U drops a picked end, else trades the last span again, which takes it back.
undo : Model -> Model
undo = |m|
    if picking(m) {
        { ..m, pick: stalls(m), path: "${m.path}u" }
    } else {
        top = List.last(m.stack) ?? 0
        if List.is_empty(m.stack) {
            m
        } else {
            { ..m, south: mirror_span(m.south, top / 16, top % 16), stack: List.drop_last(m.stack, 1), path: "${m.path}u" }
        }
    }

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = if raw_key == "left" { "a" }
        else if raw_key == "right" { "d" }
        else if raw_key == "pick" or raw_key == "trade" or raw_key == "enter" or raw_key == " " { "x" }
        else if raw_key == "undo" { "u" }
        else if raw_key == "hint" { "h" }
        else if raw_key == "level" { "v" }
        else if raw_key == "next" { "n" }
        else { raw_key }
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "n" and m.phase == "won" { start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 }) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "a" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(choose(m)) }
    else if key == "u" { capped(undo(m)) }
    else if key == "h" { capped(hint(m)) }
    else { m }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## 500 for a solve, plus 25 for every trade under twice the par.
points : Model -> U64
points = |m| {
    limit = 2 * m.par
    if m.phase != "won" { 0 } else if trades(m) >= limit { 500 } else { 500 + 25 * (limit - trades(m)) }
}

## Live score while playing: 100 per matching stall, -25 per trade over
## par, -50 per hint (floored at 0); the win bonus above is added on solve.
live_score : Model -> U64
live_score = |m| {
    over = if trades(m) > m.par { (trades(m) - m.par) * 25 } else { 0 }
    base = matching(m) * 100
    cost = over + m.hints * 50
    (if base > cost { base - cost } else { 0 }) + points(m)
}

grade : Model -> Str
grade = |m|
    if m.phase != "won" { "-" }
    else if trades(m) <= m.par and m.hints == 0 { "S" }
    else if trades(m) <= m.par + 1 { "A" }
    else if trades(m) <= 2 * m.par { "B" }
    else { "C" }

## ---- view -------------------------------------------------------------------------

sign : U64 -> Str
sign = |v| {
    arrow = if v % 2 == 1 { ">" } else { "<" }
    "  ${arrow}${RocText.text_of([(v / 2).to_u8_wrap() + 65])}"
}

row_text : Str, List(U64) -> Str
row_text = |label, row| "${label}${Str.join_with(List.map(row, sign), "")}"

in_span : Model, U64 -> Bool
in_span = |m, i| picking(m) and ((i >= m.pick and i <= m.cursor) or (i >= m.cursor and i <= m.pick))

marker_text : Model -> Str
marker_text = |m| {
    cells = List.map(RocList.indices(stalls(m)), |i|
        if i == m.cursor { "  ^^" }
        else if picking(m) and i == m.pick { "  **" }
        else if in_span(m, i) { "  --" }
        else { "    " })
    "        ${Str.join_with(cells, "")}"
}

match_text : Model -> Str
match_text = |m| {
    cells = List.map(RocList.indices(stalls(m)), |i| if List.get(m.south, i) == List.get(m.goal, i) { "  ok" } else { "  .." })
    "Match   ${Str.join_with(cells, "")}"
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Every stall mirrors the north row. Trade done! Grade ${grade(m)}." }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if picking(m) { "Now X the other end of the span to mirror it. U lets go." }
    else if m.path == "" { "Make your row the north row read right to left, with every sign turned." }
    else { "A trade swaps the ends of a span and turns every sign in it. Twice puts it back." }

view : Model -> Str
view = |m| {
    controls = if m.phase == "won" { "[Next N] [Reset]  N next street (harder), Reset replay." }
        else if m.path == "" { "[<] [>] [Trade X] [Hint H] [Undo U] [Level V]  A/D move, X pick/trade, H hint." }
        else { "[<] [>] [Trade X] [Hint H] [Undo U] [Reset]  A/D move, X pick/trade, H hint, U undo." }
    lines = [
        "MIRROR MARKET  ${level_name(m)}  Score ${live_score(m).to_str()} pts  Grade ${grade(m)}",
        row_text("North   ", m.north),
        row_text("Mirror  ", m.goal),
        row_text("Yours   ", m.south),
        marker_text(m),
        match_text(m),
        "Trades ${trades(m).to_str()}  Par ${m.par.to_str()}  Hints ${m.hints.to_str()}  Matching ${matching(m).to_str()} of ${stalls(m).to_str()}${if trades(m) > m.par and m.phase == "in_progress" { "  DANGER: over par" } else { "" }}",
        notice(m),
        controls,
    ]
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "mirror-market", title: "Mirror Market", phase: m.phase, level: level_name(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "trades", value: trades(m) }, { name: "par", value: m.par }, { name: "stalls", value: stalls(m) }, { name: "hints", value: m.hints }, { name: "matching", value: matching(m) }],
})

## ---- snapshot ---------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same street and replays every trade.
snapshot : Model -> Str
snapshot = |m| Tape.write("MM1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "MM1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests ------------------------------------------------------------------------

## Seed 0 on Normal: mirror stalls 1 to 4, then 2 to 3, then turn stall 2.
route_zero : Str
route_zero = "dxdddxaaxdxaxx"

## The tutorial, reached with V twice before play: mirror all four, then the middle two.
route_tutorial : Str
route_tutorial = "vvxdddxaaxdx"

## Seed 0 on Hard, five trades.
route_hard : Str
route_hard = "vxxxddddxaaxdddxaaaxdxdxx"

expect turn(0) == 1 and turn(7) == 6 and mirror_span([1, 2, 5, 6], 0, 3) == [7, 4, 3, 0] and mirror_span([1, 2, 5, 6], 2, 2) == [1, 2, 4, 6]
expect target_of(tutorial_north) == [7, 4, 3, 0] and near([1, 2, 5, 6], [7, 4, 3, 0]) and !near([1, 4, 3, 6], [7, 4, 3, 0])
expect {
    tut = start(0, 1)
    tut.south == [1, 4, 3, 6] and tut.par == 2 and deal(0, 1) == deal(41, 1)
}
expect {
    m = init(0)
    m.north == [4, 3, 7, 0, 8] and m.south == [9, 4, 7, 2, 0] and m.goal == [9, 1, 6, 2, 5] and m.par == 3 and matching(m) == 2
}
expect init(5).north == [4, 0, 6, 9, 2] and init(5).south == [0, 8, 7, 2, 5] and init(5).par == 4
expect {
    h = start(0, 3)
    h.north == [7, 0, 4, 3, 9, 11] and h.south == [2, 0, 6, 9, 11, 5] and h.par == 5
}
expect start(1, 3).north == [1, 6, 5, 3, 8, 11] and start(1, 3).south == [10, 0, 8, 4, 2, 6]
# Every dealt street is unsolved and at least two trades away.
expect List.all(RocList.indices(seed_count), |s| {
    d = deal(s, 2)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par >= 3
})
expect List.all(RocList.indices(seed_count), |s| {
    d = deal(s, 3)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par == 5
})
expect List.count_if(RocList.indices(seed_count), |s| deal(s, 2).par == 4) == 5
expect {
    out = play(init(0), route_zero)
    out.phase == "won" and trades(out) == 3 and points(out) == 575 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_tutorial)
    out.phase == "won" and out.difficulty == 1 and trades(out) == 2 and points(out) == 550 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_hard)
    out.phase == "won" and out.difficulty == 3 and trades(out) == 5 and points(out) == 625
}
# Trading the same pair twice puts the display back.
expect {
    twice = play(init(0), "xdxaxdx")
    twice.south == init(0).south and trades(twice) == 2 and play(init(0), "xxxx").south == init(0).south
}
expect play(init(0), "xx").south == [8, 4, 7, 2, 0] and trades(play(init(0), "xx")) == 1
expect {
    back = play(init(0), "xdxu")
    back.south == init(0).south and back.stack == [] and play(init(0), "xu").pick == 5 and play(init(0), "u").path == ""
}
expect play(init(0), "xddda").pick == 0 and in_span(play(init(0), "xddd"), 2) and !in_span(play(init(0), "xddd"), 4)
expect play(init(0), "dddddddd").cursor == 3 and play(init(0), "a").cursor == 4 and play(init(0), "dq").path == "d"
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and stalls(harder) == 6 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect Str.contains(view(init(0)), "North     <C  >B  >D  <A  <E\nMirror    >E  >A  <D  <B  >C\nYours     >E  <C  >D  <B  <A\n          ^^")
expect Str.contains(view(init(0)), "Match     ok  ..  ..  ok  ..\nTrades 0  Par 3  Hints 0  Matching 2 of 5")
expect Str.contains(view(play(init(0), "xdd")), "          **  --  ^^") and Str.contains(view(play(init(0), "x")), "U lets go")
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect update(play(init(0), "vvx"), 1, "reset") == start(0, 1)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdxu"))) == play(init(5), "vxdxu")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("MM1104") == init(0) and restore("MM1002") == init(0) and restore("MM1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":575") and Str.contains(view(play(init(0), route_zero)), "Trade done!")

# Hint stages the best span, costs score, and replays through the snapshot.
expect {
    hinted = play(init(0), "h")
    hinted.hints == 1 and picking(hinted) and restore(snapshot(hinted)) == hinted
}
expect {
    solved = play(init(0), "hxhxhx")
    solved.phase == "won" and trades(solved) == 3
}
# Live score is nonzero before the solve; buttons declared in view.
expect live_score(init(0)) == 200 and Str.contains(view(init(0)), "[Hint H]")
# Next after a win deals the next seed one level harder; aliases work.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.seed == 1 and nxt.difficulty == 3 and nxt.phase == "in_progress" and grade(won) == "S"
}
expect update(init(0), 1, "right").cursor == 1 and update(init(0), 1, "hint").hints == 1
