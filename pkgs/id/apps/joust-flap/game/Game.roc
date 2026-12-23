import lib.RocCap
import rng.Rng

# Joust Flap: flap a mount around a lava arena and unseat enemy riders.
#
# The arena is 24 columns wide and wraps left to right. Rows 0-9 are air and
# row 10 is a stone floor over columns 5-18 with lava on both sides. Five more
# ledges hang in the air. Positions are kept in quarter cells, so a rider's
# column is x / 4 and its row is y / 4.
#
# Every beat each rider moves once. A flap pushes the climb speed up by 3
# quarters (never past 4), then gravity adds 1 (never past 4 downward). Riders
# pass up through ledges and land on them from above. Touching the ceiling
# stops the climb. Dropping into row 10 anywhere but the floor is the lava.
#
# Two riders meet when they are within 3 quarters both ways. The higher one
# by at least 2 quarters unseats the other; level riders bounce apart. An
# unseated enemy leaves an egg that falls, lands and hatches into a new rider
# after 40 beats unless the player touches it first. From wave 2, the lava
# troll reaches up for 10 beats in every 60 and grabs a player who flies low
# over the lava. Clear three waves to win; three lives.
#
# Enemy flaps and turns, and the way a hatched rider faces, come from one
# xorshift stream seeded by the run, so a seed and the keys pressed replay
# exactly.
Body : { x : I64, y : I64, vx : I64, vy : I64 }
Egg : { body : Body, t : U64 }

Model : {
    seed : U64, rng : U64, tick : U64, wave : U64, lives : U64, score : U64,
    p : Body, flap : Bool, guard : U64, enemies : List(Body), eggs : List(Egg),
    phase : Str, path : Str, event : Str,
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

## Quarter cells across the whole arena.
span : I64
span = 96

cols : U64
cols = 24

rows : U64
rows = 11

lava_row : I64
lava_row = 10

max_path : U64
max_path = 2400

seed_count : U64
seed_count = 90

hatch_beats : U64
hatch_beats = 40

guard_beats : U64
guard_beats = 8

last_wave : U64
last_wave = 3

Ledge : { row : I64, from : I64, to : I64 }

ledges : List(Ledge)
ledges = [
    { row: 4, from: 0, to: 4 }, { row: 4, from: 19, to: 23 }, { row: 5, from: 9, to: 14 },
    { row: 8, from: 0, to: 5 }, { row: 8, from: 18, to: 23 }, { row: 10, from: 5, to: 18 },
]

spawns : List(Body)
spawns = [
    { x: 8, y: 12, vx: 1, vy: 0 }, { x: 88, y: 12, vx: -1, vy: 0 },
    { x: 8, y: 28, vx: 1, vy: 0 }, { x: 88, y: 28, vx: -1, vy: 0 },
]

home : Body
home = { x: 44, y: 36, vx: 0, vy: 0 }

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

low : I64, I64 -> I64
low = |a, b| if a < b { a } else { b }

high : I64, I64 -> I64
high = |a, b| if a > b { a } else { b }

on_ledge : I64, I64 -> Bool
on_ledge = |row, col| List.any(ledges, |l| l.row == row and l.from <= col and col <= l.to)

over_floor : I64 -> Bool
over_floor = |col| col >= 5 and col <= 18

wrap : I64 -> I64
wrap = |v| ((v % span) + span) % span

speed : U64 -> I64
speed = |wave| if wave >= 3 { 2 } else { 1 }

spawn : U64 -> List(Body)
spawn = |wave| List.map(List.take_first(spawns, wave + 1), |b| { ..b, vx: b.vx * speed(wave) })

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    {
        seed: s, rng: Rng.initialize(s + 1), tick: 0, wave: 1, lives: 3, score: 0,
        p: home, flap: Bool.False, guard: 0, enemies: spawn(1), eggs: [],
        phase: "in_progress", path: "", event: "",
    }
}

