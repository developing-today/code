import lib.RocCap
import kit.Tape
import lib.RocText
import lib.RocList

# Lemming Rescue: assign a few skills to a march of lemmings and save the
# quota before time runs out.
#
# Each level is a 20 by 10 grid. Ten lemmings drop from a hatch (H), one
# every four beats, and walk forward. A lemming steps up a single block and
# turns around at a taller wall or a blocker. With no ground underfoot it
# falls, and a fall of more than four cells kills it unless it holds a
# floater. Water (~) drowns it; reaching the exit (E) saves it.
#
# A and D pick the previous or next lemming still on the field. B makes the
# picked walker a blocker that turns the others around, U a builder that
# lays four bricks ahead of itself, G a digger that clears the diggable
# blocks (#) straight down until it reaches air or steel (=), and F gives
# any lemming a floater. Each skill has a budget: three on Easy, two on
# Normal and one on Hard. Save 5, 7 or 9 of the ten by beat 300.
#
# Every beat moves the lemmings in the order they came out, then the hatch
# releases the next one, so the same keys always replay the same run. The
# run's seed picks one of three levels.
Lem : { at : U64, right : Bool, st : U8, fall : U64, float : Bool, bricks : U64 }

Model : {
    seed : U64, difficulty : U64, grid : List(U8), lems : List(Lem), sel : U64,
    skills : List(U64), beats : U64, saved : U64, lost : U64, phase : Str, path : Str,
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
cols = 20

rows : U64
rows = 10

total : U64
total = 10

max_beats : U64
max_beats = 300

max_path : U64
max_path = 1000

seed_count : U64
seed_count = 90

## Walking, falling, blocking, building, digging, saved and lost.
st_walk : U8
st_walk = 87

st_fall : U8
st_fall = 70

st_block : U8
st_block = 66

st_build : U8
st_build = 85

st_dig : U8
st_dig = 68

st_saved : U8
st_saved = 83

st_lost : U8
st_lost = 88

air : U8
air = 46

brick : U8
brick = 35

steel : U8
steel = 61

water : U8
water = 126

exit : U8
exit = 69

levels : List(Str)
levels = [
    Str.concat(
        "=====================..................==..................==..................==#######...........=",
        "=......#...........==......#...........==......#.....#####.==......#~~~~.#.E.#.=====================",
    ),
    Str.concat(
        "=====================..................==###########.......==..........#.......==..........#.......=",
        "=####.######.......==....~.............==..............#...==~~~~~~~~~.....#.E.=====================",
    ),
    Str.concat(
        "=====================..................==..................==#####.............==....#.............=",
        "=....#.....######..==....#.....#....#..==....#.....#.E..#..==....#~~~~~######..=====================",
    ),
]

hatches : List(U64)
hatches = [61, 21, 41]

level_of : Model -> U64
level_of = |m| m.seed % 3

hatch : Model -> U64
hatch = |m| List.get(hatches, level_of(m)) ?? 21

quota : U64 -> U64
quota = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 7 } else { 9 }

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 3 } else if difficulty == 2 { 2 } else { 1 }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    {
        seed: s, difficulty, grid: Str.to_utf8(List.get(levels, s % 3) ?? ""), lems: [], sel: 0,
        skills: List.repeat(budget(difficulty), 4), beats: 0, saved: 0, lost: 0, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the field ---------------------------------------------------------------

nobody : Lem
nobody = { at: 0, right: Bool.True, st: st_lost, fall: 0, float: Bool.False, bricks: 0 }

cell : List(U8), U64 -> U8
cell = |grid, i| List.get(grid, i) ?? steel

solid : List(U8), U64 -> Bool
solid = |grid, i| {
    c = cell(grid, i)
    c == brick or c == steel
}

set_cell : List(U8), U64, U8 -> List(U8)
set_cell = |grid, at, value| List.map_with_index(grid, |c, i| if i == at { value } else { c })

lem_at : List(Lem), U64 -> Lem
lem_at = |lems, k| List.get(lems, k) ?? nobody

set_lem : List(Lem), U64, Lem -> List(Lem)
set_lem = |lems, k, lem| List.map_with_index(lems, |l, i| if i == k { lem } else { l })

active : Lem -> Bool
active = |l| l.st != st_saved and l.st != st_lost

## Another lemming standing as a blocker on `i`.
blocker_at : List(Lem), U64, U64 -> Bool
blocker_at = |lems, i, me| List.any(List.map_with_index(lems, |l, j| j != me and l.st == st_block and l.at == i), |b| b)

ahead : Lem -> U64
ahead = |l| if l.right { l.at + 1 } else { l.at - 1 }

## ---- one lemming's move --------------------------------------------------------

Ctx : { grid : List(U8), lems : List(Lem), saved : U64, lost : U64 }

## Puts lemming `k` back; one that has come to the exit or the water is done.
settle : Ctx, U64, Lem -> Ctx
settle = |c, k, l| {
    here = cell(c.grid, l.at)
    if active(l) and here == exit {
        { ..c, lems: set_lem(c.lems, k, { ..l, st: st_saved }), saved: c.saved + 1 }
    } else if active(l) and here == water {
        { ..c, lems: set_lem(c.lems, k, { ..l, st: st_lost }), lost: c.lost + 1 }
    } else {
        { ..c, lems: set_lem(c.lems, k, l) }
    }
}

fall_step : Ctx, U64, Lem -> Ctx
fall_step = |c, k, l| {
    below = l.at + cols
    if !(solid(c.grid, below)) {
        settle(c, k, { ..l, at: below, fall: l.fall + 1 })
    } else if l.fall > 4 and !(l.float) {
        { ..c, lems: set_lem(c.lems, k, { ..l, st: st_lost }), lost: c.lost + 1 }
    } else {
        settle(c, k, { ..l, st: st_walk })
    }
}

dig_step : Ctx, U64, Lem -> Ctx
dig_step = |c, k, l| {
    below = l.at + cols
    if cell(c.grid, below) == brick {
        settle({ ..c, grid: set_cell(c.grid, below, air) }, k, { ..l, at: below })
    } else if solid(c.grid, below) {
        settle(c, k, { ..l, st: st_walk })
    } else {
        settle(c, k, { ..l, st: st_fall, fall: 0 })
    }
}

build_step : Ctx, U64, Lem -> Ctx
build_step = |c, k, l| {
    t = ahead(l)
    b = t + cols
    under = cell(c.grid, b)
    if l.bricks > 0 and !(solid(c.grid, t)) and !(blocker_at(c.lems, t, k)) and (under == air or under == water) {
        laid = settle({ ..c, grid: set_cell(c.grid, b, brick) }, k, { ..l, at: t, bricks: l.bricks - 1 })
        now = lem_at(laid.lems, k)
        if now.bricks == 0 and now.st == st_build {
            { ..laid, lems: set_lem(laid.lems, k, { ..now, st: st_walk }) }
        } else { laid }
    } else {
        settle(c, k, { ..l, st: st_walk })
    }
}

walk_step : Ctx, U64, Lem -> Ctx
walk_step = |c, k, l| {
    t = ahead(l)
    if solid(c.grid, t) or blocker_at(c.lems, t, k) {
        up = t - cols
        if solid(c.grid, t) and !(solid(c.grid, up)) and !(solid(c.grid, l.at - cols)) and !(blocker_at(c.lems, up, k)) {
            settle(c, k, { ..l, at: up })
        } else {
            settle(c, k, { ..l, right: !(l.right) })
        }
    } else {
        settle(c, k, { ..l, at: t })
    }
}

step : Ctx, U64 -> Ctx
step = |c, k| {
    l = lem_at(c.lems, k)
    if !(active(l)) or l.st == st_block {
        c
    } else if l.st == st_fall {
        fall_step(c, k, l)
    } else if (l.st == st_walk or l.st == st_build) and !(solid(c.grid, l.at + cols)) {
        settle(c, k, { ..l, st: st_fall, at: l.at + cols, fall: 1 })
    } else if l.st == st_dig {
        dig_step(c, k, l)
    } else if l.st == st_build {
        build_step(c, k, l)
    } else {
        walk_step(c, k, l)
    }
}

## ---- a beat --------------------------------------------------------------------

tick : Model -> Model
tick = |m| {
    beats = m.beats + 1
    moved = List.fold(RocList.indices(List.len(m.lems)), { grid: m.grid, lems: m.lems, saved: m.saved, lost: m.lost }, |c, k| step(c, k))
    fresh = { at: hatch(m), right: Bool.True, st: st_walk, fall: 0, float: Bool.False, bricks: 0 }
    lems = if List.len(moved.lems) < total and beats % 4 == 1 { List.append(moved.lems, fresh) } else { moved.lems }
    after = { ..m, beats: beats, grid: moved.grid, lems: lems, saved: moved.saved, lost: moved.lost, path: "${m.path}." }
    done = List.len(lems) == total and !(List.any(lems, active))
    # The run ends as soon as the quota is out of reach, not at beat 300:
    # saved + still out + still in the hatch is the best possible finish.
    reachable = moved.saved + List.len(List.keep_if(lems, active)) + (total - List.len(lems))
    if done or beats >= max_beats or reachable < quota(m.difficulty) {
        { ..after, phase: if moved.saved >= quota(m.difficulty) { "won" } else { "lost" } }
    } else { reselect(after) }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Picks the next (d) or previous (a) lemming still on the field,
## wrapping around the ends so the pick never dead-ends.
select : Model, Str -> Model
select = |m, key| {
    live = List.keep_if(RocList.indices(List.len(m.lems)), |i| active(lem_at(m.lems, i)))
    forward = if key == "d" { List.first(List.keep_if(live, |i| i > m.sel)) } else { List.last(List.keep_if(live, |i| i < m.sel)) }
    wrapped = if key == "d" { List.first(live) } else { List.last(live) }
    match forward {
        Ok(i) => { ..m, sel: i }
        Err(_) => match wrapped {
            Ok(i) => { ..m, sel: i }
            Err(_) => m
        }
    }
}

## When the picked lemming is saved or lost, move the pick to the next
## lemming still out instead of leaving skills aimed at a ghost.
reselect : Model -> Model
reselect = |m|
    if m.sel < List.len(m.lems) and active(lem_at(m.lems, m.sel)) {
        m
    } else {
        live = List.keep_if(RocList.indices(List.len(m.lems)), |i| active(lem_at(m.lems, i)))
        next = List.first(List.keep_if(live, |i| i > m.sel))
        match next {
            Ok(i) => { ..m, sel: i }
            Err(_) => match List.first(live) {
                Ok(i) => { ..m, sel: i }
                Err(_) => m
            }
        }
    }

skill_slot : Str -> U64
skill_slot = |key| if key == "b" { 0 } else if key == "u" { 1 } else if key == "g" { 2 } else { 3 }

## Gives the picked lemming a skill; leaves the model alone when it cannot.
assign : Model, Str -> Model
assign = |m, key| {
    slot = skill_slot(key)
    have = List.get(m.skills, slot) ?? 0
    l = lem_at(m.lems, m.sel)
    if m.sel >= List.len(m.lems) or !(active(l)) or have == 0 {
        m
    } else {
        spent = List.map_with_index(m.skills, |n, i| if i == slot { n - 1 } else { n })
        changed = if key == "f" {
            if l.float { Err({}) } else { Ok({ ..l, float: Bool.True }) }
        } else if l.st != st_walk {
            Err({})
        } else if key == "b" {
            Ok({ ..l, st: st_block })
        } else if key == "u" {
            Ok({ ..l, st: st_build, bricks: 4 })
        } else if cell(m.grid, l.at + cols) != brick {
            Err({})
        } else {
            Ok({ ..l, st: st_dig })
        }
        match changed {
            Ok(lem) => { ..m, skills: spent, lems: set_lem(m.lems, m.sel, lem) }
            Err(_) => m
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "x" and m.path == "" { { ..m, path: "x" } }
    else if key == "a" or key == "d" {
        picked = select(m, key)
        if picked.sel != m.sel { capped({ ..picked, path: "${m.path}${key}" }) } else { m }
    } else if key == "b" or key == "u" or key == "g" or key == "f" {
        given = assign(m, key)
        if given.skills != m.skills { capped({ ..given, path: "${m.path}${key}" }) } else { m }
    } else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 250)

## ---- view ----------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

## Each lemming home is worth 100. A win adds 20 for every unused skill
## and a point for every beat left on the clock, so a fast clean rescue
## outscores a slow one.
score : Model -> U64
score = |m| m.saved * 100 + (if m.phase == "won" { 20 * List.sum(m.skills) + (max_beats - m.beats) } else { 0 })

glyph : Model, Lem, U64 -> U8
glyph = |m, l, k|
    if k == m.sel { 64 }
    else if l.st == st_fall { 118 }
    else if l.st == st_block { 84 }
    else if l.st == st_build { 47 }
    else if l.st == st_dig { 85 }
    else if l.right { 62 }
    else { 60 }

square : Model, U64 -> U8
square = |m, i| {
    numbered = List.map_with_index(m.lems, |l, k| { l, k })
    match List.last(List.keep_if(numbered, |e| active(e.l) and e.l.at == i)) {
        Ok(e) => glyph(m, e.l, e.k)
        Err(_) => {
            c = cell(m.grid, i)
            if i == hatch(m) and c == air { 72 } else { c }
        }
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.map(RocList.indices(cols), |col| square(m, row * cols + col)))), "\n")

out : Model -> U64
out = |m| List.len(List.keep_if(m.lems, active))

skill_count : Model, U64 -> Str
skill_count = |m, i| (List.get(m.skills, i) ?? 0).to_str()

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Enough lemmings are home! Reset to play again." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "Too few made it home. Reset to retry." }
    else if m.path == "" { "X opens the hatch. Save ${quota(m.difficulty).to_str()} of the ten." }
    else if out(m) == 0 { "No lemming on the field right now." }
    else { "The picked lemming shows as @." }

view : Model -> Str
view = |m| {
    status = "Beat ${m.beats.to_str()} of 300  Out ${out(m).to_str()}  Home ${m.saved.to_str()} of ${quota(m.difficulty).to_str()}  Lost ${m.lost.to_str()}"
    skills = "Block ${skill_count(m, 0)}  Build ${skill_count(m, 1)}  Dig ${skill_count(m, 2)}  Float ${skill_count(m, 3)}"
    hint = if m.path == "" { "X start  V level before play" } else { "A D pick  B block  U build  G dig  F float" }
    "LEMMING RESCUE  ${level_name(m)}  Level ${(level_of(m) + 1).to_str()}  ${score(m).to_str()} pts\n${board(m)}\n${status}\n${skills}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = score(m).to_str()
    result = "{\"app_id\":\"lemming-rescue\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Lemming Rescue ${m.phase} on ${level_name(m)}, ${m.saved.to_str()} saved\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"saved\":${m.saved.to_str()},\"lost\":${m.lost.to_str()},\"beats\":${m.beats.to_str()},\"app_result\":${result}}"
}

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
snapshot = |m| Tape.write("LR1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "LR1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Level 1 on Normal: bridge the gap twice, dig into the box, float the
## drop and dig again.
route_zero : Str
route_zero = "x.......u....u.........g.....df..ddg..af................................"

## Level 3 on Normal: two bridges over the water, then a hole in the box.
route_two : Str
route_two = "x.....u....u.........g..........................................."

expect {
    won = play(init(0), route_zero)
    won.phase == "won" and won.saved == 10 and won.lost == 0 and won.beats == 61 and won.skills == [2, 0, 0, 0] and score(won) == 1279 and restore(snapshot(won)) == won
}
expect {
    won = play(init(2), route_two)
    won.phase == "won" and won.saved == 10 and won.lost == 0 and won.beats == 61 and won.skills == [2, 0, 1, 2] and score(won) == 1339
}
expect {
    won = play(init(1), "x...........u...........f.ddu....af..dg...................dddg............")
    won.phase == "won" and won.saved == 9 and won.lost == 1 and won.beats == 60 and score(won) == 1180
}
expect board(init(2)) == "====================\n=..................=\n=H.................=\n=#####.............=\n=....#.............=\n=....#.....######..=\n=....#.....#....#..=\n=....#.....#.E..#..=\n=....#~~~~~######..=\n===================="
expect {
    early = play(init(2), "x...........")
    drowned = play(init(2), "x.............")
    early.lost == 0 and List.len(early.lems) == 3 and drowned.lost == 1 and drowned.saved == 0 and List.len(drowned.lems) == 4
}
expect play(init(2), "x.....").lems == [{ at: 45, right: Bool.True, st: st_walk, fall: 0, float: Bool.False, bricks: 0 }, { at: 41, right: Bool.True, st: st_walk, fall: 0, float: Bool.False, bricks: 0 }]
expect {
    built = play(init(2), "x.....u....")
    List.map(RocList.indices(4), |i| cell(built.grid, 66 + i)) == [brick, brick, brick, brick] and (lem_at(built.lems, 0)).at == 49 and built.skills == [2, 1, 2, 2]
}
expect play(init(2), "x.gg").skills == [2, 2, 1, 2] and play(init(2), "x.gg").path == "x.g" and play(init(2), "x.ff").skills == [2, 2, 2, 1] and play(init(2), "x.ff").path == "x.f"
expect {
    two = play(init(2), "x.....d")
    two.sel == 1 and two.path == "x.....d" and play(two, "a").sel == 0 and play(init(2), "x.a").path == "x."
}
expect {
    blocked = play(init(2), "x...b........")
    (lem_at(blocked.lems, 0)).st == st_block and (lem_at(blocked.lems, 1)).at == 42 and !((lem_at(blocked.lems, 1)).right)
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and harder.skills == [1, 1, 1, 1] and play(init(0), "vvv") == init(0) and play(harder, "x.v").difficulty == 3
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "u") == play(init(0), route_zero)
expect init(93) == init(3) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "....").beats == 0 and play(init(0), "uq").path == ""
expect restore("${snapshot(play(init(0), "x."))}q") == init(0)
expect restore("LR1104") == init(0) and restore("LR1002") == init(0) and restore("LR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1279")
# Selection wraps, the pick follows the living, and a hopeless run ends
# at once instead of dragging to beat 300.
expect {
    two = play(init(2), "x.....")
    play(two, "d").sel == 1 and play(play(two, "d"), "d").sel == 0 and play(two, "a").sel == 1
}
expect {
    # First lemming drowns on level 3 while picked; the pick moves on.
    drowned = play(init(2), "x.............")
    drowned.lost == 1 and drowned.sel != 0 and active(lem_at(drowned.lems, drowned.sel))
}
expect {
    # Hard needs 9 of 10: the second loss ends the run immediately.
    hard = play(init(2), "vx..............................")
    hard.phase == "lost" and hard.lost == 2 and hard.beats < 100
}
expect Str.contains(wants(play(init(0), "x")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and !(Str.contains(wants(play(init(0), route_zero)), "time.tick"))
