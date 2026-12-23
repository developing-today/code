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
Model : {
    seed : U64, difficulty : U64, north : List(U64), south : List(U64), goal : List(U64),
    par : U64, cursor : U64, pick : U64, stack : List(U64), phase : Str, path : Str,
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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

Draw : { rng : U64, index : U64 }

## Park-Miller draws, rejecting the top sliver so every index is equally likely.
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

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
    List.any(indices(n), |i| List.any(indices(n), |j| j >= i and mirror_span(row, i, j) == goal))
}

## ---- dealing --------------------------------------------------------------------

Dealt : { rng : U64, row : List(U64) }

shuffle : List(U64), U64, List(U64) -> Dealt
shuffle = |pool, rng, acc|
    if List.is_empty(pool) {
        { rng, row: acc }
    } else {
        d = sample(rng, List.len(pool))
        picked = List.get(pool, d.index) ?? 0
        rest = List.concat(List.take_first(pool, d.index), List.drop_first(pool, d.index + 1))
        shuffle(rest, d.rng, List.append(acc, picked))
    }

face : List(U64), U64, U64, List(U64) -> Dealt
face = |wares, i, rng, acc|
    if i >= List.len(wares) {
        { rng, row: acc }
    } else {
        d = sample(rng, 2)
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
        a = sample(rng, n)
        b = sample(a.rng, n)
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
        wares = shuffle(indices(n), seed * 3 + difficulty + 1, [])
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
        par: dealt.par, cursor: 0, pick: List.len(dealt.north), stack: [], phase: "in_progress", path: "",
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
matching = |m| List.count_if(indices(stalls(m)), |i| List.get(m.south, i) == List.get(m.goal, i))

## ---- play -------------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    room = if key == "a" { m.cursor > 0 } else { m.cursor + 1 < stalls(m) }
    if !room {
        m
    } else {
        cursor = if key == "a" { m.cursor - 1 } else { m.cursor + 1 }
        { ..m, cursor, path: "${m.path}${key}" }
    }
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
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { start(m.seed, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "a" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(choose(m)) }
    else if key == "u" { capped(undo(m)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## 500 for a solve, plus 25 for every trade under twice the par.
points : Model -> U64
points = |m| {
    limit = 2 * m.par
    if m.phase != "won" { 0 } else if trades(m) >= limit { 500 } else { 500 + 25 * (limit - trades(m)) }
}

## ---- view -------------------------------------------------------------------------

sign : U64 -> Str
sign = |v| {
    arrow = if v % 2 == 1 { ">" } else { "<" }
    "  ${arrow}${as_text([(v / 2).to_u8_wrap() + 65])}"
}

row_text : Str, List(U64) -> Str
row_text = |label, row| "${label}${Str.join_with(List.map(row, sign), "")}"

in_span : Model, U64 -> Bool
in_span = |m, i| picking(m) and ((i >= m.pick and i <= m.cursor) or (i >= m.cursor and i <= m.pick))

marker_text : Model -> Str
marker_text = |m| {
    cells = List.map(indices(stalls(m)), |i|
        if i == m.cursor { "  ^^" }
        else if picking(m) and i == m.pick { "  **" }
        else if in_span(m, i) { "  --" }
        else { "    " })
    "        ${Str.join_with(cells, "")}"
}

match_text : Model -> Str
match_text = |m| {
    cells = List.map(indices(stalls(m)), |i| if List.get(m.south, i) == List.get(m.goal, i) { "  ok" } else { "  .." })
    "Match   ${Str.join_with(cells, "")}"
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Every stall mirrors the north row. Trade done!" }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if picking(m) { "Now X the other end of the span to mirror it. U lets go." }
    else if m.path == "" { "Make your row the north row read right to left, with every sign turned." }
    else { "A trade swaps the ends of a span and turns every sign in it. Twice puts it back." }

view : Model -> Str
view = |m| {
    hint = if m.path == "" { "A D move  X pick an end  U undo  V level before play" } else { "A D move  X pick an end  U undo" }
    lines = [
        "MIRROR MARKET  ${level_name(m)}  ${points(m).to_str()} pts",
        row_text("North   ", m.north),
        row_text("Mirror  ", m.goal),
        row_text("Yours   ", m.south),
        marker_text(m),
        match_text(m),
        "Trades ${trades(m).to_str()}  Par ${m.par.to_str()}  Matching ${matching(m).to_str()} of ${stalls(m).to_str()}",
        notice(m),
        hint,
    ]
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"mirror-market\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Mirror Market ${m.phase} on ${level_name(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"trades\":${trades(m).to_str()},\"par\":${m.par.to_str()},\"stalls\":${stalls(m).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ---------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore deals the same street and replays every trade.
snapshot : Model -> Str
snapshot = |m| "MM1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("MM1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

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
expect List.all(indices(seed_count), |s| {
    d = deal(s, 2)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par >= 3
})
expect List.all(indices(seed_count), |s| {
    d = deal(s, 3)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par == 5
})
expect List.count_if(indices(seed_count), |s| deal(s, 2).par == 4) == 5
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
expect play(init(0), "dddddddd").cursor == 4 and play(init(0), "a").path == "" and play(init(0), "dq").path == "d"
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and stalls(harder) == 6 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect Str.contains(view(init(0)), "North     <C  >B  >D  <A  <E\nMirror    >E  >A  <D  <B  >C\nYours     >E  <C  >D  <B  <A\n          ^^")
expect Str.contains(view(init(0)), "Match     ok  ..  ..  ok  ..\nTrades 0  Par 3  Matching 2 of 5")
expect Str.contains(view(play(init(0), "xdd")), "          **  --  ^^") and Str.contains(view(play(init(0), "x")), "U lets go")
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect update(play(init(0), "vvx"), 1, "reset") == start(0, 1)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdxu"))) == play(init(5), "vxdxu")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("MM1104") == init(0) and restore("MM1002") == init(0) and restore("MM1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":575") and Str.contains(view(play(init(0), route_zero)), "Trade done!")