init : U64 -> Model
init = |seed| start(seed)

## ---- motion ------------------------------------------------------------------

Moved : { body : Body, lava : Bool }

move : Body, Bool -> Moved
move = |b, flap| {
    lifted = if flap { high(b.vy - 3, -4) } else { b.vy }
    vy = low(lifted + 1, 4)
    x = wrap(b.x + b.vx)
    y = b.y + vy
    if y < 0 {
        { body: { ..b, x, y: 0, vy: 0 }, lava: Bool.False }
    } else if vy > 0 and y / 4 > b.y / 4 and on_ledge(y / 4, x / 4) {
        { body: { ..b, x, y: (y / 4 - 1) * 4, vy: 0 }, lava: Bool.False }
    } else {
        { body: { ..b, x, y, vy }, lava: y / 4 >= lava_row }
    }
}

near : Body, Body -> Bool
near = |a, b| {
    dx = I64.abs(a.x - b.x)
    low(dx, span - dx) <= 3 and I64.abs(a.y - b.y) <= 3
}

troll_up : U64, U64 -> Bool
troll_up = |wave, beat| wave >= 2 and beat % 60 >= 50

## ---- play ----------------------------------------------------------------------

die : Model, Str -> Model
die = |m, why|
    if m.lives <= 1 {
        { ..m, lives: 0, phase: "lost", event: why }
    } else {
        { ..m, lives: m.lives - 1, p: home, flap: Bool.False, guard: guard_beats, event: why }
    }

Herd : { rng : U64, score : U64, riders : List(Body) }

## Enemies move in order, each drawing once from the stream.
ride : Model -> Herd
ride = |m| List.fold(m.enemies, { rng: m.rng, score: m.score, riders: [] }, |acc, e| {
    rng = Rng.step(acc.rng)
    r = rng / 256
    flap = (e.y > 20 and r % 3 == 0) or r % 7 == 0
    turned = if r % 31 == 0 { { ..e, vx: 0 - e.vx } } else { e }
    went = move(turned, flap)
    if went.lava {
        { rng, score: acc.score + 250, riders: acc.riders }
    } else {
        { rng, score: acc.score, riders: List.append(acc.riders, went.body) }
    }
})

Clutch : { rng : U64, riders : List(Body), eggs : List(Egg) }

## Eggs fall and count down; one at its last beat hatches facing a drawn way.
brood : Model, Herd -> Clutch
brood = |m, herd| List.fold(m.eggs, { rng: herd.rng, riders: herd.riders, eggs: [] }, |acc, g| {
    went = move(g.body, Bool.False)
    if went.lava {
        acc
    } else if g.t <= 1 {
        rng = Rng.step(acc.rng)
        way = if (rng / 256) % 2 == 0 { speed(m.wave) } else { 0 - speed(m.wave) }
        { ..acc, rng, riders: List.append(acc.riders, { ..went.body, vx: way, vy: 0 }) }
    } else {
        { ..acc, eggs: List.append(acc.eggs, { body: went.body, t: g.t - 1 }) }
    }
})

Joust : { p : Body, riders : List(Body), eggs : List(Egg), score : U64, event : Str, dead : Str }

## The player first picks up eggs it touches, then meets each rider in order.
## Eggs laid this beat are not picked up until the next.
joust : Model -> Joust
joust = |m| {
    picked = List.fold(m.eggs, { eggs: [], score: m.score, event: m.event }, |acc, g|
        if near(m.p, g.body) {
            { ..acc, score: acc.score + 250, event: "Egg collected." }
        } else {
            { ..acc, eggs: List.append(acc.eggs, g) }
        })
    start_meet = { p: m.p, riders: [], eggs: picked.eggs, laid: [], score: picked.score, event: picked.event, dead: "" }
    met = List.fold(m.enemies, start_meet, |acc, e|
        if acc.dead != "" or !near(acc.p, e) {
            { ..acc, riders: List.append(acc.riders, e) }
        } else if acc.p.y + 2 <= e.y {
            { ..acc, laid: List.append(acc.laid, { body: { ..e, vx: 0, vy: 0 }, t: hatch_beats }), score: acc.score + 500, event: "Rider unseated!" }
        } else if e.y + 2 <= acc.p.y {
            { ..acc, riders: List.append(acc.riders, e), dead: "A rider unseated you." }
        } else {
            { ..acc, p: { ..acc.p, vx: 0 - acc.p.vx }, riders: List.append(acc.riders, { ..e, vx: 0 - e.vx }), event: "Lances clashed." }
        })
    { p: met.p, riders: met.riders, eggs: List.concat(met.eggs, met.laid), score: met.score, event: met.event, dead: met.dead }
}

