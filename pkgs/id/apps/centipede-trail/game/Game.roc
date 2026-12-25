import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocText
import kit.Record
import lib.RocList

# Centipede Trail: shoot a segmented centipede winding down a mushroom field.
#
# The field is 15 by 14 cells. Mushrooms (M) grow on about one cell in eight
# of rows 1 to 12, from a Park-Miller stream seeded by the run. You (@) move
# in the bottom four rows and cannot walk through mushrooms. A ten-segment
# centipede starts across the top row heading right.
#
# Time moves in beats. W, A, S and D choose a step and X a shot for the next
# beat; the last key before a beat counts. On each beat you act first, then
# your shot, then the centipede, then the visitors. One shot (|) can be in
# the air; it climbs three cells a beat. It takes a mushroom down one step
# (M, m, then ,), and kills a segment, turning it into a fresh mushroom: the
# segment behind it becomes the head (O) of a new centipede.
#
# Every segment moves on its own: one cell along its row, or, when the edge
# or a mushroom is in the way, one row down (one row up once it has reached
# the bottom, until it is back at the top of your rows) with its heading
# reversed. A segment that meets a poisoned mushroom (P) dives straight to
# the bottom row. The centipede moves every second beat on Easy, two beats in
# three on Normal and every beat on Hard.
#
# Visitors keep their own clocks. A flea (F) drops down a seeded column every
# 40 beats and may leave mushrooms. A spider (S) zigzags across your rows
# every 30 beats, eating mushrooms. A scorpion (Z) crosses a seeded upper row
# every 70 beats, poisoning the mushrooms it passes. Touching a segment, the
# flea or the spider ends the run. Clear every segment to win.
Seg : { at : U64, right : Bool, down : Bool, head : Bool, dive : Bool }

