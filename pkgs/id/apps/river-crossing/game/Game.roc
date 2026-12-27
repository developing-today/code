import lib.RocCap

# River Crossing: hop over a road and a river to fill three home bays.
#
# The board is 11 columns by 9 rows. Row 8 is the start bank, rows 7 to 5
# are road lanes, row 4 is the middle bank, rows 3 to 1 are river lanes and
# row 0 is the far bank with three bays. Every lane is a fixed pattern that
# slides one column every few beats, so what sits in a square is a pure
# function of the beat count and the seeded phase of its lane. Turtles dive
# for three beats in every twelve, and the bonus fly moves to another bay
# every 20 beats. A rider on a river lane moves with it.
#
# A car, open water, a diving turtle, the river's edge, a hedge, a filled bay
# or the 40-beat clock costs a life. Fill all three bays to win.
Model : {
    seed : U64, difficulty : U64, phases : List(U64), dive : U64, fly : U64,
    beat : U64, x : U64, y : U64, best : U64, lives : U64, clock : U64,
    filled : List(U64), points : U64, phase : Str, notice : Str, path : Str,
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

columns : U64
columns = 11

start_x : U64
start_x = 5

start_y : U64
start_y = 8

life_beats : U64
life_beats = 40

full_lives : U64
full_lives = 3

## Accepted inputs, beats included, before the run times out.
max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

missing : U64
missing = 99

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

## ---- lanes ---------------------------------------------------------------------

## L is a log, T a turtle, C a car; ~ is water and . open road.
pattern : U64 -> Str
pattern = |row|
    if row == 1 { "LLL~~LLL~~~" }
    else if row == 2 { "TT~~TTT~~~~" }
    else if row == 3 { "LLLL~~~LL~~" }
    else if row == 5 { "CC....C...." }
    else if row == 6 { "C...CC....." }
    else { "C....C....." }

rightward : U64 -> Bool
rightward = |row| row == 1 or row == 3 or row == 6

## Beats per column of movement: Easy is one slower, Hard one faster.
period : U64, U64 -> U64
period = |row, difficulty| {
    base = if row == 3 or row == 7 { 3 } else { 2 }
    if difficulty == 1 { base + 1 } else if difficulty == 3 and base > 1 { base - 1 } else { base }
}

is_river : U64 -> Bool
is_river = |row| row >= 1 and row <= 3

is_road : U64 -> Bool
is_road = |row| row >= 5 and row <= 7

## The lane's slot in `phases`: rivers first, then roads.
lane_slot : U64 -> U64
lane_slot = |row| if row <= 3 { row - 1 } else { row - 2 }

diving : Model -> Bool
diving = |m| (m.beat + m.dive) % 12 >= 9

## The bay (0, 1 or 2) whose visit earns the fly bonus right now.
fly_bay : Model -> U64
fly_bay = |m| (m.fly + m.beat / 20) % 3

## What occupies column `col` of `row` at this beat.
cell : Model, U64, U64 -> Str
cell = |m, row, col| {
    shift = m.beat / period(row, m.difficulty)
    offset = List.get(m.phases, lane_slot(row)) ?? 0
    i = if rightward(row) { (col + columns - shift % columns + offset) % columns } else { (col + shift + offset) % columns }
    found = as_text(List.sublist(Str.to_utf8(pattern(row)), { start: i, len: 1 }))
    if found == "T" and diving(m) { "~" } else { found }
}

bay_at : U64 -> U64
bay_at = |col| if col == 1 { 0 } else if col == 5 { 1 } else if col == 9 { 2 } else { missing }

## ---- seeded start --------------------------------------------------------------

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    lanes = List.fold(indices(6), { rng: s + 1, picks: [] }, |acc, _i| {
        pick = sample(acc.rng, columns)
        { rng: pick.rng, picks: List.append(acc.picks, pick.index) }
    })
    dive = sample(lanes.rng, 12)
    fly = sample(dive.rng, 3)
    {
        seed: s, difficulty, phases: lanes.picks, dive: dive.index, fly: fly.index,
        beat: 0, x: start_x, y: start_y, best: start_y, lives: full_lives, clock: 0,
        filled: [], points: 0, phase: "in_progress",
        notice: "Fill the three bays (_) on the far bank. The clock starts on your first hop.", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

respawn : Model -> Model
respawn = |m| { ..m, x: start_x, y: start_y, best: start_y, clock: 0 }

lose : Model, Str -> Model
lose = |m, why| {
    lives = m.lives - 1
    back = respawn({ ..m, lives })
    if lives == 0 { { ..back, phase: "lost", notice: "${why} No lives left. Reset to retry." } } else { { ..back, notice: "${why} ${lives.to_str()} left." } }
}

## Checks the square the frog is on after a hop or a beat.
judge : Model -> Model
judge = |m|
    if m.y == 0 {
        bay = bay_at(m.x)
        if bay == missing or List.any(m.filled, |b| b == bay) {
            lose(m, "Hedge!")
        } else {
            bonus = if fly_bay(m) == bay { 150 } else { 0 }
            filled = List.append(m.filled, bay)
            points = m.points + 50 + 2 * (life_beats - m.clock) + bonus
            if List.len(filled) == 3 {
                { ..m, filled, points: points + 100 * m.lives, phase: "won", notice: "WIN! All three bays are home." }
            } else {
                caught = if bonus > 0 { " Caught the fly." } else { "" }
                respawn({ ..m, filled, points, notice: "Home!${caught} Next crossing." })
            }
        }
    } else if is_river(m.y) and cell(m, m.y, m.x) == "~" {
        lose(m, "Splash!")
    } else if is_road(m.y) and cell(m, m.y, m.x) == "C" {
        lose(m, "Squashed!")
    } else {
        m
    }

tick : Model -> Model
tick = |m| {
    beat = m.beat + 1
    moved = { ..m, beat, clock: m.clock + 1, path: "${m.path}." }
    rides = is_river(m.y) and beat % period(m.y, m.difficulty) == 0
    edge = if rightward(m.y) { m.x == columns - 1 } else { m.x == 0 }
    off_edge = rides and edge
    if off_edge {
        lose(moved, "Swept away!")
    } else {
        carried = if !rides { moved } else if rightward(m.y) { { ..moved, x: m.x + 1 } } else { { ..moved, x: m.x - 1 } }
        if carried.clock >= life_beats { lose(carried, "Out of time!") } else { judge(carried) }
    }
}

hop : Model, Str -> Model
hop = |m, key| {
    room = if key == "w" { m.y > 0 } else if key == "s" { m.y < start_y } else if key == "a" { m.x > 0 } else { m.x < columns - 1 }
    if !room {
        m
    } else {
        x = if key == "a" { m.x - 1 } else if key == "d" { m.x + 1 } else { m.x }
        y = if key == "w" { m.y - 1 } else if key == "s" { m.y + 1 } else { m.y }
        ahead = y < m.best
        best = if ahead { y } else { m.best }
        points = if ahead { m.points + 10 } else { m.points }
        judge({ ..m, x, y, best, points, path: "${m.path}${key}" })
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of moves. Reset to retry." } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(hop(m, key)) }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)

## ---- view ----------------------------------------------------------------------

## Logs show as =, turtles as o, cars as C, banks as :, and the frog as Y.
square : Model, U64, U64 -> Str
square = |m, row, col|
    if row == m.y and col == m.x { "Y" }
    else if row == 0 {
        bay = bay_at(col)
        if bay == missing { "#" }
        else if List.any(m.filled, |b| b == bay) { "@" }
        else if fly_bay(m) == bay { "!" }
        else { "_" }
    }
    else if row == 4 or row == start_y { ":" }
    else {
        found = cell(m, row, col)
        if found == "L" { "=" } else if found == "T" { "o" } else { found }
    }

board : Model -> Str
board = |m| Str.join_with(List.map(indices(start_y + 1), |row| Str.join_with(List.map(indices(columns), |col| square(m, row, col)), "")), "\n")

view : Model -> Str
view = |m| {
    status = "Lives ${m.lives.to_str()}  Home ${List.len(m.filled).to_str()} of 3  Clock ${(life_beats - m.clock).to_str()}"
    hint = if m.path == "" { "WASD hop  V level before play" } else { "WASD hop" }
    "RIVER CROSSING  ${level(m)}  ${m.points.to_str()} pts\n${board(m)}\n${status}\n${m.notice}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    points = m.points.to_str()
    result = "{\"app_id\":\"river-crossing\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":\"${m.phase}\",\"summary\":\"River Crossing ${m.phase} on ${level(m)}, ${points} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${points},\"p1\":${points},\"homes\":${List.len(m.filled).to_str()},\"lives\":${m.lives.to_str()},\"beats\":${m.beat.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed and the level; the tape holds every accepted
# input, so restore recomputes the lanes, the frog and the score.
snapshot : Model -> Str
snapshot = |m| "RC1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("RC1") {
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

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: three crossings with no lives lost.
route_zero : Str
route_zero = "w.w.w.w.a.w.a..w.w.wa.d.w.w.w.w.w.d.d.d.w.w.a.ww.w.d.d.w.w.a.a.a.a.w.w.a.w.w"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.points == 1156 and out.lives == 3 and out.beat == 37 and out.filled == [1, 2, 0] and restore(snapshot(out)) == out
}
expect init(0).phases == [2, 7, 0, 4, 8, 8] and init(0).dive == 4 and init(0).fly == 1
expect {
    m = init(0)
    cell(m, 1, 0) == "L" and cell(m, 2, 4) == "T" and cell(m, 3, 4) == "~" and cell(m, 5, 2) == "C" and fly_bay(m) == 1
}
expect Str.contains(view(init(0)), "#_###!###_#\n=~~===~~~==\n~~~~oo~~ooo\n====~~~==~~\n:::::::::::\n..C....CC..\n...C...CC..\n...C....C..\n:::::Y:::::")
expect play(init(0), "....").beat == 0 and play(init(0), "....").path == ""
expect {
    stepped = play(init(0), "wwww")
    stepped.y == 4 and stepped.points == 40 and stepped.lives == 3
}
expect {
    splash = play(init(0), "wwwww")
    splash.lives == 2 and splash.y == start_y and splash.points == 50 and Str.contains(splash.notice, "Splash!")
}
expect {
    riding = play(init(0), "wwww......w...")
    riding.y == 3 and riding.x == 6 and riding.clock == 9
}
expect play(init(0), "wwww......w${dots(17)}").x == 10 and play(init(0), "wwww......w${dots(17)}").lives == 3
expect {
    swept = play(init(0), "wwww......w${dots(18)}")
    swept.lives == 2 and swept.x == start_x and Str.contains(swept.notice, "Swept away!")
}
expect play(init(0), "a${dots(39)}").lives == 3 and play(init(0), "a${dots(40)}").lives == 2 and Str.contains(play(init(0), "a${dots(40)}").notice, "Out of time!")
expect play(init(0), "aaaaaaaaaaaa").x == 0 and play(init(0), "aaaaaaaaaaaa").path == "aaaaa" and play(init(0), "s").path == ""
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and period(3, 3) == 2 and period(5, 3) == 1 and period(7, 1) == 4 and play(harder, "wv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "w") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "w."))}x") == init(0)
expect restore("RC1104") == init(0) and restore("RC1002") == init(0) and restore("RC1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")