tick : Model -> Model
tick = |m| {
    beat = m.tick + 1
    flown = move(m.p, m.flap)
    p = flown.body
    fell = if flown.lava {
        "You fell into the lava."
    } else if troll_up(m.wave, beat) and p.y / 4 >= 9 and !over_floor(p.x / 4) {
        "The lava troll grabbed you."
    } else {
        ""
    }
    herd = ride(m)
    clutch = brood(m, herd)
    moved = {
        ..m,
        tick: beat, path: "${m.path}.", event: "", p, flap: Bool.False,
        rng: clutch.rng, score: herd.score, enemies: clutch.riders, eggs: clutch.eggs,
    }
    met = if fell == "" and m.guard == 0 {
        joust(moved)
    } else {
        { p: moved.p, riders: moved.enemies, eggs: moved.eggs, score: moved.score, event: moved.event, dead: fell }
    }
    after = {
        ..moved,
        p: met.p, enemies: met.riders, eggs: met.eggs, score: met.score, event: met.event,
        guard: if m.guard > 0 { m.guard - 1 } else { 0 },
    }
    if met.dead != "" {
        die(after, met.dead)
    } else if List.len(after.enemies) == 0 and List.len(after.eggs) == 0 {
        if after.wave >= last_wave {
            { ..after, score: after.score + 1000, phase: "won", event: "All three waves cleared!" }
        } else {
            wave = after.wave + 1
            { ..after, wave, score: after.score + 1000, enemies: spawn(wave), event: "Wave ${wave.to_str()}!" }
        }
    } else {
        after
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

steer : Model, I64, Str -> Model
steer = |m, dv, key| {
    vx = high(low(m.p.vx + dv, 2), -2)
    capped({ ..m, p: { ..m.p, vx }, path: "${m.path}${key}" })
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "a" { steer(m, -1, "a") }
    else if key == "d" { steer(m, 1, "d") }
    else if key == "f" { capped({ ..m, flap: Bool.True, path: "${m.path}f" }) }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 150)

## ---- view ----------------------------------------------------------------------

cell_of : Body -> { row : I64, col : I64 }
cell_of = |b| { row: low(b.y / 4, lava_row), col: b.x / 4 }

at : Body, I64, I64 -> Bool
at = |b, row, col| {
    c = cell_of(b)
    c.row == row and c.col == col
}

square : Model, I64, I64 -> Str
square = |m, row, col|
    if at(m.p, row, col) {
        if m.phase == "lost" { "X" } else { "P" }
    } else if List.any(m.enemies, |e| at(e, row, col)) {
        "E"
    } else if List.any(m.eggs, |g| at(g.body, row, col)) {
        "o"
    } else if on_ledge(row, col) {
        "="
    } else if row == lava_row {
        if troll_up(m.wave, m.tick) and (col == 2 or col == 21) { "^" } else { "~" }
    } else {
        " "
    }

board_rows : Model -> List(Str)
board_rows = |m| List.map(indices(rows), |r| Str.join_with(List.map(indices(cols), |c| square(m, U64.to_i64_wrap(r), U64.to_i64_wrap(c))), ""))

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "All three waves cleared! Reset to play again." }
    else if m.phase == "lost" and m.event == "Out of moves." { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "${m.event} No lives left. Reset to retry." }
    else if m.path == "" { "F flaps, A and D steer. Hit riders from above, then grab their eggs." }
    else if m.event != "" { m.event }
    else { "Wave ${m.wave.to_str()}: unseat every rider and collect the eggs." }

view : Model -> Str
view = |m| {
    head = "JOUST FLAP  Wave ${m.wave.to_str()} of ${last_wave.to_str()}  Score ${m.score.to_str()}  Lives ${m.lives.to_str()}"
    status = "Riders ${List.len(m.enemies).to_str()}  Eggs ${List.len(m.eggs).to_str()}  Beat ${m.tick.to_str()}"
    "${head}\n${Str.join_with(board_rows(m), "\n")}\n${status}\n${notice(m)}\nA left  D right  F flap"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

records : Model -> Str
records = |m| {
    pts = m.score.to_str()
    result = "{\"app_id\":\"joust-flap\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Joust Flap ${m.phase} at wave ${m.wave.to_str()}, ${pts} points\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"wave\":${m.wave.to_str()},\"lives\":${m.lives.to_str()},\"riders\":${List.len(m.enemies).to_str()},\"eggs\":${List.len(m.eggs).to_str()},\"beat\":${m.tick.to_str()},\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole fight.
snapshot : Model -> Str
snapshot = |m| "JF1${(m.seed + 10).to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 5 + max_path or List.take_first(bytes, 3) != Str.to_utf8("JF1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count {
            init(0)
        } else {
            replay = play(start(seed - 10), as_text(List.drop_first(bytes, 5)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

## Seed 2: a full game, all three waves cleared with one life lost.
route_two : Str
route_two = "af.a.f...f...f...f.....f.f...f..f.f.f.f..............f.f.f..f...f...af.d.f...df.d.a.af.d.d..af.d.af.a.....f...f.f..f.......f.f.f.......d.df.df.df..f............f.f.......f.f.f...a.a....af.af.f..f......d.d.d.d...f.f.f...af.a.d.d.f.f.....a.af.a.a...f.f..f...f..d.df.d.d.f...f.....f.f..df.df.df.d....a.a.df.df.f.d.d.d.a...af.af.f..f...f......d.d.d.d...f.f..f.........a.a.a.a...f.f............f.af.a.af.a..f...f..........f.f.f...d.d."

body : I64, I64, I64, I64 -> Body
body = |x, y, vx, vy| { x, y, vx, vy }

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(2), route_two)
    out.phase == "won" and out.wave == 3 and out.lives == 2 and out.score == 9750 and out.tick == 280
    and restore(snapshot(out)) == out and Str.contains(view(out), "All three waves cleared! Reset to play again.")
}
expect board_rows(init(0)) == [
    "                        ", "                        ", "                        ", "  E                   E ",
    "=====              =====", "         ======         ", "                        ", "                        ",
    "======            ======", "           P            ", "~~~~~==============~~~~~",
]
expect List.len(init(0).enemies) == 2 and init(0).rng == 1 and init(92) == init(2)

# Beats wait for the first key. A flap climbs 2 quarters, the next 3, then
# gravity takes over; a lone flap peaks and falls back.
expect play(init(0), "....") == init(0)
expect play(init(0), "f.").p == body(44, 34, 0, -2) and play(init(0), "f.f.").p == body(44, 31, 0, -3)
expect play(init(0), "f...").p == body(44, 33, 0, 0)
expect play(init(0), "d....").p == body(48, 37, 1, 1) and play(init(0), "d....").tick == 4
expect play(init(0), "aaa").p.vx == -2 and play(init(0), "ddd").p.vx == 2 and play(init(0), "aaa").path == "aaa"

# Running left off the floor ends in the lava and costs a life.
expect {
    hot = play(init(0), "aa${dots(15)}")
    hot.lives == 2 and hot.event == "You fell into the lava." and hot.p == home and hot.guard == 8
    and play(init(0), "aa${dots(14)}").lives == 3
}

# The first rider of the seed 2 game goes down on beat 30.
expect {
    hit = play(init(2), as_text(List.take_first(Str.to_utf8(route_two), 44)))
    hit.event == "Rider unseated!" and hit.score == 500 and List.len(hit.enemies) == 1 and List.len(hit.eggs) == 1 and hit.tick == 30
}

# Jousts: higher by 2 unseats, lower by 2 is unseated, level bounces apart.
expect {
    above = tick({ ..init(0), p: body(44, 18, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    above.score == 500 and above.enemies == [] and above.eggs == [{ body: body(47, 21, 0, 0), t: 40 }]
}
expect {
    below = tick({ ..init(0), p: body(44, 22, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    below.lives == 2 and below.event == "A rider unseated you." and below.enemies == [body(47, 21, -1, 1)]
}
expect {
    level = tick({ ..init(0), p: body(44, 20, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    level.event == "Lances clashed." and level.p == body(45, 21, -1, 1) and level.enemies == [body(47, 21, 1, 1)]
}

# Eggs: touched ones score 250, a last-beat egg hatches, lava swallows one.
expect {
    grab = tick({ ..init(0), p: body(44, 20, 0, 0), eggs: [{ body: body(45, 21, 0, 0), t: 30 }] })
    grab.score == 250 and grab.eggs == [] and grab.event == "Egg collected."
}
expect tick({ ..init(0), enemies: [], eggs: [{ body: body(8, 12, 0, 0), t: 1 }] }).enemies == [body(8, 13, 1, 0)]
expect tick({ ..init(0), enemies: [], eggs: [{ body: body(8, 12, 0, 0), t: 2 }] }).eggs == [{ body: body(8, 13, 0, 1), t: 1 }]
expect {
    sunk = tick({ ..init(0), enemies: [body(8, 12, 1, 0)], eggs: [{ body: body(4, 39, 0, 3), t: 9 }] })
    sunk.eggs == [] and sunk.enemies == [body(9, 13, 1, 1)]
}

# The lava troll reaches up for beats 50-59 of every 60 from wave 2.
expect {
    grabbed = tick({ ..init(0), wave: 2, tick: 49, p: body(4, 36, 0, 0), enemies: [], eggs: [] })
    grabbed.lives == 2 and grabbed.event == "The lava troll grabbed you."
}
expect {
    clear = tick({ ..init(0), wave: 2, tick: 39, p: body(4, 36, 0, 0), enemies: [], eggs: [] })
    clear.lives == 3 and clear.wave == 3 and clear.score == 1000 and List.len(clear.enemies) == 4
    and List.all(clear.enemies, |e| I64.abs(e.vx) == 2)
}
expect troll_up(1, 55) == Bool.False and troll_up(2, 110) and !troll_up(3, 49)

# The last life ends the game; nothing moves afterwards but reset.
expect {
    over = die({ ..init(0), lives: 1 }, "You fell into the lava.")
    over.phase == "lost" and over.lives == 0 and Str.contains(view(over), "No lives left.")
    and update(over, 1, "f") == over and update(over, 1, "reset") == init(0)
}
expect {
    out = play(init(2), route_two)
    update(out, 1, "f") == out and update(out, 1, "tick") == out
}

expect restore(snapshot(play(init(7), "fd.f..a."))) == play(init(7), "fd.f..a.")
expect restore("${snapshot(play(init(0), "f."))}q") == init(0)
expect restore("JF1") == init(0) and restore("JF100f.") == init(0) and restore("bad") == init(0) and restore("JF199") == init(89)
expect Str.contains(records(play(init(2), route_two)), "\"outcome\":\"won\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(wants(play(init(0), "f")), "time.tick:150") and !Str.contains(wants(init(0)), "time.tick")
