import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Bomber Arena: a bomb-maze duel against a computer rival.
#
# The arena is 11 by 9 cells. The border and every cell with an even row and
# an even column are solid walls (#). The other cells start as floor (.) or
# soft blocks (+), drawn from a Park-Miller stream seeded by the run, except
# the three cells at each starting corner. Each soft block also hides what it
# drops when it breaks: an extra bomb (b), an extra cell of reach (r) or
# nothing. So the whole arena is a pure function of the seed.
#
# Time moves in beats. W, A, S and D choose a step and X a bomb for the next
# beat; the last key before a beat counts. On each beat both sides act at
# once: bombs are dropped first, then both step, and neither steps into the
# cell the other stood on or the cell the other is stepping into. A bomb
# bursts on the third beat after the one it was dropped on, in a cross of its
# reach: each arm stops at a wall and at the first soft block, which it
# breaks. A burst sets off every other bomb it reaches on the same beat, and
# catches anyone standing in it. Catch the rival and stay clear yourself.
#
# The rival acts on every beat on Hard, two beats in three on Normal and every
# other beat on Easy. It runs from any blast line it stands in, drops a bomb
# when you are in its line or it is next to a soft block, but only with a
# safe cell close enough to reach in time, and otherwise walks towards you,
# or towards the nearest soft block when no path reaches you. The duel
# escalates as it drags: from beat 100 the rival surges one cadence step
# faster, and from beat 200 another, whatever the level.
#
# Every input is answered. Accepted steps, bombs and waits queue for the next
# beat; anything rejected (unknown or extra words, a blocked step, a bomb
# over the cap, acting while paused or after the duel) sets only an ERROR
# notice: no beat, intent, score, phase or snapshot change, so junk can
# neither act nor fill the tape. (Legacy tapes carrying one-byte notice
# codes still replay byte-identically.) Hints cost points, are capped, and
# their debt survives reset, quit, Next, level changes and restore as
# carried `k` tape markers; there is no undo. Quit forfeits. Winning
# escalates the next arena a level, losing (or quitting, or abandoning a
# started duel with Reset) eases it, so a replay is never identical for
# free. Commands are case-insensitive, accept bracketed button labels and
# aliases, and are canonicalised before they reach the tape; the Buttons
# row prints the exact lowercase command tokens.
Bomb : { at : U64, fuse : U64, reach : U64, owner : U64 }

Actor : { at : U64, alive : Bool, cap : U64, reach : U64 }