Model : {
    seed : U64, difficulty : U64, rng : U64, hp : List(U8), poison : List(Bool),
    segs : List(Seg), at : U64, alive : Bool, bullet : U64, flea : U64, spider : U64,
    spider_right : Bool, spider_down : Bool, scorpion : U64, beats : U64, score : U64,
    kills : U64, intent : Str, phase : Str, path : Str,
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

cols : U64
cols = 15

rows : U64
rows = 14

cell_count : U64
cell_count = 210

## The top of the rows you can move in.
zone_top : U64
zone_top = 10

player_start : U64
player_start = 202

## A shot, visitor or segment that is not on the field.
gone : U64
gone = 999

max_beats : U64
max_beats = 600

max_path : U64
max_path = 1000

seed_count : U64
seed_count = 90

hp_at : List(U8), U64 -> U8
hp_at = |hp, i| List.get(hp, i) ?? 0

flag_at : List(Bool), U64 -> Bool
flag_at = |flags, i| List.get(flags, i) ?? Bool.False

set_hp : List(U8), U64, U8 -> List(U8)
set_hp = |hp, at, value| List.map_with_index(hp, |h, i| if i == at { value } else { h })

set_flag : List(Bool), U64, Bool -> List(Bool)
set_flag = |flags, at, value| List.map_with_index(flags, |f, i| if i == at { value } else { f })

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    grown = List.fold(RocList.indices(cell_count), { rng: s + 1, hp: [] }, |acc, i| {
        row = i / cols
        if row >= 1 and row <= rows - 2 and i != player_start {
            d = Rng.park_miller_sample(acc.rng, 8)
            { rng: d.rng, hp: List.append(acc.hp, if d.index == 0 { 3 } else { 0 }) }
        } else {
            { ..acc, hp: List.append(acc.hp, 0) }
        }
    })
    {
        seed: s, difficulty, rng: grown.rng, hp: grown.hp, poison: List.repeat(Bool.False, cell_count),
        segs: List.map(RocList.indices(10), |k| { at: 9 - k, right: Bool.True, down: Bool.True, head: k == 0, dive: Bool.False }),
        at: player_start, alive: Bool.True, bullet: gone, flea: gone, spider: gone,
        spider_right: Bool.True, spider_down: Bool.True, scorpion: gone, beats: 0, score: 0,
        kills: 0, intent: "", phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the shot ------------------------------------------------------------------

acts : U64, U64 -> Bool
acts = |difficulty, beat| if difficulty == 1 { beat % 2 == 0 } else if difficulty == 2 { beat % 3 != 0 } else { Bool.True }

seg_at : List(Seg), U64 -> Bool
seg_at = |segs, cell| List.any(segs, |s| s.at == cell)

## Removes the first segment on `cell`; the one behind it leads from now on.
kill_seg : Model, U64 -> Model
kill_seg = |m, cell| {
    numbered = List.map_with_index(m.segs, |s, i| { s, i })
    k = match List.first(List.keep_if(numbered, |e| e.s.at == cell)) {
        Ok(e) => e.i
        Err(_) => gone
    }
    worth = if List.any(numbered, |e| e.i == k and e.s.head) { 100 } else { 10 }
    left = List.map(List.keep_if(numbered, |e| e.i != k), |e| if e.i == k + 1 { { ..e.s, head: Bool.True } } else { e.s })
    { ..m, segs: left, score: m.score + worth, kills: m.kills + 1, hp: set_hp(m.hp, cell, 3), poison: set_flag(m.poison, cell, Bool.False) }
}

Hit : { m : Model, hit : Bool }

## What a shot does on reaching `cell`: the first thing there takes it.
strike : Model, U64 -> Hit
strike = |m, cell| {
    if seg_at(m.segs, cell) {
        { m: kill_seg(m, cell), hit: Bool.True }
    } else if cell == m.spider {
        { m: { ..m, spider: gone, score: m.score + 300, kills: m.kills + 1 }, hit: Bool.True }
    } else if cell == m.flea {
        { m: { ..m, flea: gone, score: m.score + 200, kills: m.kills + 1 }, hit: Bool.True }
    } else if cell == m.scorpion {
        { m: { ..m, scorpion: gone, score: m.score + 1000, kills: m.kills + 1 }, hit: Bool.True }
    } else if hp_at(m.hp, cell) > 0 {
        left = hp_at(m.hp, cell) - 1
        if left == 0 {
            { m: { ..m, hp: set_hp(m.hp, cell, 0), poison: set_flag(m.poison, cell, Bool.False), score: m.score + 1 }, hit: Bool.True }
        } else {
            { m: { ..m, hp: set_hp(m.hp, cell, left) }, hit: Bool.True }
        }
    } else {
        { m, hit: Bool.False }
    }
}

shoot : Model -> Model
shoot = |m| {
    flown = List.fold(RocList.indices(3), { m, b: m.bullet, on: Bool.True }, |acc, _k| {
        if !(acc.on) {
            acc
        } else if acc.b < cols {
            { ..acc, b: gone, on: Bool.False }
        } else {
            up = acc.b - cols
            struck = strike(acc.m, up)
            if struck.hit { { m: struck.m, b: gone, on: Bool.False } } else { { m: struck.m, b: up, on: Bool.True } }
        }
    })
    { ..flown.m, bullet: flown.b }
}

## ---- the centipede -------------------------------------------------------------

seg_move : Model, Seg -> Seg
seg_move = |m, s| {
    row = s.at / cols
    col = s.at % cols
    if s.dive {
        below = row + 1
        if below == rows - 1 {
            { ..s, at: below * cols + col, dive: Bool.False, down: Bool.False }
        } else {
            { ..s, at: below * cols + col }
        }
    } else {
        inside = if s.right { col + 1 < cols } else { col > 0 }
        ahead = if s.right { s.at + 1 } else { s.at - 1 }
        if inside and hp_at(m.hp, ahead) == 0 {
            { ..s, at: ahead }
        } else {
            poisoned = inside and flag_at(m.poison, ahead)
            turn_up = if s.down { row == rows - 1 } else { row != zone_top }
            next_row = if turn_up { row - 1 } else { row + 1 }
            { ..s, at: next_row * cols + col, right: !s.right, down: !turn_up, dive: poisoned and next_row < rows - 1 }
        }
    }
}

## ---- visitors ------------------------------------------------------------------

flea_turn : Model -> Model
flea_turn = |m| {
    moved = if m.flea != gone {
        f = m.flea
        row = f / cols
        seeded = if row >= 1 and row <= rows - 2 and hp_at(m.hp, f) == 0 {
            d = Rng.park_miller_sample(m.rng, 3)
            { ..m, rng: d.rng, hp: if d.index == 0 { set_hp(m.hp, f, 3) } else { m.hp } }
        } else { m }
        { ..seeded, flea: if row < rows - 1 { f + cols } else { gone } }
    } else if m.beats % 40 == 0 {
        d = Rng.park_miller_sample(m.rng, cols)
        { ..m, rng: d.rng, flea: d.index }
    } else { m }
    if moved.flea == moved.at { { ..moved, alive: Bool.False } } else { moved }
}

eat : Model, U64 -> Model
eat = |m, cell| { ..m, hp: set_hp(m.hp, cell, 0), poison: set_flag(m.poison, cell, Bool.False) }

spider_turn : Model -> Model
spider_turn = |m| {
    moved = if m.spider != gone {
        row = m.spider / cols
        col = m.spider % cols
        turn_up = if m.spider_down { row == rows - 1 } else { row != zone_top }
        next_row = if turn_up { row - 1 } else { row + 1 }
        stays = if m.spider_right { col + 1 < cols } else { col > 0 }
        if stays {
            cell = next_row * cols + (if m.spider_right { col + 1 } else { col - 1 })
            eat({ ..m, spider: cell, spider_down: !turn_up }, cell)
        } else {
            { ..m, spider: gone, spider_down: !turn_up }
        }
    } else if m.beats % 30 == 15 {
        d = Rng.park_miller_sample(m.rng, 2)
        cell = (zone_top + 1) * cols + (if d.index == 0 { 0 } else { cols - 1 })
        eat({ ..m, rng: d.rng, spider_right: d.index == 0, spider_down: Bool.True, spider: cell }, cell)
    } else { m }
    if moved.spider == moved.at { { ..moved, alive: Bool.False } } else { moved }
}

poison_at : Model, U64 -> Model
poison_at = |m, cell| if hp_at(m.hp, cell) > 0 { { ..m, poison: set_flag(m.poison, cell, Bool.True) } } else { m }

scorpion_turn : Model -> Model
scorpion_turn = |m| {
    if m.scorpion != gone {
        if m.scorpion % cols + 1 < cols {
            poison_at({ ..m, scorpion: m.scorpion + 1 }, m.scorpion + 1)
        } else {
            { ..m, scorpion: gone }
        }
    } else if m.beats % 70 == 35 {
        d = Rng.park_miller_sample(m.rng, 8)
        cell = (1 + d.index) * cols
        poison_at({ ..m, rng: d.rng, scorpion: cell }, cell)
    } else { m }
}

## ---- a beat --------------------------------------------------------------------

walk : Model, Str -> Model
walk = |m, key| {
    row = m.at / cols
    col = m.at % cols
    ok = if key == "w" { row > zone_top } else if key == "a" { col > 0 } else if key == "s" { row < rows - 1 } else { col + 1 < cols }
    t = if key == "w" { m.at - cols } else if key == "a" { m.at - 1 } else if key == "s" { m.at + cols } else { m.at + 1 }
    if !ok or hp_at(m.hp, t) > 0 {
        m
    } else {
        touched = seg_at(m.segs, t) or t == m.spider or t == m.flea or t == m.scorpion
        { ..m, at: t, alive: m.alive and !touched }
    }
}

tick : Model -> Model
tick = |m| {
    beat = { ..m, beats: m.beats + 1, intent: "", path: "${m.path}." }
    key = m.intent
    acted = if key == "w" or key == "a" or key == "s" or key == "d" {
        walk(beat, key)
    } else if key == "x" and m.bullet == gone {
        { ..beat, bullet: m.at }
    } else { beat }
    shot = if acted.alive and acted.bullet != gone { shoot(acted) } else { acted }
    crawled = if shot.alive and acts(shot.difficulty, shot.beats) {
        moved = List.map(shot.segs, |s| seg_move(shot, s))
        { ..shot, segs: moved, alive: !(List.any(moved, |s| s.at == shot.at)) }
    } else { shot }
    fleas = if crawled.alive { flea_turn(crawled) } else { crawled }
    spiders = if fleas.alive { spider_turn(fleas) } else { fleas }
    after = if spiders.alive { scorpion_turn(spiders) } else { spiders }
    if !after.alive {
        { ..after, phase: "lost" }
    } else if List.is_empty(after.segs) {
        { ..after, phase: "won", score: after.score + 500 }
    } else if after.beats >= max_beats {
        { ..after, phase: "lost" }
    } else { after }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)


## Arrow escapes, direction words and space map onto the tape keys, so
## buttons/keyboard/text all record identically. Pause is tape parity:
## an odd count of p in the path means paused (snapshot-safe, no field).
canon : Str -> Str
canon = |key|
    if key == "up" or key == "\u(1b)[A" { "w" }
    else if key == "left" or key == "\u(1b)[D" { "a" }
    else if key == "down" or key == "\u(1b)[B" { "s" }
    else if key == "right" or key == "\u(1b)[C" { "d" }
    else if key == " " or key == "space" { "x" }
    else { key }

paused : Model -> Bool
paused = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 112)) % 2 == 1

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if key == "p" or key == "pause" { capped({ ..m, path: "${m.path}p" }) }
    else if paused(m) { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "fire" {
        k = if key == "fire" { "x" } else { key }
        capped({ ..m, intent: k, path: "${m.path}${k}" })
    } else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !(paused(m)), 250)

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

