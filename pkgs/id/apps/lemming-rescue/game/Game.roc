import lib.RocCap
import kit.Tape
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Lemming Rescue: assign a few skills to a march of lemmings and save the
# quota before time runs out.
#
# Each level is a 20 by 10 grid. Ten lemmings drop from a hatch (H), one
# every four beats, and walk forward. A lemming steps up a single block and
# turns around at a taller wall or a blocker. With no ground underfoot it
# falls, and a fall of more than four cells kills it unless it holds a
# floater. Water (~) drowns it; reaching the exit (E) saves it.
#
# A and D pick the previous or next lemming still on the field. B makes
# the picked walker a blocker that turns the others around -- B again
# releases it, free -- U a builder that lays four bricks ahead of itself
# (only where a gap waits below, so the budget is never spent on a bridge
# to nowhere), G a digger that clears the diggable blocks (#) straight
# down until it reaches air or steel (=), and F gives any lemming a
# floater. Each skill has a budget of three on Easy and two on Normal
# and Hard; the quota is 5, 7 or 9 of the ten, so Hard's challenge is
# the quota, not a budget too small to bridge a level. The clock is 300
# beats, less 30 for each stage past the first. The state-aware button
# row under the board (Buttons: [start] [level] [reset], then the skill
# row with [wait], [giveup] and, once the quota is home, [finish]) sends
# its labels verbatim as input; single keys and bare words are aliases.
# Every refused input -- before the hatch opens, during the run and
# after it ends -- says why and is taped as its uppercase key (or ? for
# an unknown word, ; for an empty one), so a snapshot replays the
# refusal too. When the run ends, [next] moves to the next seed: a win
# steps the difficulty up, and a win on Hard steps the stage up instead
# (a shorter clock), until the last stage. [rematch] retries the same
# seed, and [reset] always keeps seed, difficulty and stage.
#
# Every beat moves the lemmings in the order they came out, then the hatch
# releases the next one, so the same keys always replay the same run. The
# run's seed picks one of three levels.
Lem : { at : U64, right : Bool, st : U8, fall : U64, float : Bool, bricks : U64 }