Model : {
    seed : U64, difficulty : U64, cells : List(U8), drops : List(U8),
    bombs : List(Bomb), p : Actor, r : Actor, intent : Str, beats : U64,
    fire : List(Bool), cleared : U64, phase : Str, path : Str, err : Str,
    wave : U64, banked : U64, endless : Bool,
    refused_caps : List(Str),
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
cols = 11

rows : U64
rows = 9

cell_count : U64
cell_count = 99

wall_c : U8
wall_c = 35

soft_c : U8
soft_c = 43

floor_c : U8
floor_c = 46

bomb_up : U8
bomb_up = 98

reach_up : U8
reach_up = 114

## A bomb bursts when its fuse runs down on the third beat after it lands.
fuse_beats : U64
fuse_beats = 4

max_beats : U64
max_beats = 300

max_path : U64
max_path = 1000

seed_count : U64
seed_count = 90

player_start : U64
player_start = 12

rival_start : U64
rival_start = 86

is_wall : U64 -> Bool
is_wall = |i| {
    row = i / cols
    col = i % cols
    row == 0 or row == rows - 1 or col == 0 or col == cols - 1 or (row % 2 == 0 and col % 2 == 0)
}

## Each side starts in a corner with the two cells beside it open.
is_clear : U64 -> Bool
is_clear = |i| i == player_start or i == player_start + 1 or i == player_start + cols or i == rival_start or i == rival_start - 1 or i == rival_start - cols

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    built = List.fold(RocList.indices(cell_count), { rng: s + 1, cells: [], drops: [] }, |acc, i| {
        if is_wall(i) {
            { ..acc, cells: List.append(acc.cells, wall_c), drops: List.append(acc.drops, floor_c) }
        } else if is_clear(i) {
            { ..acc, cells: List.append(acc.cells, floor_c), drops: List.append(acc.drops, floor_c) }
        } else {
            k = Rng.park_miller_sample(acc.rng, 10)
            if k.index < 6 {
                j = Rng.park_miller_sample(k.rng, 10)
                hidden = if j.index < 2 { bomb_up } else if j.index < 4 { reach_up } else { floor_c }
                { rng: j.rng, cells: List.append(acc.cells, soft_c), drops: List.append(acc.drops, hidden) }
            } else {
                { rng: k.rng, cells: List.append(acc.cells, floor_c), drops: List.append(acc.drops, floor_c) }
            }
        }
    })
    {
        seed: s, difficulty, cells: built.cells, drops: built.drops, bombs: [],
        p: { at: player_start, alive: Bool.True, cap: 1, reach: 2 },
        r: { at: rival_start, alive: Bool.True, cap: 1, reach: 2 },
        intent: "", beats: 0, fire: List.repeat(Bool.False, cell_count), cleared: 0,
        phase: "in_progress", path: "", err: "",
        wave: 1, banked: 0, endless: Bool.False,
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the arena -----------------------------------------------------------------

kind_at : List(U8), U64 -> U8
kind_at = |cells, i| List.get(cells, i) ?? wall_c

flag_at : List(Bool), U64 -> Bool
flag_at = |flags, i| List.get(flags, i) ?? Bool.False

## The cell one step away: 0 up, 1 left, 2 down, 3 right. Only ever taken
## from inside the border.
step : U64, U64 -> U64
step = |at, dir| if dir == 0 { at - cols } else if dir == 1 { at - 1 } else if dir == 2 { at + cols } else { at + 1 }

neighbours : U64 -> List(U64)
neighbours = |at| List.map([0, 1, 2, 3], |dir| step(at, dir))

## The cells a burst at `at` reaches: the cell itself, then each arm in turn,
## up, left, down and right.
blast : List(U8), U64, U64 -> List(U64)
blast = |cells, at, reach| List.fold([0, 1, 2, 3], [at], |out, dir| {
    ray = List.fold(RocList.indices(reach), { pos: at, open: Bool.True, hit: [] }, |acc, _k| {
        if !acc.open {
            acc
        } else {
            ahead = step(acc.pos, dir)
            kind = kind_at(cells, ahead)
            if kind == wall_c {
                { ..acc, open: Bool.False }
            } else if kind == soft_c {
                { pos: ahead, open: Bool.False, hit: List.append(acc.hit, ahead) }
            } else {
                { pos: ahead, open: Bool.True, hit: List.append(acc.hit, ahead) }
            }
        }
    })
    List.concat(out, ray.hit)
})

mark : List(Bool), List(U64) -> List(Bool)
mark = |flags, hit| List.map_with_index(flags, |f, i| f or List.any(hit, |h| h == i))

no_flags : List(Bool)
no_flags = List.repeat(Bool.False, cell_count)

## Every cell some bomb would reach if it burst now.
danger : List(U8), List(Bomb) -> List(Bool)
danger = |cells, bombs| List.fold(bombs, no_flags, |f, b| mark(f, blast(cells, b.at, b.reach)))

bomb_at : List(Bomb), U64 -> Bool
bomb_at = |bombs, i| List.any(bombs, |b| b.at == i)

active : List(Bomb), U64 -> U64
active = |bombs, owner| List.len(List.keep_if(bombs, |b| b.owner == owner))

## ---- the rival -----------------------------------------------------------------

Seek : { at : U64, first : U64 }

## Breadth-first from `from`, neighbours in the order up, left, down, right:
## the first step towards the nearest goal, and how many steps it is.
search : U64, (U64 -> Bool), (U64 -> Bool) -> Try({ first : U64, depth : U64 }, [Missing])
search = |from, can_enter, goal| explore([{ at: from, first: from }], List.map_with_index(no_flags, |_f, i| i == from), 0, can_enter, goal)

explore : List(Seek), List(Bool), U64, (U64 -> Bool), (U64 -> Bool) -> Try({ first : U64, depth : U64 }, [Missing])
explore = |frontier, seen, depth, can_enter, goal| {
    if List.is_empty(frontier) {
        Err(Missing)
    } else {
        match List.first(List.keep_if(frontier, |s| goal(s.at))) {
            Ok(hit) => Ok({ first: hit.first, depth })
            Err(_) => {
                grown = List.fold(frontier, { known: seen, next: [] }, |acc, s| List.fold(neighbours(s.at), acc, |inner, nb| {
                    if flag_at(inner.known, nb) or !(can_enter(nb)) {
                        inner
                    } else {
                        lead = if depth == 0 { nb } else { s.first }
                        { known: List.map_with_index(inner.known, |f, i| f or i == nb), next: List.append(inner.next, { at: nb, first: lead }) }
                    }
                }))
                explore(grown.next, grown.known, depth + 1, can_enter, goal)
            }
        }
    }
}

acts : U64, U64 -> Bool
acts = |difficulty, beat| if difficulty == 3 { Bool.True } else if difficulty == 2 { beat % 3 != 0 } else { beat % 2 == 0 }

## Escalation: a long duel speeds the rival up one cadence step at beat 100
## and another at beat 200, on top of the chosen level.
surge : U64 -> U64
surge = |beat| if beat >= 200 { 2 } else if beat >= 100 { 1 } else { 0 }

effective : Model, U64 -> U64
effective = |m, beat| if m.difficulty + surge(beat) >= 3 { 3 } else { m.difficulty + surge(beat) }

acts_on : Model, U64 -> Bool
acts_on = |m, beat| acts(effective(m, beat), beat)

## Steps the rival is sure to get before its own bomb bursts.
budget : U64 -> U64
budget = |difficulty| if difficulty == 3 { 3 } else if difficulty == 2 { 2 } else { 1 }

toward : U64, U64 -> Str
toward = |at, first| if first == at - cols { "w" } else if first + 1 == at { "a" } else if first == at + cols { "s" } else if first == at + 1 { "d" } else { "" }

ai : Model -> Str
ai = |m| {
    here = m.r.at
    zone = danger(m.cells, m.bombs)
    passable = |c| {
        k = kind_at(m.cells, c)
        k != wall_c and k != soft_c and !(bomb_at(m.bombs, c)) and c != m.p.at
    }
    if flag_at(zone, here) {
        match search(here, passable, |c| !(flag_at(zone, c))) {
            Ok(way) => toward(here, way.first)
            Err(_) => ""
        }
    } else {
        mine = blast(m.cells, here, m.r.reach)
        can_bomb = active(m.bombs, 2) < m.r.cap and !(bomb_at(m.bombs, here))
        zone_if = mark(zone, mine)
        escape = match search(here, |c| passable(c) and c != here, |c| !(flag_at(zone_if, c))) {
            Ok(way) => way.depth <= budget(effective(m, m.beats + 1))
            Err(_) => Bool.False
        }
        safe = |c| passable(c) and !(flag_at(zone, c))
        near_soft = |c| List.any(neighbours(c), |n| kind_at(m.cells, n) == soft_c)
        beside_player = neighbours(m.p.at)
        if can_bomb and List.any(mine, |c| c == m.p.at) and escape {
            "x"
        } else {
            match search(here, safe, |c| List.any(beside_player, |n| n == c)) {
                Ok(way) => if way.depth > 0 { toward(here, way.first) } else { "" }
                Err(_) => {
                    if can_bomb and near_soft(here) and escape {
                        "x"
                    } else {
                        match search(here, safe, near_soft) {
                            Ok(way) => if way.depth > 0 { toward(here, way.first) } else { "" }
                            Err(_) => ""
                        }
                    }
                }
            }
        }
    }
}

## ---- a beat --------------------------------------------------------------------

place : List(Bomb), Actor, Str, U64 -> List(Bomb)
place = |bombs, a, want, owner| {
    if want == "x" and active(bombs, owner) < a.cap and !(bomb_at(bombs, a.at)) {
        List.append(bombs, { at: a.at, fuse: fuse_beats, reach: a.reach, owner })
    } else {
        bombs
    }
}

direction : Str -> U64
direction = |want| if want == "w" { 0 } else if want == "a" { 1 } else if want == "s" { 2 } else if want == "d" { 3 } else { 4 }

target : List(U8), List(Bomb), Actor, Str -> U64
target = |cells, bombs, a, want| {
    dir = direction(want)
    if dir == 4 {
        a.at
    } else {
        ahead = step(a.at, dir)
        k = kind_at(cells, ahead)
        if k == wall_c or k == soft_c or bomb_at(bombs, ahead) { a.at } else { ahead }
    }
}

set_cell : List(U8), U64, U8 -> List(U8)
set_cell = |cells, at, value| List.map_with_index(cells, |k, i| if i == at { value } else { k })

Pickup : { actor : Actor, cells : List(U8) }
pick : Actor, List(U8) -> Pickup
pick = |a, cells| {
    k = kind_at(cells, a.at)
    if k == bomb_up {
        { actor: { ..a, cap: if a.cap >= 5 { 5 } else { a.cap + 1 } }, cells: set_cell(cells, a.at, floor_c) }
    } else if k == reach_up {
        { actor: { ..a, reach: if a.reach >= 6 { 6 } else { a.reach + 1 } }, cells: set_cell(cells, a.at, floor_c) }
    } else {
        { actor: a, cells }
    }
}

## The cells that the bursting bombs reach.
burning : List(U8), List(Bomb), List(Bool) -> List(Bool)
burning = |cells, bombs, boom| List.fold(List.map_with_index(bombs, |b, i| { b, lit: flag_at(boom, i) }), no_flags, |f, e| if e.lit { mark(f, blast(cells, e.b.at, e.b.reach)) } else { f })

## Bombs that a burst reaches burst on the same beat.
chain : List(U8), List(Bomb), List(Bool) -> List(Bool)
chain = |cells, bombs, boom| {
    lit = burning(cells, bombs, boom)
    grown = List.map_with_index(bombs, |b, i| flag_at(boom, i) or flag_at(lit, b.at))
    if grown == boom { boom } else { chain(cells, bombs, grown) }
}

tick : Model -> Model
tick = |m| {
    beat = m.beats + 1
    rival_wants = if acts_on(m, beat) { ai(m) } else { "" }
    placed = place(place(m.bombs, m.p, m.intent, 1), m.r, rival_wants, 2)
    pt0 = target(m.cells, placed, m.p, m.intent)
    rt0 = target(m.cells, placed, m.r, rival_wants)
    clash = pt0 != m.p.at and rt0 != m.r.at and pt0 == rt0
    pt1 = if clash { m.p.at } else { pt0 }
    rt1 = if clash { m.r.at } else { rt0 }
    pt = if pt1 == m.r.at { m.p.at } else { pt1 }
    rt = if rt1 == m.p.at { m.r.at } else { rt1 }
    got_p = pick({ ..m.p, at: pt }, m.cells)
    got_r = pick({ ..m.r, at: rt }, got_p.cells)
    cells = got_r.cells
    ticked = List.map(placed, |b| { ..b, fuse: b.fuse - 1 })
    boom = chain(cells, ticked, List.map(ticked, |b| b.fuse == 0))
    lit = burning(cells, ticked, boom)
    broke = List.len(List.keep_if(RocList.indices(cell_count), |i| flag_at(lit, i) and kind_at(cells, i) == soft_c))
    after = List.map_with_index(cells, |k, i| {
        if !(flag_at(lit, i)) {
            k
        } else if k == soft_c {
            List.get(m.drops, i) ?? floor_c
        } else if k == bomb_up or k == reach_up {
            floor_c
        } else {
            k
        }
    })
    kept = List.map(List.keep_if(List.map_with_index(ticked, |b, i| { b, gone: flag_at(boom, i) }), |e| !(e.gone)), |e| e.b)
    p = { ..got_p.actor, alive: got_p.actor.alive and !(flag_at(lit, pt)) }
    r = { ..got_r.actor, alive: got_r.actor.alive and !(flag_at(lit, rt)) }
    phase = if !(p.alive) { "lost" } else if !(r.alive) { "won" } else if beat >= max_beats { "lost" } else { "in_progress" }
    if phase == "won" and m.endless {
        round_pts = (m.cleared + broke) * 10 + 250 * m.difficulty + (max_beats - beat)
        next_w = m.wave + 1
        next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
        fresh = start(m.seed + m.wave * 17, next_diff)
        rival_cap = 1 + (if next_w > 3 { 3 } else { next_w - 1 })
        rival_reach = 2 + (if next_w > 4 { 3 } else { next_w - 1 })
        {
            ..fresh,
            seed: m.seed,
            difficulty: m.difficulty,
            p: { ..fresh.p, cap: p.cap, reach: p.reach },
            r: { ..fresh.r, cap: rival_cap, reach: rival_reach },
            wave: next_w,
            banked: m.banked + round_pts,
            endless: Bool.True,
            path: "${m.path}.",
        }
    } else {
        { ..m, cells: after, bombs: kept, p: p, r: r, intent: "", beats: beat, fire: lit, cleared: m.cleared + broke, phase: phase, path: "${m.path}.", err: "" }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)


## ---- input -------------------------------------------------------------------
##
## Buttons, keyboard and the text box all drive the same commands. Input is
## canonicalised before it reaches the tape: case is folded, surrounding
## brackets and spaces are stripped, and aliases (arrows, direction words,
## space for bomb, and so on) map onto one canonical command, so every
## spelling records identically and legacy snapshots restore byte-identically.
## Pause is tape parity: an odd count of p in the path means paused
## (snapshot-safe, no field). A rejected input appends a one-byte notice code
## (! ? # $ % & * + = ~ @) to the tape — replacing a trailing code, so
## spamming rejections cannot fill the tape — and the view turns a trailing
## code into the reason. Notice codes grant nothing and replay as themselves.

hint_cost : U64
hint_cost = 30

hint_cap : U64
hint_cap = 3

is_notice_byte : U8 -> Bool
is_notice_byte = |b| b == 33 or b == 63 or b == 35 or b == 36 or b == 37 or b == 38 or b == 42 or b == 43 or b == 61 or b == 126 or b == 64

slice_bytes : List(U8), U64, U64 -> List(U8)
slice_bytes = |bytes, lo, hi| List.map(List.keep_if(List.map_with_index(bytes, |b, i| { b, i }), |e| e.i >= lo and e.i < hi), |e| e.b)

## Lowercase, and collapse space/tab runs to single spaces with none at the
## ends, so "  Drop   Bomb " and "drop bomb" are the same command.
lower_trim : List(U8) -> List(U8)
lower_trim = |bytes| {
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    folded = List.fold(lowered, { out: [], gap: Bool.True }, |acc, b| {
        if b == 32 or b == 9 {
            if acc.gap { acc } else { { out: List.append(acc.out, 32), gap: Bool.True } }
        } else {
            { out: List.append(acc.out, b), gap: Bool.False }
        }
    })
    if List.len(folded.out) > 0 and (List.get(folded.out, List.len(folded.out) - 1) ?? 0) == 32 {
        slice_bytes(folded.out, 0, List.len(folded.out) - 1)
    } else {
        folded.out
    }
}

strip_brackets : Str -> Str
strip_brackets = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n >= 2 and (List.get(bytes, 0) ?? 0) == 91 and (List.get(bytes, n - 1) ?? 0) == 93 {
        strip_brackets(RocText.text_of(slice_bytes(bytes, 1, n - 1)))
    } else {
        s
    }
}

normalize : Str -> Str
normalize = |raw| RocText.text_of(lower_trim(Str.to_utf8(strip_brackets(RocText.text_of(lower_trim(Str.to_utf8(raw)))))))

## One canonical command per spelling. Anything unrecognised is a notice
## code: ? for extra words (so "reset junk" can never wipe a run), ! for an
## unknown command, ~ for undo (there is none), @ for help.
canon : Str -> Str
canon = |raw| {
    if raw == " " { "x" }
    else if raw == "\u(1b)[A" { "w" }
    else if raw == "\u(1b)[D" { "a" }
    else if raw == "\u(1b)[B" { "s" }
    else if raw == "\u(1b)[C" { "d" }
    else {
        s = normalize(raw)
        if s == "w" or s == "up" or s == "north" or s == "^" { "w" }
        else if s == "a" or s == "left" or s == "west" or s == "<" { "a" }
        else if s == "s" or s == "down" or s == "south" { "s" }
        else if s == "d" or s == "right" or s == "east" or s == ">" { "d" }
        else if s == "x" or s == "bomb" or s == "drop" or s == "drop bomb" or s == "bomb x" or s == "space" { "x" }
        else if s == "p" or s == "pause" or s == "pause p" { "pause" }
        else if s == "resume" { "resume" }
        else if s == "v" or s == "level" or s == "difficulty" { "level" }
        else if s == "h" or s == "hint" { "hint" }
        else if s == "z" or s == "wait" or s == "stay" or s == "hold" { "wait" }
        else if s == "tick" or s == "." or s == "beat" { "tick" }
        else if s == "reset" or s == "restart" { "reset" }
        else if s == "next" { "next" }
        else if s == "e" or s == "endless" { "endless" }
        else if s == "q" or s == "quit" or s == "forfeit" or s == "surrender" or s == "give up" { "quit" }
        else if s == "undo" { "~" }
        else if s == "help" or s == "commands" { "@" }
        else if Str.count_utf8_bytes(s) == 1 and is_notice_byte(List.get(Str.to_utf8(s), 0) ?? 0) { s }
        else if Str.contains(s, " ") { "?" }
        else { "!" }
    }
}

paused : Model -> Bool
paused = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 112)) % 2 == 1