mushroom : Model, U64 -> U8
mushroom = |m, i| {
    h = hp_at(m.hp, i)
    p = flag_at(m.poison, i)
    if h == 0 { 46 }
    else if h == 3 { if p { 80 } else { 77 } }
    else if h == 2 { if p { 112 } else { 109 } }
    else if p { 59 } else { 44 }
}

square : Model, U64 -> U8
square = |m, i| {
    if i == m.at {
        if m.alive { 64 } else { 88 }
    } else {
        match List.last(List.keep_if(m.segs, |s| s.at == i)) {
            Ok(s) => if s.head { 79 } else { 111 }
            Err(_) => {
                if i == m.spider { 83 }
                else if i == m.flea { 70 }
                else if i == m.scorpion { 90 }
                else if i == m.bullet { 124 }
                else { mushroom(m, i) }
            }
        }
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.map(RocList.indices(cols), |col| square(m, row * cols + col)))), "\n")

mushrooms : Model -> U64
mushrooms = |m| List.len(List.keep_if(m.hp, |h| h > 0))

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "The centipede is gone! Reset to play again." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" and m.alive { "Time is up. Reset to retry." }
    else if m.phase == "lost" { "Caught. Reset to retry." }
    else if m.path == "" { "WASD moves in the bottom four rows and X fires up. Clear every segment." }
    else if paused(m) { "PAUSED. P resumes." }
    else if List.any(m.segs, |s| s.at / cols >= rows - 4) { "DANGER: segments in your rows!" }
    else if m.spider != gone { "Spider in your rows!" }
    else { "A hit segment turns into a mushroom and the one behind leads." }