Model : {
    refused_caps : List(Str),
    seed : U64, difficulty : U64, stage : U64, started : Bool, grid : List(U8),
    lems : List(Lem), sel : U64, skills : List(U64), beats : U64, saved : U64,
    lost : U64, phase : Str, path : Str, msg : Str, msg_until : U64, paused : Bool,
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

## Stages past the first (earned by winning on Hard) shorten the clock
## by 30 beats each; stage 6, the last, allows 120 beats.
max_stage : U64
max_stage = 6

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
budget = |difficulty| if difficulty == 1 { 3 } else { 2 }

start_at : U64, U64, U64 -> Model
start_at = |seed, difficulty, stage| {
    s = seed % seed_count
    {
        refused_caps: [],
        seed: s, difficulty, stage: if stage > max_stage { max_stage } else { stage },
        started: Bool.False, grid: Str.to_utf8(List.get(levels, s % 3) ?? ""), lems: [], sel: 0,
        skills: List.repeat(budget(difficulty), 4), beats: 0, saved: 0, lost: 0, phase: "in_progress", path: "",
        msg: "", msg_until: 0, paused: Bool.False,
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| start_at(seed, difficulty, 0)

## Beats allowed this run: the stage clock.
beat_limit : Model -> U64
beat_limit = |m| if m.stage > max_stage { 120 } else { max_beats - 30 * m.stage }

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
    # Blockers never walk home on their own, so once the hatch is empty
    # and only blockers remain with the quota met, the run is decided;
    # below quota it continues, because a blocker can still be released.
    blockers_only = List.len(lems) == total and !(List.any(lems, |l| active(l) and l.st != st_block))
    # The run ends as soon as the quota is out of reach, not at beat 300:
    # saved + still out + still in the hatch is the best possible finish.
    best = moved.saved + List.len(List.keep_if(lems, active)) + (total - List.len(lems))
    ended = if done or beats >= beat_limit(m) or best < quota(m.difficulty) or (blockers_only and moved.saved >= quota(m.difficulty)) {
        { ..after, phase: if moved.saved >= quota(m.difficulty) { "won" } else { "lost" } }
    } else { reselect(after) }
    if moved.saved > m.saved {
        say(ended, "Home! ${moved.saved.to_str()} of ${quota(m.difficulty).to_str()} needed.")
    } else if moved.lost > m.lost {
        say(ended, "A lemming is lost (${moved.lost.to_str()} gone).")
    } else { ended }
}

## A started run that has used every input slot ends, won if the quota
## is already home and lost otherwise -- spamming picks or refusals to
## fill the tape can neither steal a win below quota nor throw away one
## already earned (but the score's time bonus is forfeited at the cap).
## Before the hatch opens the tape may fill with refusals without
## ending anything; [start] then begins a fresh tape.
capped : Model -> Model
capped = |m|
    if m.started and m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path {
        { ..m, phase: if m.saved >= quota(m.difficulty) { "won" } else { "lost" } }
    } else { m }

## A message that stays up for a few beats, so a refusal or an event is
## readable between beats instead of flashing past at four beats a second.
say : Model, Str -> Model
say = |m, text| { ..m, msg: text, msg_until: m.beats + 16 }

## A refused input: it explains itself and is taped as a marker (the
## uppercase key, or ? for an unknown word), so restore replays the same
## refusal and lands on the same model. It still spends an input slot.
reject : Model, Str, Str -> Model
reject = |m, marker, text|
    if Str.count_utf8_bytes(m.path) >= max_path { say(m, text) }
    else { capped(say({ ..m, path: "${m.path}${marker}" }, text)) }

## Picks the next (d) or previous (a) lemming still on the field,
## wrapping around the ends so the pick never dead-ends.
select : Model, Str -> Model
select = |m, key| {
    live = List.keep_if(RocList.indices(List.len(m.lems)), |i| active(lem_at(m.lems, i)))
    forward = if key == "d" { List.first(List.keep_if(live, |i| i > m.sel)) } else { List.last(List.keep_if(live, |i| i < m.sel)) }
    wrapped = if key == "d" { List.first(live) } else { List.last(live) }
    picked = match forward {
        Ok(i) => Ok(i)
        Err(_) => wrapped
    }
    marker = if key == "d" { "D" } else { "A" }
    if List.is_empty(live) {
        reject(m, marker, "No lemming on the field yet - the hatch drops one every four beats.")
    } else if List.len(live) == 1 {
        reject(m, marker, "Only one lemming out - @ is already the pick.")
    } else {
        match picked {
            Ok(i) => capped(say({ ..m, sel: i, path: "${m.path}${key}" }, "Picked lemming ${(i + 1).to_str()} (@)."))
            Err(_) => reject(m, marker, "No lemming on the field yet - the hatch drops one every four beats.")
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

skill_name : Str -> Str
skill_name = |key| if key == "b" { "Block" } else if key == "u" { "Build" } else if key == "g" { "Dig" } else { "Float" }

skill_marker : Str -> Str
skill_marker = |key| if key == "b" { "B" } else if key == "u" { "U" } else if key == "g" { "G" } else { "F" }

state_word : Lem -> Str
state_word = |l|
    if l.st == st_fall { "falling" }
    else if l.st == st_block { "blocking" }
    else if l.st == st_build { "building" }
    else if l.st == st_dig { "digging" }
    else if l.right { "walking right" }
    else { "walking left" }

## A builder only lays a brick where the square ahead is open with a gap
## (air or water) under it; anywhere else the skill would be spent and
## the lemming would just keep walking, so the assignment is refused.
can_build : Model, Lem -> Bool
can_build = |m, l| {
    col = l.at % cols
    if (l.right and col == cols - 1) or (!(l.right) and col == 0) {
        Bool.False
    } else {
        t = ahead(l)
        under = cell(m.grid, t + cols)
        !(solid(m.grid, t)) and !(blocker_at(m.lems, t, m.sel)) and (under == air or under == water)
    }
}

## Gives the picked lemming a skill, or says exactly why it cannot.
## Block on a blocker releases it for free; every other success spends
## one of the skill's budget and is taped as its key.
assign : Model, Str -> Model
assign = |m, key| {
    slot = skill_slot(key)
    have = List.get(m.skills, slot) ?? 0
    l = lem_at(m.lems, m.sel)
    label = skill_name(key)
    if m.sel >= List.len(m.lems) or !(active(l)) {
        reject(m, skill_marker(key), "No lemming picked yet - wait for the hatch, then [left]/[right] picks one.")
    } else if key == "b" and l.st == st_block {
        capped(say({ ..m, lems: set_lem(m.lems, m.sel, { ..l, st: st_walk }), path: "${m.path}b" }, "Blocker released - @ walks again, no budget spent."))
    } else if have == 0 {
        reject(m, skill_marker(key), "No ${label} left - that budget is spent.")
    } else if key == "f" and l.float {
        reject(m, skill_marker(key), "@ already holds a floater.")
    } else if key != "f" and l.st != st_walk {
        reject(m, skill_marker(key), "@ is ${state_word(l)} - Block, Build and Dig need a walker; Float works anytime.")
    } else if key == "g" and cell(m.grid, l.at + cols) != brick {
        reject(m, skill_marker(key), "Dig needs a # block directly under @ - nothing spent.")
    } else if key == "u" and !(can_build(m, l)) {
        reject(m, skill_marker(key), "Build needs open air ahead of @ with a gap below - nothing spent.")
    } else {
        spent = List.map_with_index(m.skills, |n, i| if i == slot { n - 1 } else { n })
        changed = if key == "f" { { ..l, float: Bool.True } }
            else if key == "b" { { ..l, st: st_block } }
            else if key == "u" { { ..l, st: st_build, bricks: 4 } }
            else { { ..l, st: st_dig } }
        note = if key == "f" { "@ holds a floater now - long falls are safe." }
            else if key == "b" { "@ blocks the way - others turn back. [block] again releases it." }
            else if key == "u" { "@ builds four bricks ahead." }
            else { "@ digs straight down." }
        capped(say({ ..m, skills: spent, lems: set_lem(m.lems, m.sel, changed), path: "${m.path}${key}" }, note))
    }
}

## The next run after this one: the next seed. A win steps the
## difficulty up until Hard, then the stage up (a shorter clock) until
## the last stage, so [next] after a win is always a harder run; a loss
## keeps the difficulty and stage it was lost at.
next_level : Model -> Model
next_level = |m|
    if m.phase == "won" and m.difficulty < 3 { start_at(m.seed + 1, m.difficulty + 1, m.stage) }
    else if m.phase == "won" and m.stage < max_stage { start_at(m.seed + 1, 3, m.stage + 1) }
    else { start_at(m.seed + 1, m.difficulty, m.stage) }

## One beat, if a run is actually under way.
beat : Model -> Model
beat = |m| if m.phase != "in_progress" or !(m.started) or m.paused { m } else { capped(tick(m)) }

## Button labels, words and single keys are one vocabulary: the row
## under the board sends its label verbatim, and every label lands here.
## [next] is always the next run, never "next lemming" -- [right] picks.
canonical : Str -> Str
canonical = |word|
    if word == "start" or word == "[start]" or word == "open" or word == "go" or word == "play" { "x" }
    else if word == "level" or word == "[level]" or word == "difficulty" { "v" }
    else if word == "left" or word == "[left]" or word == "prev" or word == "previous" { "a" }
    else if word == "right" or word == "[right]" { "d" }
    else if word == "block" or word == "[block]" or word == "blocker" { "b" }
    else if word == "build" or word == "[build]" or word == "builder" { "u" }
    else if word == "dig" or word == "[dig]" or word == "digger" { "g" }
    else if word == "float" or word == "[float]" or word == "floater" { "f" }
    else if word == "rematch" or word == "[rematch]" or word == "retry" or word == "again" { "r" }
    else if word == "next" or word == "[next]" { "n" }
    else if word == "finish" or word == "[finish]" or word == "done" { "e" }
    else if word == "giveup" or word == "[giveup]" or word == "give-up" or word == "forfeit" { "q" }
    else if word == "restart" or word == "[reset]" { "reset" }
    else if word == "p" or word == "pause" or word == "[pause]" { "pause" }
    else if word == "resume" or word == "[resume]" { "resume" }
    else if word == "wait" or word == "[wait]" or word == "tick" or word == "." { "w" }
    else { word }

## The tape marker a refused key replays as: its uppercase key, ; for an
## empty command, ? for anything unknown.
marker_of : Str -> Str
marker_of = |key|
    if key == "a" { "A" }
    else if key == "d" { "D" }
    else if key == "b" { "B" }
    else if key == "u" { "U" }
    else if key == "g" { "G" }
    else if key == "f" { "F" }
    else if key == "x" { "X" }
    else if key == "v" { "V" }
    else if key == "n" { "N" }
    else if key == "r" { "R" }
    else if key == "w" { "W" }
    else if key == "e" { "E" }
    else if key == "q" { "Q" }
    else if key == ";" { ";" }
    else { "?" }

## Why a command was refused before the hatch opened or after the run
## ended, naming the buttons that do work in that state.
setup_refusal : Str -> Str
setup_refusal = |key|
    if key == ";" { "Empty command - type a button label: [start], [level] or [reset]." }
    else if marker_of(key) == "?" { "Unknown command. Before the hatch opens: [start], [level] or [reset]." }
    else { "The hatch is not open yet - [start] opens it, [level] picks the difficulty, [reset] restarts the setup." }

over_refusal : Str -> Str
over_refusal = |key|
    if key == ";" { "Empty command - type a button label: [next], [rematch], [level] or [reset]." }
    else if marker_of(key) == "?" { "Unknown command. The run is over: [next], [rematch], [level] or [reset]." }
    else { "The run is over - [next] moves on, [rematch] retries it, [level] re-picks the difficulty, [reset] restarts the setup." }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps }
        }
    } else {
        { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw|
    if RocCap.is_beat(raw) {
        beat(m)
    } else if Str.contains(raw, "{") {
        # Host events that are not beats (pointer frames and the like)
        # are not commands and never reach the tape.
        m
    } else {
        parts = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
        word = if RocText.lowercase(Str.trim(raw)) == "play again" { "rematch" }
            else if List.len(parts) == 1 { RocText.lowercase(List.get(parts, 0) ?? "") }
            else if List.is_empty(parts) { "" }
            else { "unknown" }
        key = if word == "" { ";" } else { canonical(word) }
        if key == "reset" {
            # Reset keeps the seed, the difficulty and the stage.
            start_at(m.seed, m.difficulty, m.stage)
        } else if key == "pause" or key == "resume" {
            if m.phase != "in_progress" {
                { ..m, msg: "The run is over - [next], [rematch], or [reset].", msg_until: m.beats + 2 }
            } else if key == "resume" or m.paused {
                { ..m, paused: Bool.False, msg: "Resumed.", msg_until: m.beats + 2 }
            } else {
                { ..m, paused: Bool.True, msg: "PAUSED - press [p] or [resume] to continue.", msg_until: m.beats + 2 }
            }
        } else if m.phase != "in_progress" {
            # The run is over: [next] escalates, [rematch] (or [start])
            # retries the same setup, [level] re-picks the difficulty.
            # Anything else is refused out loud and taped, not ignored.
            if key == "n" { next_level(m) }
            else if key == "r" or key == "x" { start_at(m.seed, m.difficulty, m.stage) }
            else if key == "v" { start_at(m.seed, 1 + m.difficulty % 3, m.stage) }
            else { reject(m, marker_of(key), over_refusal(key)) }
        } else if m.paused {
            { ..m, msg: "PAUSED - press [p] or [resume] to continue.", msg_until: m.beats + 2 }
        } else if !(m.started) {
            # Before the hatch opens only [start] and [level] mean
            # anything; the rest is refused out loud and taped, so the
            # setup screen never swallows an input in silence.
            if key == "x" {
                say({ ..m, started: Bool.True, path: "x" }, "Hatch open! Save ${quota(m.difficulty).to_str()} of ${total.to_str()} by beat ${beat_limit(m).to_str()} - the first lemming drops on beat 1.")
            } else if key == "v" {
                start_at(m.seed, 1 + m.difficulty % 3, m.stage)
            } else { reject(m, marker_of(key), setup_refusal(key)) }
        } else if key == "w" {
            beat(m)
        } else if key == "x" {
            reject(m, "X", "The hatch is already open - [left]/[right] picks, [block]/[build]/[dig]/[float] assign.")
        } else if key == "v" {
            reject(m, "V", "Level locks once the hatch opens - [reset], then [level], to change it.")
        } else if key == "n" {
            reject(m, "N", "Next unlocks when the run ends - [right] picks the next lemming.")
        } else if key == "r" {
            reject(m, "R", "Rematch unlocks when the run ends - [reset] restarts this run now.")
        } else if key == "a" or key == "d" {
            select(m, key)
        } else if key == "b" or key == "u" or key == "g" or key == "f" {
            assign(m, key)
        } else if key == "e" {
            # [finish] banks a win the moment the quota is home, trading
            # the extra saves still out there for the time bonus.
            if m.saved >= quota(m.difficulty) {
                capped(say({ ..m, phase: "won", path: "${m.path}e" }, "Finished with the quota home."))
            } else {
                reject(m, "E", "Finish unlocks once the quota is home - ${(quota(m.difficulty) - m.saved).to_str()} still to save.")
            }
        } else if key == "q" {
            capped(say({ ..m, phase: "lost", path: "${m.path}q" }, "Given up - the run is lost."))
        } else if key == ";" {
            reject(m, ";", "Empty command - type a button label like [right], [build] or [wait].")
        } else {
            reject(m, "?", "Unknown command. Try [left], [right], [block], [build], [dig], [float], [wait], [pause], [giveup] or [reset].")
        }
    }


wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.started and m.phase == "in_progress" and !m.paused, 250)

## ---- view ----------------------------------------------------------------------

diff_name : U64 -> Str
diff_name = |difficulty| if difficulty == 1 { "Easy" } else if difficulty == 2 { "Normal" } else { "Hard" }

level_name : Model -> Str
level_name = |m| diff_name(m.difficulty)

## Each lemming home is worth 100. A win adds 20 for every unused
## skill, a point for every beat left on the stage clock, 100 for each
## difficulty step above Easy and 50 for each stage past the first, so
## a fast clean rescue on a harder setup outscores a slow easy one.
## A win banked by filling the input tape forfeits the time bonus.
score : Model -> U64
score = |m| {
    time_bonus = if Str.count_utf8_bytes(m.path) < max_path and m.beats < beat_limit(m) { beat_limit(m) - m.beats } else { 0 }
    m.saved * 100 + (if m.phase == "won" { 20 * List.sum(m.skills) + time_bonus + 100 * (m.difficulty - 1) + 50 * m.stage } else { 0 })
}

## The end-of-run grade, S to F: a perfect ten is S, a win with two to
## spare over the quota (or nine home) is A, any other win B; a loss
## within two of the quota is C, three or more home is D, else F.
## Still running, there is no grade yet.
grade : Model -> Str
grade = |m|
    if m.phase == "won" and m.saved == total { "S" }
    else if m.phase == "won" and (m.saved >= quota(m.difficulty) + 2 or m.saved >= 9) { "A" }
    else if m.phase == "won" { "B" }
    else if m.phase == "lost" and m.saved + 2 >= quota(m.difficulty) { "C" }
    else if m.phase == "lost" and m.saved >= 3 { "D" }
    else if m.phase == "lost" { "F" }
    else { "-" }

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

## Best possible finish from here: home already, still out, still in
## the hatch. The margin over the quota is how many more can be lost.
reachable : Model -> U64
reachable = |m| m.saved + out(m) + (total - List.len(m.lems))

margin : Model -> U64
margin = |m| if reachable(m) > quota(m.difficulty) { reachable(m) - quota(m.difficulty) } else { 0 }

## The picked lemming is about to step into water.
picked_in_peril : Model -> Bool
picked_in_peril = |m| {
    l = lem_at(m.lems, m.sel)
    col = l.at % cols
    m.sel < List.len(m.lems) and active(l) and l.st == st_walk
        and !((l.right and col == cols - 1) or (!(l.right) and col == 0))
        and cell(m.grid, ahead(l)) == water
}

## Always a line of its own, so the player can scan for it: the worst
## thing about to happen, or that there is none.
danger : Model -> Str
danger = |m|
    if m.phase != "in_progress" { "DANGER: none - the run is over." }
    else if !(m.started) { "DANGER: none yet - the hatch is closed." }
    else if margin(m) == 0 and m.saved < quota(m.difficulty) { "DANGER: one more loss ends the run!" }
    else if picked_in_peril(m) { "DANGER: @ is about to step into water!" }
    else if List.any(m.lems, |l| active(l) and l.st == st_fall and l.fall >= 3 and !(l.float)) { "DANGER: a lemming is falling too far without a floater!" }
    else if m.beats + 30 >= beat_limit(m) and m.saved < quota(m.difficulty) { "DANGER: the clock is nearly out!" }
    else { "DANGER: none right now." }

goal : Model -> Str
goal = |m|
    if m.phase == "won" { "GOAL MET: ${m.saved.to_str()} home, quota was ${quota(m.difficulty).to_str()}. Grade ${grade(m)}." }
    else if m.phase == "lost" { "GOAL MISSED: ${m.saved.to_str()} home of ${quota(m.difficulty).to_str()} needed. Grade ${grade(m)}." }
    else if m.saved >= quota(m.difficulty) { "GOAL MET: quota home - every extra lemming is +100, or [finish] banks the win now." }
    else { "GOAL: save ${quota(m.difficulty).to_str()} of ${total.to_str()} - ${(quota(m.difficulty) - m.saved).to_str()} to go, can lose ${margin(m).to_str()} more." }

only_blockers : Model -> Bool
only_blockers = |m| out(m) > 0 and !(List.any(m.lems, |l| active(l) and l.st != st_block))

## The message line: a fresh refusal or event first, then the state of
## the run worked out from the model, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    picked = lem_at(m.lems, m.sel)
    if m.phase == "won" {
        harder = if m.difficulty < 3 { " at ${diff_name(m.difficulty + 1)}" }
            else if m.stage < max_stage { " on stage ${(m.stage + 2).to_str()}, a ${beat_limit(start_at(m.seed, m.difficulty, m.stage + 1)).to_str()}-beat clock" }
            else { " at the last stage" }
        "WIN! Enough lemmings are home, grade ${grade(m)}. [next]: the next level${harder}. [rematch]: this level again."
    } else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path {
        "Out of moves, grade ${grade(m)}. [rematch] to retry this level, [next] to move on."
    } else if m.phase == "lost" {
        "Too few made it home, grade ${grade(m)}. [rematch] to retry this level, [next] to move on."
    } else if !(m.started) and m.msg != "" and m.beats < m.msg_until {
        m.msg
    } else if !(m.started) {
        "[start] opens the hatch; [level] picks the difficulty first. Skills need a lemming out."
    } else if m.msg != "" and m.beats < m.msg_until {
        m.msg
    } else if out(m) == 0 {
        "No lemming on the field right now - the hatch drops one every four beats."
    } else if only_blockers(m) {
        "Only blockers are left out - pick one and press [block] to release it."
    } else {
        floater = if picked.float { ", floater held" } else { "" }
        "@ is lemming ${(m.sel + 1).to_str()}: ${state_word(picked)}${floater}."
    }
}

view : Model -> Str
view = |m| {
    status = "Beat ${m.beats.to_str()} of ${beat_limit(m).to_str()}  Out ${out(m).to_str()}  Hatch ${(total - List.len(m.lems)).to_str()}  Home ${m.saved.to_str()} of ${quota(m.difficulty).to_str()}  Lost ${m.lost.to_str()}"
    skills = "Block ${skill_count(m, 0)}  Build ${skill_count(m, 1)}  Dig ${skill_count(m, 2)}  Float ${skill_count(m, 3)}"
    buttons = if m.phase != "in_progress" {
        "Buttons: [next] [rematch] [level] [reset]"
    } else if m.paused {
        "Buttons: [resume] [reset]"
    } else if !(m.started) {
        "Buttons: [start] [level] [reset]"
    } else if m.saved >= quota(m.difficulty) {
        "Buttons: [left] [right] [block] [build] [dig] [float] [wait] [finish] [giveup] [reset]"
    } else {
        "Buttons: [left] [right] [block] [build] [dig] [float] [wait] [giveup] [reset]"
    }
    keys = if m.phase != "in_progress" {
        "Keys: n next  r rematch  v level  reset keeps seed, difficulty and stage"
    } else if m.paused {
        "PAUSED - Keys: p/resume continue  reset restarts stage"
    } else if !(m.started) {
        "Keys: x start  v level before play  p pause"
    } else {
        "Keys: a/d pick  b block/release  u build  g dig  f float  w wait  p pause  q giveup"
    }
    grade_part = if m.phase == "in_progress" { "" } else { "  Grade ${grade(m)}" }
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    "LEMMING RESCUE  ${level_name(m)}  Level ${(level_of(m) + 1).to_str()}  Stage ${(m.stage + 1).to_str()}  ${score(m).to_str()} pts${grade_part}${pause_tag}\n${board(m)}\n${status}\n${skills}\n${goal(m)}\n${danger(m)}\n${notice(m)}\n${keys}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = score(m).to_str()
    result = "{\"app_id\":\"lemming-rescue\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"grade\":\"${grade(m)}\",\"summary\":\"Lemming Rescue ${m.phase} on ${level_name(m)} stage ${(m.stage + 1).to_str()}, ${m.saved.to_str()} saved, grade ${grade(m)}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"stage\":${(m.stage + 1).to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"saved\":${m.saved.to_str()},\"lost\":${m.lost.to_str()},\"beats\":${m.beats.to_str()},\"grade\":\"${grade(m)}\",\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "wait") } else { update(m, 1, key) }

# The header holds the seed and the difficulty; the tape holds every
# input that mattered, refused ones as uppercase markers, so restore
# rebuilds the field, the run and the last message. A stage past the
# first rides as an additive ~stage suffix: stage-one snapshots are
# byte-identical to legacy ones, and a forged suffix (a stage past the
# last, a leading zero, junk after it) is refused whole. Either way the
# tape must replay to exactly the snapshot it came from, so a forged
# snapshot can only ever name a reachable run.
base_snapshot : Model -> Str
base_snapshot = |m| Tape.write("LR1", m.seed, m.difficulty, m.path)

snapshot : Model -> Str
snapshot = |m| {
    with_stage = if m.stage == 0 { base_snapshot(m) } else { "${base_snapshot(m)}~${m.stage.to_str()}" }
    if m.paused { "${with_stage}|paused" } else { with_stage }
}

replay_at_stage : Str, U64 -> Model
replay_at_stage = |text, stage|
    Tape.replay(text, "LR1", { seeds: seed_count, levels: 3, budget: max_path }, |seed, difficulty| start_at(seed, difficulty, stage), tape_key, base_snapshot) ?? init(0)

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    raw_text = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    parts = Str.split_on(raw_text, "~")
    rebuilt = if List.len(parts) == 1 {
        replay_at_stage(raw_text, 0)
    } else if List.len(parts) == 2 {
        suffix = List.get(parts, 1) ?? ""
        match U64.from_str(suffix) {
            Ok(stage) => if stage >= 1 and stage <= max_stage and stage.to_str() == suffix {
                replay_at_stage(List.get(parts, 0) ?? "", stage)
            } else { init(0) }
            Err(_) => init(0)
        }
    } else { init(0) }
    if was_paused and rebuilt.phase == "in_progress" and rebuilt.started {
        { ..rebuilt, paused: Bool.True }
    } else {
        rebuilt
    }
}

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
    won.phase == "won" and won.saved == 10 and won.lost == 0 and won.beats == 61 and won.skills == [2, 0, 0, 0] and score(won) == 1379 and grade(won) == "S" and restore(snapshot(won)) == won
}
expect {
    won = play(init(2), route_two)
    won.phase == "won" and won.saved == 10 and won.lost == 0 and won.beats == 61 and won.skills == [2, 0, 1, 2] and score(won) == 1439 and grade(won) == "S"
}
expect {
    won = play(init(1), "x...........u...........f.ddu....af..dg...................dddg............")
    won.phase == "won" and won.saved == 9 and won.lost == 1 and won.beats == 60 and score(won) == 1280 and grade(won) == "A"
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
expect play(init(2), "x.gg").skills == [2, 2, 1, 2] and play(init(2), "x.gg").path == "x.gG" and play(init(2), "x.ff").skills == [2, 2, 2, 1] and play(init(2), "x.ff").path == "x.fF"
expect {
    two = play(init(2), "x.....d")
    two.sel == 1 and two.path == "x.....d" and play(two, "a").sel == 0 and play(init(2), "x.a").path == "x.A"
}
expect {
    blocked = play(init(2), "x...b........")
    (lem_at(blocked.lems, 0)).st == st_block and (lem_at(blocked.lems, 1)).at == 42 and !((lem_at(blocked.lems, 1)).right)
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and harder.skills == [2, 2, 2, 2] and play(init(0), "vvv") == init(0) and play(harder, "x.v").difficulty == 3
}
expect update(play(init(0), route_zero), 1, "[reset]") == init(0) and (update(play(init(0), route_zero), 1, "[build]")).phase == "won" and Str.contains((update(play(init(0), route_zero), 1, "[build]")).msg, "run is over") and restore(snapshot(update(play(init(0), route_zero), 1, "[build]"))) == update(play(init(0), route_zero), 1, "[build]")
expect init(93) == init(3) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "....").beats == 0 and play(init(0), "....").path == "WWWW" and play(init(0), "uq").path == "UQ" and !(play(init(0), "uq").started) and restore(snapshot(play(init(0), "uq"))) == play(init(0), "uq")
expect restore("${snapshot(play(init(0), "x."))}z") == init(0)
expect restore("LR1104") == init(0) and restore("LR1002") == init(0) and restore("LR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1379") and Str.contains(records(play(init(0), route_zero)), "\"grade\":\"S\"")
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

# ---- arcade pass: buttons, aliases, refusals, danger, next/rematch ----

## The button row's labels, one per taped key of a route.
press : U8 -> Str
press = |code|
    if code == 120 { "[start]" }
    else if code == 118 { "[level]" }
    else if code == 97 { "[left]" }
    else if code == 100 { "[right]" }
    else if code == 98 { "[block]" }
    else if code == 117 { "[build]" }
    else if code == 103 { "[dig]" }
    else if code == 102 { "[float]" }
    else { "[wait]" }

words : Model, List(Str) -> Model
words = |m, inputs| List.fold(inputs, m, |acc, word| update(acc, 1, word))

# The whole winning route driven by button labels lands on the same
# model as the single keys, tape and messages included.
expect {
    by_buttons = List.fold(Str.to_utf8(route_zero), init(0), |m, code| update(m, 1, press(code)))
    by_buttons == play(init(0), route_zero) and by_buttons.phase == "won" and restore(snapshot(by_buttons)) == by_buttons
}
expect update(init(0), 1, "  START ").path == "x" and update(play(init(0), route_zero), 1, "[rematch]") == init(0) and update(play(init(0), route_zero), 1, "play again") == init(0) and update(init(0), 1, "[level]").difficulty == 3 and (update(init(0), 1, "dance")).path == "?" and Str.contains((update(init(0), 1, "dance")).msg, "Unknown command") and restore(snapshot(update(init(0), 1, "dance"))) == update(init(0), 1, "dance")
expect Str.contains(view(init(0)), "Buttons: [start] [level] [reset]") and Str.contains(view(init(0)), "GOAL: save 7 of 10") and Str.contains(view(init(0)), "DANGER: none yet") and Str.contains(view(play(init(2), "x")), "Buttons: [left] [right] [block] [build] [dig] [float] [wait] [giveup] [reset]") and Str.contains(view(play(init(0), route_zero)), "Buttons: [next] [rematch] [level] [reset]") and Str.contains(view(play(init(0), route_zero)), "Grade S")

# Refusals explain themselves, spend nothing, tape a marker and restore
# exactly: a second Dig on a digger, Build over solid ground, picking
# with one lemming out, Level after the hatch opens, an unknown word.
expect {
    refused = play(init(2), "x.gg")
    Str.contains(refused.msg, "need a walker") and restore(snapshot(refused)) == refused
}
expect {
    flat = play(init(2), "x.u")
    flat.skills == [2, 2, 2, 2] and flat.path == "x.U" and Str.contains(flat.msg, "Build needs") and restore(snapshot(flat)) == flat
}
expect Str.contains(play(init(2), "x.a").msg, "Only one lemming out") and play(init(2), "x.v").path == "x.V" and play(init(2), "x.v").difficulty == 2 and Str.contains(play(init(2), "x.v").msg, "Level locks")
expect {
    unknown = update(play(init(2), "x"), 1, "dance")
    unknown.path == "x?" and Str.contains(unknown.msg, "Unknown command") and restore(snapshot(unknown)) == unknown
}
expect update(play(init(2), "x"), 1, "n").path == "xN" and Str.contains(update(play(init(2), "x"), 1, "n").msg, "Next unlocks")

# Hard on level 3: after the first drowning the margin is gone and the
# view says so while the run is still alive.
expect {
    peril = play(init(2), "vx.............")
    peril.phase == "in_progress" and peril.lost == 1 and margin(peril) == 0 and Str.contains(view(peril), "DANGER: one more loss")
}

# A blocker can be released for free, and a run left with only a
# blocker and the quota met ends instead of dragging to beat 300.
expect {
    blocked = play(init(2), "x...b")
    released = update(blocked, 1, "[block]")
    (lem_at(blocked.lems, 0)).st == st_block and (lem_at(released.lems, 0)).st == st_walk and released.skills == [1, 2, 2, 2] and released.path == "x...bb" and restore(snapshot(released)) == released
}
expect {
    home = { at: 0, right: Bool.True, st: st_saved, fall: 0, float: Bool.False, bricks: 0 }
    stuck = { ..init(0), started: Bool.True, path: "x", lems: List.concat(List.repeat(home, 9), [{ at: 61, right: Bool.True, st: st_block, fall: 0, float: Bool.False, bricks: 0 }]), saved: 9, beats: 50 }
    update(stuck, 1, "[wait]").phase == "won"
}

# Reset keeps the difficulty; a loss by button words, then Rematch
# retries the same seed and settings and the route wins it; Next after
# a loss moves seed only, after a win it also steps the difficulty up.
expect update(play(init(0), "vx...."), 1, "[reset]") == start(0, 3) and (update(play(init(0), "vx...."), 1, "[reset]")).skills == [2, 2, 2, 2]
expect {
    drowned = words(init(2), List.concat(["[start]"], List.repeat("[wait]", 40)))
    retry = update(drowned, 1, "[rematch]")
    drowned.phase == "lost" and drowned.lost == 4 and drowned.beats == 24 and grade(drowned) == "F" and retry == init(2) and play(retry, route_two).phase == "won" and update(drowned, 1, "[next]").seed == 3 and update(drowned, 1, "[next]").difficulty == 2 and update(drowned, 1, "[next]").stage == 0
}
expect {
    easy_win = play(start(2, 1), route_two)
    stepped = update(easy_win, 1, "[next]")
    easy_win.phase == "won" and stepped.seed == 3 and stepped.difficulty == 2 and play(stepped, route_zero).phase == "won" and play(stepped, route_zero).saved == 10
}
expect {
    stepped = update(play(init(0), route_zero), 1, "n")
    stepped.seed == 1 and stepped.difficulty == 3 and stepped.skills == [2, 2, 2, 2] and stepped.path == "" and !(stepped.started)
}

# ---- arcade second pass: grade, stage, finish/giveup, no silent input ----

# Hard is winnable on every level by button labels alone: the quota is
# the challenge, the budget still bridges the level.
expect {
    hard_win = List.fold(Str.to_utf8(route_zero), start(0, 3), |m, code| update(m, 1, press(code)))
    hard_win.phase == "won" and hard_win.saved == 10 and hard_win.skills == [2, 0, 0, 0] and score(hard_win) == 1479 and grade(hard_win) == "S" and restore(snapshot(hard_win)) == hard_win
}
expect {
    hard_two = play(start(2, 3), route_two)
    hard_one = play(start(1, 3), "x...........u...........f.ddu....af..dg...................dddg............")
    hard_two.phase == "won" and hard_two.saved == 10 and score(hard_two) == 1539 and hard_one.phase == "won" and hard_one.saved == 9 and score(hard_one) == 1380 and grade(hard_one) == "A"
}
expect grade({ ..init(0), phase: "lost", saved: 5 }) == "C" and grade({ ..init(0), phase: "lost", saved: 3 }) == "D" and grade({ ..init(0), phase: "lost", saved: 2 }) == "F" and grade({ ..init(0), phase: "won", saved: 7 }) == "B" and grade(init(0)) == "-"

# Winning on Hard steps the stage up: next seed, same Hard quota, a
# 270-beat clock, an additive snapshot suffix, and reset/level keep it.
# The stage run itself is winnable, and winning it steps the stage again.
expect {
    stepped = update(play(start(0, 3), route_zero), 1, "[next]")
    stage_win = play(stepped, "x...........u...........f.ddu....af..dg...................dddg............")
    stepped.seed == 1 and stepped.difficulty == 3 and stepped.stage == 1 and beat_limit(stepped) == 270 and Str.contains(snapshot(stepped), "~1") and restore(snapshot(stepped)) == stepped and update(stepped, 1, "[reset]") == stepped and (update(stepped, 1, "[level]")).stage == 1 and (update(stepped, 1, "[level]")).difficulty == 1 and Str.contains(view(stepped), "Stage 2") and Str.contains(view(stepped), "Beat 0 of 270") and stage_win.phase == "won" and stage_win.saved == 9 and score(stage_win) == 1400 and (update(stage_win, 1, "[next]")).stage == 2 and restore(snapshot(stage_win)) == stage_win
}
# Legacy stage-one snapshots are byte-identical and restore as before;
# forged stage suffixes are refused whole.
expect snapshot(init(0)) == "LR1102" and snapshot(play(init(0), "x.")) == "LR1102x." and restore("LR1102") == init(0) and restore("LR1102x.") == play(init(0), "x.")
expect {
    stepped = update(play(start(0, 3), route_zero), 1, "[next]")
    restore("${base_snapshot(stepped)}~7") == init(0) and restore("${base_snapshot(stepped)}~01") == init(0) and restore("${snapshot(stepped)}~1") == init(0) and restore("${snapshot(stepped)}7") == init(0)
}

# [next] during a run refuses instead of picking a lemming; [wait] is a
# real button; empty and out-of-phase commands refuse out loud in every
# phase and replay exactly.
expect {
    picked = play(init(2), "x.....")
    refused = update(picked, 1, "[next]")
    refused.sel == picked.sel and refused.path == "x.....N" and Str.contains(refused.msg, "Next unlocks") and restore(snapshot(refused)) == refused and update(picked, 1, "next").path == "x.....N"
}
expect words(init(2), ["[start]", "[wait]", "[wait]"]).beats == 2 and (update(init(0), 1, "")).path == ";" and Str.contains((update(init(0), 1, "")).msg, "Empty command") and restore(snapshot(update(init(0), 1, ""))) == update(init(0), 1, "") and (update(play(init(0), "x"), 1, "  ")).path == "x;" and (update(init(0), 1, "[block]")).path == "B" and Str.contains((update(init(0), 1, "[block]")).msg, "hatch is not open") and (update(init(0), 1, "[giveup]")).path == "Q"
expect {
    won = play(init(0), route_zero)
    (update(won, 1, "[giveup]")).phase == "won" and (update(won, 1, "[giveup]")).path == "${won.path}Q" and (update(won, 1, "[wait]")).path == "${won.path}W" and (update(won, 1, "")).path == "${won.path};" and restore(snapshot(update(won, 1, "[wait]"))) == update(won, 1, "[wait]")
}

# [finish] banks the win once the quota is home (and only then);
# [giveup] loses on the spot. Both replay from their tape keys.
expect {
    quota_home = play(init(0), "x.......u....u.........g.....df..ddg..af....................")
    finished = update(quota_home, 1, "[finish]")
    quota_home.saved == 7 and quota_home.phase == "in_progress" and Str.contains(view(quota_home), "[finish]") and finished.phase == "won" and score(finished) == 1091 and grade(finished) == "B" and restore(snapshot(finished)) == finished and (update(play(init(0), "x"), 1, "[finish]")).path == "xE" and Str.contains((update(play(init(0), "x"), 1, "[finish]")).msg, "Finish unlocks")
}
expect {
    given_up = words(init(2), ["[start]", "[wait]", "[wait]", "[giveup]"])
    given_up.phase == "lost" and given_up.saved == 0 and grade(given_up) == "F" and restore(snapshot(given_up)) == given_up
}

# Filling the tape by spamming picks or refusals ends the run by the
# quota already earned, with the time bonus forfeited -- no farming a
# win below quota, no throwing away one already home.
expect {
    quota_home = play(init(0), "x.......u....u.........g.....df..ddg..af....................")
    spammed = words(quota_home, List.repeat("[right]", 940))
    spammed.phase == "won" and Str.count_utf8_bytes(spammed.path) == 1000 and score(spammed) == 840
}
expect {
    spammed = words(init(2), List.concat(["[start]", "[wait]"], List.repeat("[right]", 998)))
    spammed.phase == "lost" and spammed.saved == 0 and spammed.beats == 1 and grade(spammed) == "F" and restore(snapshot(spammed)) == spammed
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started_m = update(init(0), 1, "start")
    paused = update(started_m, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":250,\"now\":250}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":250,\"now\":500}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.beats == paused.beats
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).beats == paused.beats
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.beats == resumed.beats + 1
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:250 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:250\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