## The duel (and its beat clock) starts at the first queued step, bomb or
## wait — not at a rejected input, a hint request or a level change.
started : Model -> Bool
started = |m| List.any(Str.to_utf8(m.path), |b| b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 122 or b == 46)

## Hints taken this duel (`h`) plus hint/abandon debt carried over from
## earlier duels (`k` prefix markers): both charge points and both count
## against the cap, so resetting cannot farm fresh hints or shed debt.
hints_used : Model -> U64
hints_used = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 104 or b == 107))

hints_left : Model -> U64
hints_left = |m| if hints_used(m) >= hint_cap { 0 } else { hint_cap - hints_used(m) }

## The debt a fresh arena inherits from this one, as tape prefix markers.
carried_path : Model -> Str
carried_path = |m| Str.join_with(List.repeat("k", hints_used(m)), "")

harder : U64 -> U64
harder = |difficulty| if difficulty >= 3 { 3 } else { difficulty + 1 }

easier : U64 -> U64
easier = |difficulty| if difficulty <= 1 { 1 } else { difficulty - 1 }

## A fresh arena at the given seed/level, inheriting this duel's debt.
fresh_like : Model, U64, U64, Str -> Model
fresh_like = |m, seed, difficulty, extra| { ..start(seed, difficulty), path: "${carried_path(m)}${extra}" }