view : Model -> Str
view = |m| {
    status = "Beat ${m.beats.to_str()}  Segments ${List.len(m.segs).to_str()}  Mushrooms ${mushrooms(m).to_str()}"
    hint = "[<][^][v][>] [Fire X] [Pause P] [Reset]"
    "CENTIPEDE TRAIL  ${level(m)}  ${m.score.to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "centipede-trail", title: "Centipede Trail", phase: m.phase, level: level(m), difficulty: m.difficulty, score: m.score,
    fields: [{ name: "kills", value: m.kills }, { name: "segments", value: List.len(m.segs) }, { name: "beats", value: m.beats }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the field and the run.
snapshot : Model -> Str
snapshot = |m| Tape.write("CT1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "CT1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: split the centipede early, shoot the spider on its way
## through and pick off the rest as they come down.
route_zero : Str
route_zero = "d.d.d.x.x.x.w.x....x.a.a.a.x.d.d.x.w.a.x.d.d.d.x.x.x.x.a.a.x.d.x..x.w.x..x."

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beats == 40 and out.kills == 11 and out.score == 1622 and out.flea == 12 and out.scorpion == 20 and restore(snapshot(out)) == out
}
expect board(init(0)) == "oooooooooO.....\n....M.MM......M\n.M....M..M.....\n.........M...M.\n.....M.........\n.M......M......\n.....M.....M...\n.....M.........\n....M.M........\n...........MM..\n...............\n...............\n...M......M...M\n.......@......."
expect mushrooms(init(0)) == 22 and mushrooms(init(5)) == 21
expect {
    split = play(init(0), "d.d.d.x.x.x.w.x....x.")
    split.beats == 12 and split.score == 11 and split.kills == 1 and List.map(split.segs, |s| s.at) == [27, 28, 29, 14, 13, 12, 24, 9, 8] and List.map(split.segs, |s| s.head) == [Bool.True, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False, Bool.True, Bool.False, Bool.False]
}
expect Str.contains(view(play(init(0), "d.d.d.x.x.x.w.x....x.")), "........ooM.ooo\n....M.MM.O..Ooo\n")
expect {
    spun = play(init(0), "d.d.d.x.x.x.w.x....x.a.a.a.")
    spun.beats == 15 and spun.spider == 165 and spun.spider_right and spun.score == 111
}
expect {
    stung = play(init(0), "d.d.d.x.x.x.w.x....x.a.a.a.x.d.d.x.w.a.x.d.d.d.x.x.x.x.a.a.x.d.x..")
    stung.beats == 35 and stung.scorpion == 15 and stung.rng == 2099934937
}
expect play(init(0), "x.").bullet == 157 and play(init(0), "x..").bullet == 112 and play(init(0), "x...").bullet == 67
expect play(init(0), "w.w.w.w.").at == 157 and play(init(0), "s.").at == 202
expect {
    field = init(0)
    poisoned = { ..field, hp: set_hp(field.hp, 34, 3), poison: set_flag(field.poison, 34, Bool.True) }
    struck = seg_move(poisoned, { at: 33, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
    falling = seg_move(poisoned, { at: 33, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True })
    landed = seg_move(poisoned, { at: 183, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.True })
    struck == { at: 48, right: Bool.False, down: Bool.True, head: Bool.True, dive: Bool.True } and falling.at == 48 and falling.right and landed == { at: 198, right: Bool.True, down: Bool.False, head: Bool.True, dive: Bool.False }
}
expect {
    field = init(0)
    bounced = seg_move(field, { at: 209, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False })
    rising = seg_move(field, { at: 150, right: Bool.False, down: Bool.False, head: Bool.True, dive: Bool.False })
    bounced == { at: 194, right: Bool.False, down: Bool.False, head: Bool.True, dive: Bool.False } and rising == { at: 165, right: Bool.True, down: Bool.True, head: Bool.True, dive: Bool.False }
}
expect acts(1, 2) and !(acts(1, 3)) and acts(2, 2) and !(acts(2, 3)) and acts(3, 3)
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "....").beats == 0 and play(init(0), "dq").path == "d" and play(init(0), "dddd").intent == "d"
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("CT1104") == init(0) and restore("CT1002") == init(0) and restore("CT1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1622")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and !(Str.contains(wants(play(init(0), route_zero)), "time.tick"))

expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
expect {
    held = play(init(0), "dp")
    paused(held) and update(held, 1, "tick") == held and !(paused(play(held, "p"))) and restore(snapshot(held)) == held
}
expect {
    out = play(init(0), route_zero)
    update(out, 1, "next") == start(1, 2) and update(play(init(0), "v"), 1, "reset").difficulty == 3 and Str.contains(view(init(0)), "[Fire X]")
}