last_byte : Str -> U8
last_byte = |s| {
    bytes = Str.to_utf8(s)
    if List.is_empty(bytes) { 0 } else { List.get(bytes, List.len(bytes) - 1) ?? 0 }
}

## The last tape byte that is not a rejection notice.
meaningful_last : Model -> U8
meaningful_last = |m| {
    bytes = Str.to_utf8(m.path)
    n = List.len(bytes)
    if n >= 2 and is_notice_byte(last_byte(m.path)) {
        List.get(bytes, n - 2) ?? 0
    } else {
        last_byte(m.path)
    }
}

drop_last_path : Str -> Str
drop_last_path = |s| {
    bytes = Str.to_utf8(s)
    if List.is_empty(bytes) { "" } else { RocText.text_of(slice_bytes(bytes, 0, List.len(bytes) - 1)) }
}

## A live rejection changes nothing but the ERROR notice: beats, intent,
## score, phase and snapshot are all untouched, so junk is zero-change
## and spamming it cannot fill the tape or end the run.
reject : Model, Str -> Model
reject = |m, code| { ..m, err: code }

## Legacy tapes recorded rejections as one-byte notice codes on the tape;
## replaying those bytes still appends/replaces exactly as before, so old
## snapshots restore byte-identically. Live input never writes them.
legacy_notice : Model, Str -> Model
legacy_notice = |m, code| {
    if is_notice_byte(last_byte(m.path)) {
        { ..m, path: "${drop_last_path(m.path)}${code}", err: "" }
    } else if Str.count_utf8_bytes(m.path) < max_path {
        { ..m, path: "${m.path}${code}", err: "" }
    } else {
        m
    }
}

## A queued step into a wall, a soft block, a bomb or the rival could never
## move on the beat, so it is rejected now, with a reason, instead of
## silently wasting the beat. Wait is the honest way to stand still.
move_blocked : Model, Str -> Bool
move_blocked = |m, key| {
    ahead = step(m.p.at, direction(key))
    k = kind_at(m.cells, ahead)
    k == wall_c or k == soft_c or bomb_at(m.bombs, ahead) or ahead == m.r.at
}

bomb_ready : Model -> Bool
bomb_ready = |m| active(m.bombs, 1) < m.p.cap and !(bomb_at(m.bombs, m.p.at))

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = if RocCap.is_beat(raw) { "tick" } else { canon(raw) }
    if key == "reset" {
        if m.phase == "won" { fresh_like(m, m.seed, harder(m.difficulty), "") }
        else if m.phase == "lost" { fresh_like(m, m.seed, easier(m.difficulty), "") }
        else if started(m) { fresh_like(m, m.seed, easier(m.difficulty), "k") }
        else { fresh_like(m, m.seed, m.difficulty, "") }
    } else if key == "next" {
        if m.phase == "won" { fresh_like(m, m.seed + 1, harder(m.difficulty), "") }
        else if m.phase == "lost" { fresh_like(m, m.seed + 1, easier(m.difficulty), "") }
        else { reject(m, "*") }
    } else if key == "endless" {
        if m.phase == "won" {
            round_pts = m.cleared * 10 + 250 * m.difficulty + (max_beats - m.beats)
            next_w = m.wave + 1
            next_diff = harder(m.difficulty)
            fresh = start(m.seed + m.wave * 17, next_diff)
            rival_cap = 1 + (if next_w > 3 { 3 } else { next_w - 1 })
            rival_reach = 2 + (if next_w > 4 { 3 } else { next_w - 1 })
            capped({
                ..fresh,
                seed: m.seed,
                difficulty: m.difficulty,
                p: { ..fresh.p, cap: m.p.cap, reach: m.p.reach },
                r: { ..fresh.r, cap: rival_cap, reach: rival_reach },
                wave: next_w,
                banked: m.banked + round_pts,
                endless: Bool.True,
                path: "${m.path}e",
            })
        } else {
            capped({ ..m, endless: !m.endless, path: "${m.path}e", err: "" })
        }
    } else if key == "quit" {
        if m.phase != "in_progress" { reject(m, "&") }
        else if !(started(m)) { reject(m, "*") }
        else { capped({ ..m, phase: "lost", intent: "", path: "${m.path}q", err: "" }) }
    } else if m.phase != "in_progress" { reject(m, "&") }
    else if key == "resume" {
        if paused(m) { capped({ ..m, path: "${m.path}p", err: "" }) } else { reject(m, "*") }
    } else if key == "pause" {
        if !(started(m)) { reject(m, "*") } else { capped({ ..m, path: "${m.path}p", err: "" }) }
    } else if paused(m) { reject(m, "%") }
    else if key == "tick" {
        if !(started(m)) { reject(m, "*") } else { capped(tick(m)) }
    } else if key == "level" {
        if started(m) { reject(m, "+") } else { fresh_like(m, m.seed, 1 + m.difficulty % 3, "") }
    } else if key == "hint" {
        if !(started(m)) { reject(m, "*") }
        else if hints_used(m) >= hint_cap { reject(m, "=") }
        else { capped({ ..m, path: "${m.path}h", err: "" }) }
    } else if key == "wait" { capped({ ..m, intent: "", path: "${m.path}z", err: "" }) }
    else if key == "x" {
        if bomb_ready(m) { capped({ ..m, intent: "x", path: "${m.path}x", err: "" }) } else { reject(m, "$") }
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        if move_blocked(m, key) { reject(m, "#") } else { capped({ ..m, intent: key, path: "${m.path}${key}", err: "" }) }
    } else { reject(m, key) }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

wave_beat_ms : U64 -> U64
wave_beat_ms = |wave| {
    drop = if wave <= 1 { 0 } else { (wave - 1) * 20 }
    if drop >= 140 { 110 } else { 250 - drop }
}

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !(paused(m)), wave_beat_ms(m.wave))

## Broken blocks score, catching the rival scores a level-scaled bonus
## (Easy pays half of Normal, Hard half as much again, so easing down
## cannot farm a grade) plus a time bonus, and every hint — including
## debt carried over a reset, quit or Next — is charged against the
## total, as debt if taken before it is earned.
points : Model -> U64
points = |m| {
    base = m.banked + (if m.phase == "won" { m.cleared * 10 + 250 * m.difficulty + (max_beats - m.beats) } else { m.cleared * 10 })
    debt = hints_used(m) * hint_cost
    if base >= debt { base - debt } else { 0 }
}

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

square : Model, U64 -> List(U8)
square = |m, i| {
    if i == m.p.at {
        if m.p.alive { [80] } else { [88] }
    } else if i == m.r.at {
        if m.r.alive { [82] } else { [88] }
    } else if flag_at(m.fire, i) {
        [42]
    } else if bomb_at(m.bombs, i) {
        [111]
    } else {
        [kind_at(m.cells, i)]
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.join(List.map(RocList.indices(cols), |col| square(m, row * cols + col))))), "\n")

grade : Model -> Str
grade = |m|
    if m.phase == "won" {
        if points(m) >= 800 { "S" } else if points(m) >= 650 { "A" } else if points(m) >= 500 { "B" } else { "C" }
    } else if m.cleared >= 12 { "C" }
    else if m.cleared >= 6 { "D" }
    else { "F" }

## Beats until the soonest blast that covers the player, or 0 if none does.
danger_fuse : Model -> U64
danger_fuse = |m| List.fold(m.bombs, 0, |best, b| {
    if List.contains(blast(m.cells, b.at, b.reach), m.p.at) and (best == 0 or b.fuse < best) { b.fuse } else { best }
})

dir_word : Str -> Str
dir_word = |key| if key == "w" { "W" } else if key == "a" { "A" } else if key == "s" { "S" } else if key == "d" { "D" } else if key == "x" { "Bomb" } else { key }

## A paid hint, worked out only from what the board already shows (never the
## hidden drops): run out of a blast line, bomb a rival or block in reach
## when an escape exists, or head for the rival or the nearest soft block.
hint_text : Model -> Str
hint_text = |m| {
    zone = danger(m.cells, m.bombs)
    passable = |c| {
        k = kind_at(m.cells, c)
        k != wall_c and k != soft_c and !(bomb_at(m.bombs, c)) and c != m.r.at
    }
    safe = |c| passable(c) and !(flag_at(zone, c))
    mine = blast(m.cells, m.p.at, m.p.reach)
    zone_if = mark(zone, mine)
    can_escape = match search(m.p.at, |c| passable(c) and c != m.p.at, |c| !(flag_at(zone_if, c))) {
        Ok(way) => way.depth <= 3
        Err(_) => Bool.False
    }
    near_soft = |c| List.any(neighbours(c), |n| kind_at(m.cells, n) == soft_c)
    if flag_at(zone, m.p.at) {
        match search(m.p.at, passable, |c| !(flag_at(zone, c))) {
            Ok(way) => if way.depth == 0 { "you are clear after all — press on" } else { "run ${dir_word(toward(m.p.at, way.first))} — out of the blast line, now" }
            Err(_) => "no safe cell in reach — Wait and hope a block shields you"
        }
    } else if bomb_ready(m) and can_escape and List.any(mine, |c| c == m.r.at) {
        "drop Bomb here — the rival is in your blast line — then run clear"
    } else if bomb_ready(m) and can_escape and near_soft(m.p.at) {
        "drop Bomb here to break a + block, then run clear"
    } else {
        match search(m.p.at, safe, |c| List.any(neighbours(m.r.at), |n| n == c) or near_soft(c)) {
            Ok(way) => if way.depth == 0 { "you are in position — Bomb if ready, else Wait" } else { "head ${dir_word(toward(m.p.at, way.first))} towards the rival or a + block" }
            Err(_) => "Wait a beat for a blast to clear a path"
        }
    }
}

queued_label : Model -> Str
queued_label = |m|
    if m.intent != "" { dir_word(m.intent) }
    else if meaningful_last(m) == 122 { "Wait" }
    else { "none" }

## State-aware buttons: only commands that would do something right now,
## printed as the exact lowercase command tokens the text box, the
## default-controls deck and the Quake terminal accept verbatim.
buttons : Model -> Str
buttons = |m| {
    if m.phase != "in_progress" {
        "Buttons: [next] [reset]"
    } else if paused(m) {
        if started(m) { "Buttons: [resume] [quit] [reset]" } else { "Buttons: [resume] [reset]" }
    } else {
        dirs = List.map(List.keep_if(["w", "a", "s", "d"], |k| !(move_blocked(m, k))), |k| "[${k}]")
        extra = List.keep_if(["[bomb]", "[wait]", "[hint]", "[pause]", "[quit]", "[level]", "[reset]"], |label|
            if label == "[bomb]" { bomb_ready(m) }
            else if label == "[wait]" { !(m.intent == "" and meaningful_last(m) == 122) }
            else if label == "[hint]" { started(m) and hints_left(m) > 0 }
            else if label == "[pause]" { started(m) }
            else if label == "[quit]" { started(m) }
            else if label == "[level]" { !(started(m)) }
            else if label == "[reset]" { started(m) }
            else { Bool.True })
        "Buttons: ${Str.join_with(List.concat(dirs, extra), " ")}"
    }
}

rejection_text : Model, U8 -> Str
rejection_text = |m, code|
    if code == 33 { "Not a command — w/a/s/d step, bomb, wait, hint, pause, quit, reset." }
    else if code == 63 { "Extra words — send one command at a time; that did nothing." }
    else if code == 35 { "Blocked — wall, + block, bomb or rival there. Queue another step or wait." }
    else if code == 36 { "No bomb to drop — cap reached or one is already at your feet." }
    else if code == 37 { "Paused — resume first; that did nothing (quit still forfeits)." }
    else if code == 38 { "Duel over — next for a fresh arena, reset to retry this seed." }
    else if code == 42 {
        if !(started(m)) { "Not yet — queue a step, bomb or wait to start (level is still open)." }
        else { "Not available right now — next opens once the duel ends, quit forfeits a started duel." }
    }
    else if code == 43 { "Level is locked once the duel starts — reset (abandoning eases and adds debt), then level." }
    else if code == 61 { "No hints left (3 max including carried debt, 30 pts each; debt survives reset/quit/next)." }
    else if code == 126 { "No undo in the arena — reset restarts the seed (abandoning eases and adds debt), quit forfeits." }
    else { "Commands: w a s d/arrows, bomb, wait, hint (-30, max 3 incl. carried debt), pause/resume, quit (forfeit), level before start, reset, next after the duel." }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.err != "" {
        code = List.get(Str.to_utf8(m.err), 0) ?? 33
        if code == 64 { rejection_text(m, code) } else { "ERROR: ${rejection_text(m, code)}" }
    }
    else if is_notice_byte(last_byte(m.path)) { "ERROR: ${rejection_text(m, last_byte(m.path))}" }
    else if m.phase == "won" { "The rival is caught in the blast! Grade ${grade(m)}. next for a harder arena, reset to replay this seed a level up." }
    else if m.phase == "lost" and meaningful_last(m) == 113 { "Forfeited. Grade ${grade(m)}. reset to retry a level down, next for a fresh easier arena." }
    else if m.phase == "lost" and !(m.p.alive) { "Caught in a blast. Grade ${grade(m)}. reset to retry a level down, next for a fresh easier arena." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Grade ${grade(m)}. reset to retry a level down, next for a fresh easier arena." }
    else if m.phase == "lost" { "Time is up. Grade ${grade(m)}. reset to retry a level down, next for a fresh easier arena." }
    else if paused(m) { "PAUSED. resume when ready, or quit to forfeit." }
    else if danger_fuse(m) == 1 { "DANGER: you are in a blast line bursting next beat — move!" }
    else if danger_fuse(m) > 1 { "DANGER: you are in a blast line bursting in ${danger_fuse(m).to_str()} beats — move out of the line!" }
    else if !(started(m)) { "Queue a step, bomb or wait to start the beat; level picks Easy/Normal/Hard first." }
    else if List.any(m.bombs, |b| List.contains(blast(m.cells, b.at, b.reach), m.r.at)) { "The rival is in a blast line — stay clear and let it burst!" }
    else if m.beats >= 250 { "Time is running out — force the duel before beat ${max_beats.to_str()}." }
    else { "Bombs burst three beats later in a cross. Break + blocks for b (extra bomb) and r (extra reach)." }

## Always-on danger line: your soonest covering blast, else the rival's
## exposure, else clear — with the surge clock that speeds the rival up.
danger_line : Model -> Str
danger_line = |m|
    if m.phase != "in_progress" { "DANGER: none — the duel is over." }
    else if danger_fuse(m) == 1 { "DANGER: a blast covering you bursts next beat — move out of the line!" }
    else if danger_fuse(m) > 1 { "DANGER: a blast covering you bursts in ${danger_fuse(m).to_str()} beats — move out of the line!" }
    else if List.any(m.bombs, |b| List.contains(blast(m.cells, b.at, b.reach), m.r.at)) { "DANGER: none on you — the rival is in a blast line; stay clear." }
    else if m.beats >= 200 { "DANGER: none on you — rival surge ${surge(m.beats).to_str()} (fastest cadence)." }
    else if m.beats >= 100 { "DANGER: none on you — rival surge ${surge(m.beats).to_str()}; another step at beat 200." }
    else { "DANGER: none on you — rival surges faster from beat 100." }

view : Model -> Str
view = |m| {
    grade_shown = if m.phase == "in_progress" { "pending" } else { grade(m) }
    debt = hints_used(m) * hint_cost
    status = "Beat ${m.beats.to_str()} of ${max_beats.to_str()}  Bombs ${m.p.cap.to_str()} reach ${m.p.reach.to_str()}  Rival ${m.r.cap.to_str()} reach ${m.r.reach.to_str()}  Surge ${surge(m.beats).to_str()}  Queued: ${queued_label(m)}"
    hint_line = if meaningful_last(m) == 104 and m.phase == "in_progress" { "\nHint (-${hint_cost.to_str()} pts): ${hint_text(m)}" } else { "" }
    "BOMBER ARENA  ${level(m)}\nGOAL: catch R in a bomb blast before beat ${max_beats.to_str()} — and stay out of every blast line yourself.\n${board(m)}\nSCORE: ${points(m).to_str()} pts  GRADE: ${grade_shown}  Hints left ${hints_left(m).to_str()}  Hint debt ${debt.to_str()} pts\n${danger_line(m)}\n${status}\n${notice(m)}${hint_line}\n${buttons(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_hints = hints_used(m)
    ar_elig_json = if ar_hints == 0 { "true" } else { "false" }
    ar_summary = "Bomber Arena ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"bomber-arena\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"cleared\":${m.cleared.to_str()},\"ticks\":${m.beats.to_str()},\"hints\":${ar_hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"cleared\":${m.cleared.to_str()},\"beats\":${m.beats.to_str()},\"hints\":${ar_hints.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick. Step, bomb and pause letters replay
## exactly as recorded, even a blocked step, an over-cap bomb or a pause
## before the first move: legacy tapes could contain those (they were queued
## and simply did nothing on the beat), and they must restore
## byte-identically. Legacy notice bytes likewise append/replace as the
## old live rejection did (paused tapes recorded %, finished tapes &).
## New tape bytes are additive only: `q` forfeits a started duel, and `k`
## is carried hint/abandon debt, valid only as a prefix before the duel
## starts — a forged `k` mid-duel, `q` before the start, an over-cap `h`
## or any letter the live game would reject leaves the tape unchanged, so
## the snapshot check fails and the forgery restores as a fresh game.
tape_key : Model, Str -> Model
tape_key = |m, key| {
    if key == "." { update(m, 1, "tick") }
    else if key == "q" { update(m, 1, "quit") }
    else if key == "k" {
        if m.phase == "in_progress" and List.all(Str.to_utf8(m.path), |b| b == 107) {
            { ..m, path: "${m.path}k", err: "" }
        } else { update(m, 1, key) }
    }
    else if Str.count_utf8_bytes(key) == 1 and is_notice_byte(List.get(Str.to_utf8(key), 0) ?? 0) {
        if m.phase != "in_progress" { legacy_notice(m, "&") }
        else if paused(m) { legacy_notice(m, "%") }
        else { legacy_notice(m, key) }
    }
    else if (key == "w" or key == "a" or key == "s" or key == "d" or key == "x") and m.phase == "in_progress" and !(paused(m)) {
        capped({ ..m, intent: key, path: "${m.path}${key}", err: "" })
    } else if key == "p" and m.phase == "in_progress" {
        capped({ ..m, path: "${m.path}p", err: "" })
    } else { update(m, 1, key) }
}

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the arena and the duel.
snapshot : Model -> Str
snapshot = |m| Tape.write("BA1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BA1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: open the top row, pick up a reach, clear a lane and
## corner the rival against the east wall.
route_zero : Str
route_zero = "d.x..a.s.w.d.d.s.s.d.d.x.d.d.w.s.x.a.a.s.w.d..x.d.d.w."

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beats == 28 and out.cleared == 8 and points(out) == 852 and out.p.reach == 3 and out.r.cap == 2 and restore(snapshot(out)) == out
}
expect Str.contains(view(play(init(0), route_zero)), "#...+++b+.#\n#.#.#.#P#+#\n#+.******X#\n#.#+#.#b#.#")
expect board(init(0)) == "###########\n#P.++++++.#\n#.#.#+#.#+#\n#++.....++#\n#.#+#.#+#.#\n#++.+++.+.#\n#+#+#+#+#.#\n#+.+.++..R#\n###########"
expect List.len(List.keep_if(init(0).cells, |k| k == soft_c)) == 28 and List.len(List.keep_if(init(5).cells, |k| k == soft_c)) == 28
expect RocText.text_of(List.keep_if(init(0).drops, |k| k != floor_c)) == "rrbrbbbbrrr"
expect blast(init(0).cells, 12, 2) == [12, 23, 34, 13, 14] and blast(init(0).cells, 86, 3) == [86, 75, 64, 53, 85, 84, 83]
expect acts(2, 1) and acts(2, 2) and !(acts(2, 3)) and acts(3, 3) and !(acts(1, 1)) and acts(1, 2)
expect {
    dropped = play(init(0), "d.x.")
    dropped.bombs == [{ at: 13, fuse: 3, reach: 2, owner: 1 }] and dropped.p.at == 13 and dropped.r.at == 64
}
expect {
    stood = play(init(0), "d.x....")
    stood.phase == "lost" and stood.beats == 5 and stood.cleared == 1 and !(stood.p.alive) and Str.contains(view(stood), "#*X*+++++.#")
}
expect play(init(0), "x....").phase == "lost" and play(init(0), "....").beats == 0 and play(init(0), "....").path == "" and play(init(0), "....").err == "*" and !(started(play(init(0), "....")))
expect ai(init(0)) == "w" and ai(play(init(0), "d.x.")) == "" and ai(play(init(0), "d.x..a.s.")) == ""
expect {
    hard = play(init(0), "v")
    hard.difficulty == 3 and play(hard, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == start(0, 3) and update(play(init(0), route_zero), 1, "x").phase == "won" and Str.contains(view(update(play(init(0), route_zero), 1, "x")), "Duel over")
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "dq").path == "dq" and play(init(0), "dq").phase == "lost" and play(init(0), "dddd").intent == "d"
expect restore("${snapshot(play(init(0), "d."))}q").path == "d.q" and restore("${snapshot(play(init(0), "d."))}q").phase == "lost"
expect restore("BA1104") == init(0) and restore("BA1002") == init(0) and restore("BA1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":852")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and !(Str.contains(wants(play(init(0), route_zero)), "time.tick"))

expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, "right") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
expect {
    held = play(init(0), "dp")
    held2 = update(held, 1, "tick")
    paused(held) and held2.beats == held.beats and Str.contains(view(held2), "Paused") and !(Str.contains(wants(held), "time.tick")) and !(paused(play(held, "p"))) and restore(snapshot(held)) == held
}
expect {
    out = play(init(0), route_zero)
    update(out, 1, "next") == start(1, 3) and update(play(init(0), "v"), 1, "reset").difficulty == 3 and Str.contains(view(init(0)), "Buttons: [s] [d] [bomb] [wait] [level]")
}

## Buttons, aliases and case all canonicalise onto the same tape, so every
## spelling of a command snapshots identically.
expect update(init(0), 1, "[RIGHT]") == update(init(0), 1, "d") and update(init(0), 1, " Bomb ") == update(init(0), 1, "x") and snapshot(update(init(0), 1, "[D]")) == snapshot(update(init(0), 1, "d")) and update(play(init(0), "d"), 1, "TICK").beats == 1
expect Str.contains(view(init(0)), "GOAL: catch R in a bomb blast") and Str.contains(view(play(init(0), route_zero)), "Grade S") and Str.contains(view(play(init(0), route_zero)), "Buttons: [next] [reset]")
## Extra words never act: "reset junk" must not wipe the run.
expect {
    junk = update(play(init(0), "d."), 1, "reset junk")
    junk.path == "d." and junk.err == "?" and junk.beats == 1 and snapshot(junk) == snapshot(play(init(0), "d.")) and Str.contains(view(junk), "ERROR: Extra words") and update(init(0), 1, "bomb now").intent == ""
}
expect update(init(0), 1, "frobnicate").err == "!" and update(init(0), 1, "frobnicate").path == "" and update(init(0), 1, "undo").err == "~" and update(init(0), 1, "help").err == "@" and !(started(update(init(0), 1, "help")))
## A blocked step is rejected with a reason and does not start the clock.
expect {
    blocked = update(init(0), 1, "w")
    blocked.path == "" and blocked.err == "#" and blocked.intent == "" and !(started(blocked)) and Str.contains(view(blocked), "Blocked") and update(blocked, 1, "d").intent == "d"
}
## A bomb over the cap is rejected, not silently dropped.
expect {
    capped_bomb = update(play(init(0), "x."), 1, "x")
    Str.contains(view(capped_bomb), "No bomb to drop") and List.len(capped_bomb.bombs) == 1
}
expect {
    held = play(init(0), "dp")
    Str.contains(view(held), "Buttons: [resume] [quit] [reset]") and update(held, 1, "w").p.at == held.p.at and !(paused(update(held, 1, "[Resume]")))
}
expect update(play(init(0), "d"), 1, "next").err == "*" and update(play(init(0), "d"), 1, "next").path == "d" and update(play(init(0), "d"), 1, "level").err == "+" and update(init(0), 1, "hint").err == "*"
## Wait queues standing still, starts the clock, and replays from tape.
expect {
    waited = update(init(0), 1, "wait")
    waited.path == "z" and Str.contains(wants(waited), "time.tick:250") and update(waited, 1, "tick").beats == 1 and restore(snapshot(play(init(0), "dzh!"))) == play(init(0), "dzh!")
}
## Hints are paid (as debt if taken early) and capped at three per duel.
expect points({ ..init(0), cleared: 10, path: "hh" }) == 40 and points({ ..init(0), path: "hhh" }) == 0
expect {
    base = play(init(0), "d.x..a.s.w.")
    hinted = update(base, 1, "hint")
    spent = play(hinted, "hhh")
    hints_used(hinted) == 1 and Str.contains(view(hinted), "Hint (-30 pts):") and hints_used(spent) == 3 and Str.contains(view(spent), "No hints left") and restore(snapshot(hinted)) == hinted
}
## DANGER warns for any blast line covering the player, with its fuse.
expect Str.contains(view(play(init(0), "d.x..")), "DANGER: you are in a blast line bursting in 2 beats") and Str.contains(view(play(init(0), "d.x...")), "bursting next beat")
## Escalation: the rival surges a cadence step at beats 100 and 200.
expect surge(99) == 0 and surge(100) == 1 and surge(200) == 2 and acts_on(start(0, 1), 103) and !(acts(1, 103)) and acts_on(start(0, 1), 201)
## Losing to completion: grade, state-aware buttons, Next/Reset ease a level.
expect {
    stood = play(init(0), "d.x....")
    stood.phase == "lost" and grade(stood) == "F" and Str.contains(view(stood), "Buttons: [next] [reset]") and update(stood, 1, "next") == start(1, 1) and update(stood, 1, "reset") == start(0, 1) and Str.contains(view(update(stood, 1, "w")), "Duel over")
}
## Legacy tapes restore and re-snapshot byte-identically; notice codes
## and the z/h/q/k tape bytes are additive only, fresh snapshots unchanged.
expect snapshot(restore(snapshot(play(init(0), "d.")))) == snapshot(play(init(0), "d.")) and restore(snapshot(play(init(0), "d!"))) == play(init(0), "d!")
expect restore(snapshot(play(init(0), "w."))) == play(init(0), "w.") and restore(snapshot(play(init(0), "p"))) == play(init(0), "p") and paused(play(init(0), "p"))

## Quit forfeits a started duel (even paused), eases the next arena, and
## is refused before the start and after the end.
expect {
    quit = update(play(init(0), "dp"), 1, "quit")
    quit.phase == "lost" and quit.path == "dpq" and Str.contains(view(quit), "Forfeited") and Str.contains(view(quit), "Buttons: [next] [reset]") and update(quit, 1, "next") == start(1, 1) and update(init(0), 1, "quit").err == "*" and update(quit, 1, "quit").err == "&" and restore(snapshot(quit)) == quit
}
## Hint debt and the hint cap survive reset, quit, Next, level and
## restore; abandoning a started duel with reset adds a debt marker.
expect {
    hinted = update(play(init(0), "d."), 1, "hint")
    reset = update(hinted, 1, "reset")
    quit_next = update(update(hinted, 1, "quit"), 1, "next")
    reset.path == "kk" and reset.difficulty == 1 and hints_left(reset) == 1 and points(reset) == 0 and restore(snapshot(reset)) == reset and quit_next.path == "k" and quit_next.difficulty == 1 and quit_next.seed == 1 and hints_left(quit_next) == 2 and restore(snapshot(quit_next)) == quit_next and update(reset, 1, "level").path == "kk" and update(reset, 1, "reset").path == "kk"
}
## Junk is ERROR and zero-change: snapshot, beats, intent and score are
## untouched however often it is spammed, and the host tick is not junk.
expect {
    base = play(init(0), "d")
    junk = update(update(base, 1, "frobnicate"), 1, "reset junk")
    snapshot(junk) == snapshot(base) and junk.beats == base.beats and junk.intent == base.intent and points(junk) == points(base) and Str.contains(view(junk), "ERROR:") and update(base, 1, "tick").beats == 1 and update(base, 1, "tick").err == ""
}
## Verbatim state-aware buttons and always-on SCORE/GRADE/DANGER lines.
expect Str.contains(view(play(init(0), "d")), "Buttons: [s] [d] [bomb] [wait] [hint] [pause] [quit] [reset]") and Str.contains(view(init(0)), "SCORE: 0 pts  GRADE: pending") and Str.contains(view(init(0)), "DANGER: none on you") and Str.contains(view(play(init(0), route_zero)), "SCORE: 852 pts  GRADE: S") and !(Str.contains(view(init(0)), "[quit]")) and !(Str.contains(view(init(0)), "Seed"))
## Win escalates and loss eases at the bounds too; Easy pays half the win
## bonus of Normal so easing down cannot farm the grade.
expect update({ ..start(0, 3), phase: "won" }, 1, "next").difficulty == 3 and update({ ..start(0, 1), phase: "lost" }, 1, "next").difficulty == 1 and points({ ..play(init(0), route_zero), difficulty: 1 }) == 602 and points({ ..play(init(0), route_zero), difficulty: 3 }) == 1102
## Forged snapshots fail closed: carried debt mid-duel, quit before the
## start, and a fourth hint all restore as a fresh game.
expect restore("${snapshot(play(init(0), "d"))}k") == init(0) and restore("${snapshot(init(0))}q") == init(0) and restore("${snapshot(play(init(0), "dhhh"))}h") == init(0)

## Endless mode auto-advances past rival defeat without stopping on "won", banking score, keeping upgrades, and escalating rival & tick speed.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.wave == 2
        and points(e2) == 852
        and e2.p.reach == 3
        and e2.r.cap > 1
        and wave_beat_ms(e2.wave) < wave_beat_ms(1)
        and restore(snapshot(e2)) == e2
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "dh"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"bomber-arena\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
