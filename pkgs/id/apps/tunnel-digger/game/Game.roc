import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

## Tunnel Digger: dig through soil, pump up the burrowers, drop apples.
##
## The field is 16 by 12 cells; row 0 is open ground and the rest is soil.
## Each level hides burrowers (two on level 1, three on level 2, four on
## level 3) in short tunnels, and four apples sit in the soil.
##
## Every action is one tick: a move (which digs), a pump, or a wait. Within
## a tick, in order:
##
## 1. The digger acts. A move turns to face that way and steps unless an
##    apple or an inflated burrower is in the way. A pump reaches up to three
##    open cells ahead and inflates the first burrower it meets; the fourth
##    pump pops it (200 points, plus 50 per three rows of depth).
## 2. Walking into a burrower that is not inflated loses a life.
## 3. Apples, bottom row first and then left to right: an apple with an open
##    cell below it (and the digger not standing there) wobbles for two ticks,
##    then falls one cell per tick, crushing burrowers and the digger. When it
##    lands it breaks; crushing burrowers with one apple scores 500, 1000,
##    2000, 4000 or 8000 for one to five of them.
## 4. On even ticks each burrower that is not inflated steps one cell closer
##    to the digger through open cells, if it can (up, left, down, right
##    breaks ties). Meeting the digger loses a life.
## 5. Every third tick, burrowers that were not pumped this tick deflate by one.
##
## Losing a life sends the digger and the burrowers back to their starts.
## Clearing every burrower moves on to the next level; clearing level 3 wins.
##
## The view declares a verbatim, state-aware `Buttons: [..] [..]` row
## whose labels are exact text commands in the current state (bracketed,
## capitalised and word forms all work in the text box and the Quake
## terminal alike); exhausted hint/undo actions drop off the row.
## `hint` names the next step toward the nearest burrower (or `pump`
## when one is in reach) but costs a tick plus 50 debt, at most five
## times per attempt; `undo` replays all but the last action for 50
## debt, at most three times per attempt. Debt is deducted from the
## score (SCORE shows the net) and survives `reset`, `new`, `quit` and
## snapshot restore. Junk input is a loud `ERROR: ...` notice and
## changes no gameplay state; blocked moves, pump whiffs, a lost life
## and a cleared level set notices too. Winning or losing grades the
## run S-F (S at 3500 including a 250-per-life bonus, on net score).
## `next` after a win escalates the rematch cycle (burrowers chase on
## more ticks: cycle 2 adds tick % 4 == 3, cycle 3+ chases every tick,
## and each pop pays 100 more; the settled debt clears), while `next`
## after a loss eases the cycle and keeps the debt. `reset` and
## `new <seed>` re-deal an attempt-salted layout (never the identical
## field) for 25 more debt, so memorised tapes and seed shopping do
## not replay. `quit` forfeits: the run ends as a loss, grade F, plus
## 50 debt.

Enemy : { id : U64, x : U64, y : U64, home_x : U64, home_y : U64, inflate : U64 }

Apple : { id : U64, x : U64, y : U64, state : U64, wob : U64, fell : U64, crushed : U64 }

Model : {
    seed : U64,
    level : U64,
    tick : U64,
    soil : List(Bool),
    enemies : List(Enemy),
    apples : List(Apple),
    px : U64,
    py : U64,
    face : U64,
    lives : U64,
    score : U64,
    phase : Str,
    log : List(U64),
    cycle : U64,
    start_cycle : U64,
    notice : U64,
    debt : U64,
    hints : U64,
    undos : U64,
    attempt : U64,
    forfeit : U64,
    paused : Bool,
    difficulty : Str,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init, update: |st, ev| update(st, 1, ev), view }
}

width : U64
width = 16
height : U64
height = 12
start_x : U64
start_x = 8
up : U64
up = 0
down : U64
down = 2

Level : { soil : List(Bool), enemies : List(Enemy), apples : List(Apple) }
Point : { x : U64, y : U64 }
point : U64, U64 -> Point
point = |x, y| { x, y }
cell : U64, U64 -> U64
cell = |x, y| y * width + x

neighbor : U64, U64, U64 -> Try(Point, [Edge])
neighbor = |x, y, d| {
    if d == 0 and y > 0 { Ok(point(x, y - 1)) }
    else if d == 1 and x > 0 { Ok(point(x - 1, y)) }
    else if d == 2 and y + 1 < height { Ok(point(x, y + 1)) }
    else if d == 3 and x + 1 < width { Ok(point(x + 1, y)) }
    else { Err(Edge) }
}

randomize : U64 -> U64
randomize = |v| (((v % 2147483648) * 1103515245) + 12345) % 2147483648
roll : U64, U64, U64 -> U64
roll = |seed, lv, i| randomize(U64.bitwise_xor(randomize(U64.bitwise_xor(randomize(seed), lv)), i)) / 65536

distance : U64, U64 -> U64
distance = |a, b| if a < b { b - a } else { a - b }

soil_solid : List(Bool), U64, U64 -> Bool
soil_solid = |soil, x, y| List.get(soil, cell(x, y)) ?? Bool.True

level_layout : U64, U64 -> Level
level_layout = |seed, lv| {
    soil = List.map(RocList.range(0, width * height), |i| i >= width)
    caves = List.fold(RocList.range(0, lv + 1), { soil, enemies: [] }, |acc, e| {
        r = roll(seed, lv, e)
        y = List.get([9.U64, 5, 7, 3], e) ?? 0
        x0 = r % (width - 5)
        x = x0 + 1 + (r / 128) % 2
        tunnel = List.fold(RocList.range(x0, x0 + 4), acc.soil, |current, tx| set_bool(current, cell(tx, y), Bool.False))
        { soil: tunnel, enemies: List.append(acc.enemies, { id: e, x, y, home_x: x, home_y: y, inflate: 0 }) }
    })
    apples = List.fold(RocList.range(0, 200), [], |acc, k| {
        r = roll(seed, lv, 100 + k)
        x = r % width
        y = 2 + (r / 16) % 7
        if List.len(acc) < 4 and soil_solid(caves.soil, x, y) and soil_solid(caves.soil, x, y + 1) and
            soil_solid(caves.soil, x, y - 1) and List.all(acc, |a| distance(a.x, x) + distance(a.y, y) > 1) {
            List.append(acc, { id: List.len(acc), x, y, state: 0, wob: 0, fell: 0, crushed: 0 })
        } else { acc }
    })
    { soil: caves.soil, enemies: caves.enemies, apples }
}

init : U64 -> Model
init = |seed| init_cycle(seed, 0)

## Attempt 0 lays out the seed itself; every re-deal salts the layout
## seed by the attempt, so a reset/new/next field is never identical.
layout_seed : U64, U64 -> U64
layout_seed = |seed, attempt| (seed + attempt * 7919) % 1000000

add_debt : U64, U64 -> U64
add_debt = |debt, fee| if debt + fee > 100000 { 100000 } else { debt + fee }

net_score : Model -> U64
net_score = |m| {
    raw_net = if m.score > m.debt { m.score - m.debt } else { 0 }
    Cohort.difficulty_score_bonus(raw_net, m.difficulty)
}

init_cycle : U64, U64 -> Model
init_cycle = |seed, cycle| init_full(seed, cycle, 0, 0)

init_full : U64, U64, U64, U64 -> Model
init_full = |seed, cycle, attempt, debt| {
    safe = seed % 1000000
    att = if attempt > 1000000 { 1000000 } else { attempt }
    cyc = if cycle > 999 { 999 } else { cycle }
    map = level_layout(layout_seed(safe, att), 1)
    { difficulty: "normal", refused_caps: [], seed: safe, level: 1, tick: 0, soil: map.soil, enemies: map.enemies, apples: map.apples,
      px: start_x, py: 0, face: down, lives: 3, score: 0, phase: "play", log: [],
      cycle: cyc, start_cycle: cyc, notice: 0,
      debt: add_debt(debt, 0), hints: 0, undos: 0, attempt: att, forfeit: 0, paused: Bool.False }
}

## A re-deal: next attempt (salted layout), debt carried, hint/undo
## allowances refreshed, notice explains the salt and the carried debt.
redeal : Model, U64, U64, U64 -> Model
redeal = |m, seed, cycle, debt| { ..init_full(seed, cycle, m.attempt + 1, debt), notice: 23 }

apple_at : Model, U64, U64 -> Bool
apple_at = |m, x, y| List.any(m.apples, |a| a.x == x and a.y == y)
enemy_at : Model, U64, U64 -> Bool
enemy_at = |m, x, y| List.any(m.enemies, |e| e.x == x and e.y == y)
caught : Model -> Bool
caught = |m| List.any(m.enemies, |e| e.x == m.px and e.y == m.py and e.inflate == 0)

die : Model -> Model
die = |m| {
    lives = if m.lives == 0 { 0 } else { m.lives - 1 }
    { ..m, lives, px: start_x, py: 0, face: down, notice: 17, phase: if lives == 0 { "over" } else { m.phase },
      enemies: List.map(m.enemies, |e| { ..e, x: e.home_x, y: e.home_y, inflate: 0 }) }
}

pump_target : Model, U64, U64, U64 -> Try(Enemy, [NoHit])
pump_target = |m, x, y, remaining| {
    if remaining == 0 { Err(NoHit) }
    else { match neighbor(x, y, m.face) {
        Err(_) => Err(NoHit)
        Ok(p) => if soil_solid(m.soil, p.x, p.y) or apple_at(m, p.x, p.y) {
            Err(NoHit)
        } else {
            match List.get(List.keep_if(m.enemies, |e| e.x == p.x and e.y == p.y), 0) {
                Ok(hit) => Ok(hit)
                Err(_) => pump_target(m, p.x, p.y, remaining - 1)
            }
        }
    } }
}

player_action : Model, U64 -> { model : Model, pumped : U64 }
player_action = |m, action| {
    if action < 4 {
        turned = { ..m, face: action }
        moved = match neighbor(m.px, m.py, action) {
            Err(_) => { ..turned, notice: 5 }
            Ok(p) => if apple_at(m, p.x, p.y) or List.any(m.enemies, |e| e.x == p.x and e.y == p.y and e.inflate > 0) {
                { ..turned, notice: 5 }
            } else { { ..turned, px: p.x, py: p.y, notice: 0, soil: set_bool(m.soil, cell(p.x, p.y), Bool.False) } }
        }
        { model: moved, pumped: 999 }
    } else if action == 4 {
        match pump_target(m, m.px, m.py, 3) {
            Err(_) => { model: { ..m, notice: 6 }, pumped: 999 }
            Ok(hit) => if hit.inflate == 3 {
                { model: { ..m, notice: 0, enemies: List.keep_if(m.enemies, |e| e.id != hit.id), score: m.score + 200 + 50 * (hit.y / 3) + 100 * m.cycle }, pumped: hit.id }
            } else {
                { model: { ..m, notice: 0, enemies: List.map(m.enemies, |e| if e.id == hit.id { { ..e, inflate: e.inflate + 1 } } else { e }) }, pumped: hit.id }
            }
        }
    } else { { model: m, pumped: 999 } }
}

replace_apple : Model, Apple -> Model
replace_apple = |m, next| { ..m, apples: List.map(m.apples, |a| if a.id == next.id { next } else { a }) }
remove_apple : Model, Apple, U64 -> Model
remove_apple = |m, apple, bonus| { ..m, apples: List.keep_if(m.apples, |a| a.id != apple.id), score: m.score + bonus }
bonus_for : U64 -> U64
bonus_for = |n| List.get([0.U64, 500, 1000, 2000, 4000, 8000], if n > 5 { 5 } else { n }) ?? 0

apple_tick : Model, Apple -> { model : Model, killed : Bool }
apple_tick = |m, a| {
    by = a.y + 1
    clear = by < height and !soil_solid(m.soil, a.x, by) and !apple_at(m, a.x, by)
    player = m.px == a.x and m.py == by
    if a.state == 0 {
        { model: if clear and !player { replace_apple(m, { ..a, state: 1, wob: 2 }) } else { m }, killed: Bool.False }
    } else if a.state == 1 {
        { model: replace_apple(m, { ..a, wob: a.wob - 1, state: if a.wob == 1 { 2 } else { 1 } }), killed: Bool.False }
    } else if clear {
        left = List.keep_if(m.enemies, |e| e.x != a.x or e.y != by)
        moved = { ..a, y: by, fell: a.fell + 1, crushed: a.crushed + List.len(m.enemies) - List.len(left) }
        next = { ..m, enemies: left }
        { model: if player { remove_apple(next, moved, bonus_for(moved.crushed)) } else { replace_apple(next, moved) }, killed: player }
    } else {
        { model: remove_apple(m, a, if a.fell > 0 { bonus_for(a.crushed) } else { 0 }), killed: Bool.False }
    }
}

apples_stage : Model -> { model : Model, killed : Bool }
apples_stage = |m| {
    order = List.fold(RocList.range(0, height), [], |all, row| {
        y = height - 1 - row
        List.fold(RocList.range(0, width), all, |acc, x|
            List.concat(acc, List.keep_if(m.apples, |a| a.x == x and a.y == y)))
    })
    List.fold(order, { model: m, killed: Bool.False }, |acc, a| if acc.killed { acc } else { apple_tick(acc.model, a) })
}

Dist : { values : List(U64), queue : List(Point) }
distances : Model -> List(U64)
distances = |m| distances_from(m, m.px, m.py, Bool.False)

## Breadth-first distances from a cell; with `dig` set, soil is passable
## (the digger can tunnel through it) but apples still block.
distances_from : Model, U64, U64, Bool -> List(U64)
distances_from = |m, sx, sy, dig| {
    start = point(sx, sy)
    values = RocList.replace_at(List.repeat(999, width * height), cell(start.x, start.y), 0)
    walk(m, { values, queue: [start] }, 0, dig)
}

walk : Model, Dist, U64, Bool -> List(U64)
walk = |m, search, cursor, dig| match List.get(search.queue, cursor) {
    Err(_) => search.values
    Ok(p) => {
        base = List.get(search.values, cell(p.x, p.y)) ?? 999
        next = List.fold([0.U64, 1, 2, 3], search, |acc, d| match neighbor(p.x, p.y, d) {
            Err(_) => acc
            Ok(n) => {
                idx = cell(n.x, n.y)
                if (List.get(acc.values, idx) ?? 999) == 999 and (dig or !soil_solid(m.soil, n.x, n.y)) and !apple_at(m, n.x, n.y) {
                    { values: RocList.replace_at(acc.values, idx, base + 1), queue: List.append(acc.queue, n) }
                } else { acc }
            }
        })
        walk(m, next, cursor + 1, dig)
    }
}

chase : Model -> Model
chase = |m| {
    dist = distances(m)
    List.fold(m.enemies, m, |state, e| {
        if e.inflate > 0 { state }
        else {
            here = List.get(dist, cell(e.x, e.y)) ?? 999
            best = List.fold([0.U64, 1, 2, 3], { x: e.x, y: e.y, steps: here }, |choice, d|
                match neighbor(e.x, e.y, d) {
                    Err(_) => choice
                    Ok(n) => {
                        next = List.get(dist, cell(n.x, n.y)) ?? 999
                        if next < choice.steps and !enemy_at(state, n.x, n.y) { { x: n.x, y: n.y, steps: next } }
                        else { choice }
                    }
                })
            { ..state, enemies: List.map(state.enemies, |cur| if cur.id == e.id { { ..cur, x: best.x, y: best.y } } else { cur }) }
        }
    })
}

finish_step : Model, Model, U64 -> Model
finish_step = |before, current, a| { ..current, tick: before.tick + 1, log: List.append(before.log, a) }

act : Model, U64 -> Model
act = |m, action| {
    if m.phase != "play" or m.paused { m }
    else {
        aimed = player_action(m, action)
        if caught(aimed.model) { finish_step(m, die(aimed.model), action) }
        else {
            falling = apples_stage(aimed.model)
            if falling.killed { finish_step(m, die(falling.model), action) }
            else {
                chase_now = m.tick % 2 == 0 or (m.cycle == 1 and m.tick % 4 == 3) or m.cycle >= 2
                chased = if chase_now { chase(falling.model) } else { falling.model }
                if chase_now and caught(chased) { finish_step(m, die(chased), action) }
                else {
                    state = if m.tick % 3 == 2 {
                        { ..chased, enemies: List.map(chased.enemies, |e| if e.id != aimed.pumped and e.inflate > 0 { { ..e, inflate: e.inflate - 1 } } else { e }) }
                    } else { chased }
                    after = finish_step(m, state, action)
                    if !List.is_empty(after.enemies) { after }
                    else {
                        next_level = if after.level >= 3 { 1 } else { after.level + 1 }
                        next_cycle = if after.level >= 3 { after.cycle + 1 } else { after.cycle }
                        field_next = level_layout(layout_seed(after.seed, after.attempt + next_cycle), next_level)
                        { ..after, level: next_level, cycle: next_cycle, px: start_x, py: 0, face: down, notice: 16,
                          soil: field_next.soil, enemies: field_next.enemies, apples: field_next.apples }
                    }
                }
            }
        }
    }
}

pointer : Model, RocJson -> Model
pointer = |m, value| {
    x = RocJson.get_number_u64_or(value, "x", 0)
    y = RocJson.get_number_u64_or(value, "y", 0)
    button = RocJson.get_string_or(value, "button", "")
    if RocJson.get_string_or(value, "event", "") != "release" {
        m
    } else if !RocJson.has_number_u64(value, "x") or !RocJson.has_number_u64(value, "y") or x >= width or y >= height {
        { ..m, notice: 1 }
    } else if button == "secondary" or (button == "primary" and x == m.px and y == m.py) { act_or_ended(m, 4) }
    else if button == "primary" {
        d = if distance(x, m.px) >= distance(y, m.py) { if x > m.px { 3 } else { 1 } }
            else { if y > m.py { 2 } else { 0 } }
        act_or_ended(m, d)
    } else { { ..m, notice: 1 } }
}

## Notice codes: 0 none, 1 ERROR unknown command, 2 ERROR bad seed,
## 3 ERROR next too early, 4 ERROR run ended, 5 blocked, 6 pump whiff,
## 7 help, 10-13 hint step (up/left/down/right), 14 hint pump, 15 hint
## wait, 16 level cleared, 17 life lost, 18 undo, 19 quit forfeit,
## 20 ERROR hints exhausted, 21 ERROR undo unavailable, 23 re-deal.
## Notices survive host wait ticks so they stay readable; a successful
## move or pump clears them. ERROR notices change no gameplay state.
notice_text : U64 -> Str
notice_text = |code| match code {
    1 => "ERROR: unknown command - use left/up/down/right, pump, wait, hint, undo, quit, reset (help lists keys). No tick used, nothing changed."
    2 => "ERROR: bad seed - use new <seed> with a seed under 1000000. No tick used, nothing changed."
    3 => "ERROR: next is for after the run ends - clear level 3 or lose your last life first. No tick used, nothing changed."
    4 => "ERROR: the run has ended - [next] for a rematch or [reset] to re-deal. No tick used, nothing changed."
    5 => "Blocked: an apple, an inflated burrower or the field edge is that way. You turned to face it."
    6 => "Pump reached nothing: face a burrower within 3 open cells, with no soil or apple between."
    7 => "Keys: WASD/arrows dig, P/space pump, . wait, H hint (tick + 50 debt, max 5), U undo (50 debt, max 3), Q quit (forfeit), R reset (re-deal, debt carried), new <seed>."
    10 => "HINT: dig up toward the nearest burrower."
    11 => "HINT: dig left toward the nearest burrower."
    12 => "HINT: dig down toward the nearest burrower."
    13 => "HINT: dig right toward the nearest burrower."
    14 => "HINT: pump now - a burrower is in reach the way you face."
    15 => "HINT: no burrower is reachable; wait or dig around the apples."
    16 => "Level cleared! Fresh tunnels, more burrowers."
    17 => "Caught! Life lost - digger and burrowers are back at their starts."
    18 => "Undone for 50 debt."
    19 => "Forfeit: you quit. The run is a loss, grade F, plus 50 debt."
    20 => "ERROR: no hints left this attempt (max 5). No tick used, nothing changed."
    21 => "ERROR: undo unavailable - nothing to undo or max 3 used. No tick used, nothing changed."
    23 => "Re-dealt: attempt-salted layout, debt carried over."
    _ => ""
}

## The hint: pump when a burrower is in reach facing this way, turn
## toward one in reach another way, else the first digging step on the
## shortest route (through soil, around apples) to the nearest burrower.
hint_code : Model -> U64
hint_code = |m| match pump_target(m, m.px, m.py, 3) {
    Ok(_) => 14
    Err(_) => {
        turn = List.fold([0.U64, 1, 2, 3], 999, |acc, d|
            if acc != 999 { acc }
            else { match pump_target({ ..m, face: d }, m.px, m.py, 3) {
                Ok(_) => 10 + d
                Err(_) => acc
            } })
        if turn != 999 { turn }
        else if List.is_empty(m.enemies) { 15 }
        else {
            dig = distances_from(m, m.px, m.py, Bool.True)
            target = List.fold(m.enemies, { x: m.px, y: m.py, steps: 999 }, |best, e| {
                steps = List.get(dig, cell(e.x, e.y)) ?? 999
                if steps < best.steps { { x: e.x, y: e.y, steps } } else { best }
            })
            if target.steps == 999 { 15 }
            else {
                back = distances_from(m, target.x, target.y, Bool.True)
                best = List.fold([2.U64, 1, 3, 0], { code: 15, steps: 999 }, |acc, d|
                    match neighbor(m.px, m.py, d) {
                        Err(_) => acc
                        Ok(pt) => {
                            steps = List.get(back, cell(pt.x, pt.y)) ?? 999
                            if steps < acc.steps and !apple_at(m, pt.x, pt.y) { { code: 10 + d, steps } } else { acc }
                        }
                    })
                best.code
            }
        }
    }
}

## A hint costs a tick (burrowers chase, apples fall) plus 50 debt,
## at most five per attempt, so asking is never free even from a safe
## cell; the answer lands in the notice line. The debt is charged even
## if the hint tick loses a life or clears the level.
hint : Model -> Model
hint = |m| if m.phase != "play" { { ..m, notice: 4 } }
    else if m.hints >= 5 { { ..m, notice: 20 } }
    else {
        code = hint_code(m)
        result = act(m, 5)
        charged = { ..result, debt: add_debt(m.debt, 50), hints: m.hints + 1 }
        if result.lives < m.lives or result.phase != "play" or result.level != m.level { charged }
        else { { ..charged, notice: code } }
    }

## Undo replays every action but the last on this attempt's layout,
## for 50 debt, at most three times per attempt. Play only: a finished
## run cannot be undone back to life.
undo : Model -> Model
undo = |m| if m.phase != "play" { { ..m, notice: 4 } }
    else if List.is_empty(m.log) or m.undos >= 3 { { ..m, notice: 21 } }
    else {
        kept = List.sublist(m.log, { start: 0, len: List.len(m.log) - 1 })
        base = init_full(m.seed, m.start_cycle, m.attempt, add_debt(m.debt, 50))
        folded = List.fold(kept, base, |acc, a| act(acc, a))
        { ..folded, hints: m.hints, undos: m.undos + 1, notice: 18, difficulty: m.difficulty, refused_caps: m.refused_caps }
    }

## Quit is a forfeit loss: grade F and 50 more debt, which then
## survives next/reset/restore like any other debt.
quit : Model -> Model
quit = |m| if m.phase != "play" { { ..m, notice: 4 } }
    else { { ..m, phase: "over", lives: 0, forfeit: 1, debt: add_debt(m.debt, 50), notice: 19 } }

act_or_ended : Model, U64 -> Model
act_or_ended = |m, action| if m.phase != "play" { { ..m, notice: 4 } } else { act(m, action) }

## Run grade S-F: a win grades on net score plus 250 per life left
## (S at 3500); a loss grades on how deep the run got; a forfeit is F.
grade : Model -> Str
grade = |m| {
    points = net_score(m) + (if m.phase == "won" { 250 * m.lives } else { 0 })
    if m.phase == "won" {
        if points >= 3500 { "S" } else if points >= 3000 { "A" }
        else if points >= 2500 { "B" } else if points >= 2000 { "C" }
        else if points >= 1500 { "D" } else if points >= 1000 { "E" } else { "F" }
    } else if m.phase == "over" {
        if m.forfeit == 1 { "F" }
        else if m.level >= 3 { "C" } else if m.level == 2 or net_score(m) >= 750 { "D" }
        else if net_score(m) >= 250 { "E" } else { "F" }
    } else { "-" }
}

## Danger: an uninflated burrower within two open cells (it can reach
## you on its next chase tick), a wobbling/falling apple overhead, or
## the last life.
danger : Model -> Bool
danger = |m| {
    dist = distances(m)
    m.phase == "play" and
        (m.lives <= 1 or
            List.any(m.enemies, |e| e.inflate == 0 and (List.get(dist, cell(e.x, e.y)) ?? 999) <= 2) or
            List.any(m.apples, |a| a.state > 0 and a.x == m.px and a.y < m.py))
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d }
                Err(_) => m_cap
            }
        } else {
            next = { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
            { ..next, difficulty: m_cap.difficulty, refused_caps: m_cap.refused_caps }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _seat, raw| {
    if raw == " " {
        if m.paused { m } else { act_or_ended(m, 4) }
    } else {
        text = RocText.lowercase(Str.trim(raw))
        match text {
            "" => { ..m, notice: 1 }
            "pause" | "[pause]" => if m.phase == "play" { { ..m, paused: !m.paused } } else { { ..m, notice: 4 } }
            "resume" | "[resume]" => if m.phase == "play" { { ..m, paused: Bool.False } } else { { ..m, notice: 4 } }
            "?" | "help" | "[help]" => { ..m, notice: 7 }
            "restart" | "reset" | "r" | "[reset]" =>
                redeal(m, m.seed, m.cycle, add_debt(if m.phase == "won" { 0 } else { m.debt }, 25))
            "next" | "n" | "[next]" => if m.phase == "play" { { ..m, notice: 3 } }
                else if m.phase == "won" {
                    redeal(m, (m.seed + 1) % 1000000, if m.cycle >= 9 { 9 } else { m.cycle + 1 }, 0)
                } else {
                    redeal(m, (m.seed + 1) % 1000000, if m.cycle == 0 { 0 } else { m.cycle - 1 }, m.debt)
                }
            _ if m.paused => m
            "w" | "up" | "north" | "^" | "[up]" | "\u(1b)[a" => act_or_ended(m, 0)
            "a" | "left" | "west" | "<" | "[left]" | "\u(1b)[d" => act_or_ended(m, 1)
            "s" | "down" | "south" | "v" | "[down]" | "\u(1b)[b" => act_or_ended(m, 2)
            "d" | "right" | "east" | ">" | "[right]" | "\u(1b)[c" => act_or_ended(m, 3)
            "p" | "pump" | "fire" | "[pump]" => act_or_ended(m, 4)
            "." | "wait" | "[wait]" => act_or_ended(m, 5)
            "h" | "hint" | "[hint]" => hint(m)
            "u" | "undo" | "[undo]" => undo(m)
            "q" | "quit" | "[quit]" => quit(m)
            _ => match Str.split_on(text, " ") {
                ["new", seed_text] => match U64.from_str(seed_text) {
                    Ok(seed) => if seed < 1000000 {
                        redeal(m, seed, 0, add_debt(if m.phase == "won" { 0 } else { m.debt }, 25))
                    } else { { ..m, notice: 2 } }
                    Err(_) => { ..m, notice: 2 }
                }
                _ => match RocJson.decode(text) {
                    Ok(value) => if RocJson.get_string_or(value, "type", "") == "pointer" { pointer(m, value) }
                        else if RocJson.get_string_or(value, "cap", "") == "time.tick" { act(m, 5) } else { { ..m, notice: 1 } }
                    Err(_) => { ..m, notice: 1 }
                }
            }
        }
    }
}

rows_text : Model -> List(Str)
rows_text = |m| {
    dirt = List.map(m.soil, |s| if s { "#" } else { " " })
    fruit = List.fold(m.apples, dirt, |grid, a| set_str(grid, cell(a.x, a.y), if a.state == 0 { "a" } else { "A" }))
    monsters = List.fold(m.enemies, fruit, |grid, e| set_str(grid, cell(e.x, e.y), if e.inflate == 0 { "e" } else { e.inflate.to_str() }))
    grid = set_str(monsters, cell(m.px, m.py), "@")
    List.map(RocList.range(0, height), |y| Str.join_with(List.sublist(grid, { start: y * width, len: width }), ""))
}

view : Model -> Str
view = |m| {
    banner = if m.phase == "won" { "YOU WIN! All 3 levels cleared. GRADE: ${grade(m)} (net score ${net_score(m).to_str()} + 250/life). [next] harder rematch  [reset] re-deal" }
        else if m.phase == "over" { "GAME OVER on level ${m.level.to_str()}/3. GRADE: ${grade(m)}. [next] easier rematch, debt kept  [reset] re-deal, debt kept" }
        else if m.paused { "PAUSED — send 'resume' or 'pause' to continue. (P stays mapped to pump)" }
        else { "Pop every burrower: pump x4, or drop an apple on them." }
    buttons = if m.paused {
        "Buttons: [resume] [reset] [help]"
    } else if m.phase == "play" {
        Str.concat("Buttons: [left] [up] [down] [right] [pump] [wait]",
            Str.concat(if m.hints < 5 { " [hint]" } else { "" },
                Str.concat(if !List.is_empty(m.log) and m.undos < 3 { " [undo]" } else { "" }, " [quit] [reset]")))
    } else { "Buttons: [next] [reset]" }
    alerts = List.concat(
        (if danger(m) { [if m.lives <= 1 { "DANGER: last life - one more catch or falling apple ends the run!" } else { "DANGER: a burrower is within 2 open cells or an apple is overhead - move or pump!" }] } else { [] }),
        (if m.notice != 0 { [notice_text(m.notice)] } else { [] }))
    pause_tag = if m.paused { " · [PAUSED]" } else { "" }
    Str.join_with(List.concat(
        ["TUNNEL DIGGER · level ${m.level.to_str()}/3 · cycle ${(m.cycle + 1).to_str()} · lives ${m.lives.to_str()} · burrowers ${List.len(m.enemies).to_str()} · attempt ${(m.attempt + 1).to_str()}${pause_tag}",
         "GOAL: pop every burrower on all 3 levels (pump x4 or drop an apple). Grade S needs 3500 incl. 250/life bonus.",
         "SCORE: ${net_score(m).to_str()} (gross ${m.score.to_str()} - debt ${m.debt.to_str()}) · GRADE: ${grade(m)} · hints ${m.hints.to_str()}/5 · undos ${m.undos.to_str()}/3"],
        List.concat(rows_text(m), List.concat(alerts,
            [banner, buttons, "Keys: WASD/arrows dig · P/space pump · pause/resume · . wait · H hint (tick + 50 debt) · U undo (50 debt) · Q quit (forfeit) · R reset (re-deal) · help"]))), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

numbers : List(U64) -> RocJson
numbers = |vals| RocJson.Array(List.map(vals, |v| RocJson.Number(v.to_str())))

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("tunnel-digger") },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "level", value: RocJson.Number(m.level.to_str()) },
    { key: "score", value: RocJson.Number(net_score(m).to_str()) },
    { key: "gross_score", value: RocJson.Number(m.score.to_str()) },
    { key: "debt", value: RocJson.Number(m.debt.to_str()) },
    { key: "hints", value: RocJson.Number(m.hints.to_str()) },
    { key: "undos", value: RocJson.Number(m.undos.to_str()) },
    { key: "attempt", value: RocJson.Number(m.attempt.to_str()) },
    { key: "forfeit", value: RocJson.Number(m.forfeit.to_str()) },
    { key: "lives", value: RocJson.Number(m.lives.to_str()) },
    { key: "phase", value: RocJson.String(m.phase) },
    { key: "cycle", value: RocJson.Number(m.cycle.to_str()) },
    { key: "notice", value: RocJson.Number(m.notice.to_str()) },
    { key: "grade", value: RocJson.String(grade(m)) },
    { key: "danger", value: RocJson.Bool(danger(m)) },
    { key: "rows", value: RocJson.from_strings(rows_text(m)) },
    { key: "digger", value: numbers([m.px, m.py, m.face]) },
    { key: "enemies", value: RocJson.Array(List.map(m.enemies, |e| numbers([e.id, e.x, e.y, e.inflate]))) },
    { key: "apples", value: RocJson.Array(List.map(m.apples, |a| numbers([a.id, a.x, a.y, a.state, a.wob, a.fell, a.crushed]))) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tunnel-digger") },
        { key: "result_kind", value: RocJson.String("score") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "score", value: RocJson.Number(net_score(m).to_str()) },
        { key: "outcome", value: RocJson.String(if m.phase == "play" { "in_progress" } else if m.phase == "won" { "won" } else { "lost" }) },
        { key: "summary", value: RocJson.String("level ${m.level.to_str()} · tick ${m.tick.to_str()}") },
    ]) },
]), "{}")

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.phase == "play" and !m.paused {
    base_ms = if m.cycle >= 2 { 280 } else if m.cycle == 1 { 340 } else { 400 }
    ms = if m.difficulty == "easy" { base_ms + 60 } else if m.difficulty == "hard" { base_ms - 40 } else if m.difficulty == "insane" { base_ms - 80 } else { base_ms }
    "{\"subscribe\":[\"time.tick:${ms.to_str()}\"]}"
} else { "{}" }

## Additive snapshot: debt/hints/undos/attempt/forfeit/paused/start_cycle/difficulty
## keys appear only when nonzero/non-default, so a fresh game's snapshot is
## byte-identical to the previous format and legacy snapshots restore with zeroes.
snapshot : Model -> Str
snapshot = |m| RocJson.encode_or(RocJson.Object(List.concat([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(m.seed.to_str()) },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "score", value: RocJson.Number(m.score.to_str()) },
    { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, |a| a.to_str()), "")) },
    { key: "cycle", value: RocJson.Number(m.cycle.to_str()) },
    { key: "notice", value: RocJson.Number(m.notice.to_str()) },
], List.concat(
    if m.debt > 0 { [{ key: "debt", value: RocJson.Number(m.debt.to_str()) }] } else { [] },
    List.concat(
        if m.hints > 0 { [{ key: "hints", value: RocJson.Number(m.hints.to_str()) }] } else { [] },
        List.concat(
            if m.undos > 0 { [{ key: "undos", value: RocJson.Number(m.undos.to_str()) }] } else { [] },
            List.concat(
                if m.attempt > 0 { [{ key: "attempt", value: RocJson.Number(m.attempt.to_str()) }] } else { [] },
                List.concat(
                    if m.forfeit > 0 { [{ key: "forfeit", value: RocJson.Number(m.forfeit.to_str()) }] } else { [] },
                    List.concat(
                        if m.paused { [{ key: "paused", value: RocJson.Bool(Bool.True) }] } else { [] },
                        List.concat(
                            if m.start_cycle != m.cycle { [{ key: "start_cycle", value: RocJson.Number(m.start_cycle.to_str()) }] } else { [] },
                            if m.difficulty != "normal" { [{ key: "difficulty", value: RocJson.String(m.difficulty) }] } else { [] }))))))))), "{}")

restore : Str -> Model

restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        cycle = RocJson.get_number_u64_or(doc, "cycle", 0)
        start_cycle = RocJson.get_number_u64_or(doc, "start_cycle", cycle)
        notice = RocJson.get_number_u64_or(doc, "notice", 0)
        debt = RocJson.get_number_u64_or(doc, "debt", 0)
        hints = RocJson.get_number_u64_or(doc, "hints", 0)
        undos = RocJson.get_number_u64_or(doc, "undos", 0)
        attempt = RocJson.get_number_u64_or(doc, "attempt", 0)
        forfeit = RocJson.get_number_u64_or(doc, "forfeit", 0)
        paused = RocJson.get_bool_or(doc, "paused", Bool.False)
        difficulty = match Cohort.parse_difficulty(RocJson.get_string_or(doc, "difficulty", "normal")) {
            Ok(d) => d
            Err(_) => "normal"
        }
        actions = RocJson.get_string_or(doc, "actions", "")
        tick = RocJson.get_number_u64_or(doc, "tick", 0)
        ## Forgery bounds: every field in range, tick exactly the action
        ## count (bounded replay), debt at least the hint/undo fees it
        ## claims, hint/undo/forfeit notices backed by their counters,
        ## and on attempt 0 debt exactly those fees plus any forfeit.
        ok = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and
            RocJson.get_number_u64_or(doc, "seed", 0) < 1000000 and cycle <= 999 and start_cycle <= cycle and notice <= 23 and notice != 22 and
            debt <= 100000 and hints <= 5 and undos <= 3 and attempt <= 1000000 and forfeit <= 1 and
            tick == List.len(Str.to_utf8(actions)) and tick <= 50000 and
            RocJson.get_number_u64_or(doc, "score", 0) <= 50000 and
            debt >= 50 * hints + 50 * undos and
            (notice < 10 or notice > 15 or hints > 0) and (notice != 18 or undos > 0) and
            (notice != 19 or forfeit == 1) and
            (attempt > 0 or debt == 50 * hints + 50 * undos + 50 * forfeit)
        replayed = if ok { replay_attempt(RocJson.get_number_u64_or(doc, "seed", 0), start_cycle, attempt, actions) } else { Err(Bad) }
        match replayed {
            Ok(m) => if m.tick == tick and m.cycle == cycle and m.score == RocJson.get_number_u64_or(doc, "score", 0) {
                restored = { ..m, notice, debt, hints, undos, forfeit, difficulty, paused: paused and m.phase == "play" }
                if forfeit == 1 and m.phase == "play" { { ..restored, phase: "over", lives: 0, paused: Bool.False } }
                else if forfeit == 1 { init(0) } else { restored }
            } else { init(0) }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## Plays a string of action digits from a fresh game; Err if a character is
## not an action or the game ended before the actions ran out.
replay : U64, U64, Str -> Try(Model, [Bad])
replay = |seed, cycle, digits| replay_attempt(seed, cycle, 0, digits)

replay_attempt : U64, U64, U64, Str -> Try(Model, [Bad])
replay_attempt = |seed, cycle, attempt, digits| List.fold(Str.to_utf8(digits), Ok(init_full(seed, cycle, attempt, 0)), |acc, b| {
    match acc {
        Ok(m) => if m.phase == "play" and b >= 48 and b <= 53 { Ok(act(m, b.to_u64() - 48)) } else { Err(Bad) }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_str : List(Str), U64, Str -> List(Str)
set_str = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}


## ---- deterministic test oracle -------------------------------------------------

run : U64, Str -> Model
run = |seed, digits| run_at(seed, 0, digits)

run_at : U64, U64, Str -> Model
run_at = |seed, cycle, digits| match replay(seed, cycle, digits) {
    Ok(m) => m
    Err(_) => init(999999)
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

winning_runs : List({ seed : U64, actions : Str, score : U64, lives : U64, grade : Str })
winning_runs = [
    { seed: 3, actions: "111111122222222111111122444422233333333444422222222234444001001114444121111222244442222444422224444014444000014444", score: 2500, lives: 1, grade: "B" },
    { seed: 6, actions: "12222222244440003344442222444422232234444001114444111111122222222111111122444422234444223333444400003334444", score: 2550, lives: 2, grade: "A" },
    { seed: 7, actions: "2222222444422222244442222234444222444401111144441122222111224444222222444401144440000333334444", score: 2650, lives: 1, grade: "B" },
]

## Seed 0's first level, as the reference model lays it out.
expect rows_text(init(0)) == [
    "        @       ",
    "################",
    "####a###########",
    "#a############a#",
    "################",
    "####  e ########",
    "################",
    "################",
    "########a#######",
    "# e  ###########",
    "################",
    "################",
]

## Every level of the first 20 seeds has its burrowers on open cells and four
## apples resting on soil with soil above and below.
expect List.all(RocList.range(0, 20), |seed| List.all(RocList.range(1, 4), |level| {
    lay = level_layout(seed, level)
    solid = |x, y| List.get(lay.soil, y * width + x) ?? Bool.False
    List.len(lay.enemies) == level + 1 and List.len(lay.apples) == 4 and List.all(lay.enemies, |e| !(solid(e.x, e.y))) and List.all(lay.apples, |a| solid(a.x, a.y) and solid(a.x, a.y - 1) and solid(a.x, a.y + 1))
}))

## Digging down then pumping inflates the burrower below; the fourth pump
## pops it for 250 points (row 5).
expect {
    m = run(0, "22112244")
    List.map(m.enemies, |e| e.inflate) == [0, 2] and m.score == 0
}
expect {
    m = run(0, "2211224444")
    List.len(m.enemies) == 1 and m.score == 250 and m.lives == 3 and m.tick == 10
}

## An inflated burrower stays put and deflates by one every third tick.
expect {
    m = run(0, "221122455")
    List.map(m.enemies, |e| e.inflate) == [0, 0] and List.map(m.enemies, |e| e.y) == [9, 5]
}

## Digging under an apple and stepping aside drops it on the burrower.
expect {
    m = run(0, "11122212551104")
    m.score == 500 and m.lives == 3 and List.len(m.enemies) == 1 and List.len(m.apples) == 3 and m.px == 2 and m.py == 3
}

## The digger cannot walk into an apple.
expect {
    m = run(0, "11122210")
    m.px == 4 and m.py == 3 and m.face == up
}

## Waiting in the burrower's path costs a life and resets the field.
expect {
    m = run(0, "1112221233555555")
    m.lives == 2 and m.px == start_x and m.py == 0 and m.tick == 16 and List.map(m.enemies, |e| e.x) == [2, 6]
}

## The reference bot's runs clear all three levels.
expect List.all(winning_runs, |w| {
    m = run(w.seed, w.actions)
    m.phase == "play" and m.score == w.score and m.lives == w.lives and m.level == 1 and m.cycle == 1
})

## A snapshot mid-run restores to the same game, and both go on identically.
expect {
    m = run(6, "22112244441")
    back = restore(snapshot(m))
    back == m and records(act(back, down)) == records(act(m, down))
}

## A snapshot whose score or actions were changed restores a fresh game.
expect {
    m = run(0, "2211224444")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"score\":250"), "\"score\":900")
    bad_action = Str.join_with(Str.split_on(good, "2211224444"), "2211224449")
    restore(good) == m and restore(forged) == init(0) and restore(bad_action) == init(0)
}

## Text commands, host ticks and clicks are actions; the digger ignores
## clicks off the field and input once the game is over.
expect {
    typed = play(init(0), ["s", "down", "a", "LEFT", "pump", "."])
    typed.log == [2, 2, 1, 1, 4, 5] and typed.px == 6 and typed.py == 2
}
expect {
    arrows = play(init(0), ["\u(1b)[B", "\u(1b)[D", "\u(1b)[C", "\u(1b)[A", " "])
    arrows.log == [2, 1, 3, 0, 4] and arrows.px == 8 and arrows.py == 0
}
expect {
    m = play(init(0), [Pointer.click("primary", 8, 5), Pointer.click("primary", 2, 2), Pointer.click("secondary", 0, 0), "{\"v\":1,\"cap\":\"time.tick\"}", Pointer.click("primary", 30, 2)])
    m.log == [2, 1, 4, 5] and m.px == 7 and m.py == 1
}
expect {
    over = run(0, "1112221233555555")
    dead = { ..over, lives: 1 }
    gone = die(dead)
    gone.phase == "over" and update(gone, 0, "s") == { ..gone, notice: 4 } and update(gone, 0, "s").tick == gone.tick and (wants(gone) == "{}") and Str.contains(wants(init(0)), "time.tick")
}
expect {
    fresh_new = play(init(0), ["new 5"])
    restarted = play(run(5, "22"), ["restart"])
    fresh_new.seed == 5 and fresh_new.attempt == 1 and fresh_new.debt == 25 and fresh_new.notice == 23 and
        restarted.seed == 5 and restarted.attempt == 1 and restarted.debt == 25 and restarted.tick == 0 and
        restore(snapshot(restarted)) == restarted
}
expect {
    bad = play(init(0), ["dance"])
    seed_bad = play(init(0), ["new x"])
    seed_big = play(init(0), ["new 2000000"])
    bad.notice == 1 and bad.tick == 0 and List.is_empty(bad.log) and Str.contains(view(bad), "ERROR: unknown command") and
        seed_bad.notice == 2 and seed_bad.tick == 0 and seed_big.notice == 2 and seed_big.tick == 0
}
# Quarter fixes: declared Buttons row of exact commands, GOAL line, R
# re-deals a salted layout, next only after the run ends.
expect Str.contains(view(init(0)), "burrowers 2") and Str.contains(view(init(0)), "GOAL: pop every burrower") and
    Str.contains(view(init(0)), "SCORE: 0 (gross 0 - debt 0)") and Str.contains(view(init(0)), "GRADE: -") and
    Str.contains(view(init(0)), "Buttons: [left] [up] [down] [right] [pump] [wait] [hint] [quit] [reset]") and
    !Str.contains(view(init(0)), "DANGER") and play(run(5, "22"), ["r"]).attempt == 1
expect {
    early = play(init(0), ["next"])
    early.notice == 3 and early.tick == 0 and List.is_empty(early.log) and
        play({ ..init(0), phase: "won" }, ["next"]) == { ..init_full(1, 1, 1, 0), notice: 23 } and
        play({ ..init(0), phase: "won", cycle: 9 }, ["[Next]"]) == { ..init_full(1, 9, 1, 0), notice: 23 } and
        Str.contains(view({ ..init(0), phase: "over" }), "GAME OVER")
}

## Button labels, capitalised words and symbols are the same commands as
## the text/terminal forms; whole words are never decomposed into letters.
expect {
    m = play(init(0), ["[Left]", "DOWN", "West", ">", "[Pump]", "Wait"])
    m.log == [1, 2, 1, 3, 4, 5] and m.tick == 6
}
expect {
    m = play(init(0), ["<", "v", "north", "fire", "help"])
    m.log == [1, 2, 0, 4] and m.notice == 7 and m.tick == 4
}

## Blocked moves and pump whiffs explain themselves (and still turn/tick).
expect {
    blocked = run(0, "0")
    whiff = run(0, "4")
    blocked.notice == 5 and blocked.px == start_x and blocked.py == 0 and blocked.face == up and
        whiff.notice == 6 and whiff.tick == 1 and Str.contains(view(whiff), "Pump reached nothing")
}

## Hint costs a tick plus 50 debt: at the start it points down the shortest digging
## route; with a burrower inflated in reach it says pump. The notice
## survives snapshot/restore.
expect {
    hinted = play(init(0), ["hint"])
    ready = play(run(0, "2211224"), ["[Hint]"])
    hinted.tick == 1 and hinted.log == [5] and hinted.notice == 12 and hinted.debt == 50 and hinted.hints == 1 and
        Str.contains(view(hinted), "HINT: dig down") and restore(snapshot(hinted)) == hinted and
        ready.notice == 14 and ready.tick == 8 and ready.lives == 3 and ready.debt == 50
}

## DANGER shows when a burrower is one open cell away; a lost life and a
## cleared level leave notices too.
expect {
    close = run(0, "11122212335")
    dead = run(0, "1112221233555555")
    cleared = run(6, "1222222224444000334444")
    danger(close) and Str.contains(view(close), "DANGER") and dead.notice == 17 and
        cleared.level == 2 and cleared.notice == 16 and cleared.score == 600
}

## Losing to completion: the death run repeated takes the last life at
## tick 49. Ended input is refused with a notice; [next] starts the
## eased cycle on the next seed and [reset] re-deals this seed/cycle.
expect {
    over = run(0, "1112221233555555111222123355555511122212335555551")
    over.phase == "over" and over.lives == 0 and over.tick == 49 and over.score == 0 and
        grade(over) == "F" and Str.contains(view(over), "Buttons: [next] [reset]") and
        Str.contains(view(over), "GRADE: F") and
        play(over, ["pump"]).tick == 49 and play(over, ["pump"]).notice == 4 and
        play(over, ["next"]) == { ..init_full(1, 0, 1, 0), notice: 23 } and
        play(over, ["reset"]) == { ..init_full(0, 0, 1, 25), notice: 23 }
}

## Rematch cycles escalate on a win: the same pop pays 100 more on
## cycle 2, reset preserves seed and cycle (salted, 25 debt), and a
## snapshot forged to an easier cycle
## (or an out-of-range notice) restores a fresh game.
expect {
    popped = run_at(0, 1, "2211224444")
    forged = Str.join_with(Str.split_on(snapshot(popped), "\"cycle\":1"), "\"cycle\":0")
    bad_notice = Str.join_with(Str.split_on(snapshot(popped), "\"notice\":0"), "\"notice\":99")
    popped.score == 350 and popped.cycle == 1 and restore(snapshot(popped)) == popped and
        play(popped, ["reset"]) == { ..init_full(0, 1, 1, 25), notice: 23 } and restore(forged) == init(0) and
        restore(bad_notice) == init(0)
}

## A legacy version-1 snapshot (no cycle/notice keys) still restores
## exactly, and cycle-3 burrowers chase every tick: the cycle-1 pop run
## gets the digger caught instead.
expect restore("{\"version\":1,\"seed\":0,\"tick\":10,\"score\":250,\"actions\":\"2211224444\"}") == run(0, "2211224444")
expect {
    m = run_at(0, 2, "2211224444")
    m.lives == 2 and m.score == 0 and m.notice == 6
}

## Junk is a loud ERROR and changes no gameplay state: the model is
## identical apart from the notice, mid-run debt included. Empty input,
## non-pointer JSON and off-field/middle clicks are junk too.
expect {
    m = play(run(0, "2211"), ["hint"])
    junk = update(m, 0, "xyzzy")
    junk == { ..m, notice: 1 } and Str.contains(view(junk), "ERROR: unknown command") and
        update(m, 0, "") == { ..m, notice: 1 } and
        update(m, 0, "{\"cap\":\"bogus\"}") == { ..m, notice: 1 } and
        update(m, 0, Pointer.click("middle", 1, 1)) == { ..m, notice: 1 } and
        update(m, 0, Pointer.click("primary", 40, 2)) == { ..m, notice: 1 }
}

## Buttons are verbatim and state-aware: undo appears only with a log,
## exhausted hint/undo drop off the row and error with no tick, and a
## finished run offers only [next] [reset].
expect {
    moved = run(0, "2")
    no_hints = { ..init(0), hints: 5 }
    no_undos = { ..moved, undos: 3 }
    Str.contains(view(moved), "Buttons: [left] [up] [down] [right] [pump] [wait] [hint] [undo] [quit] [reset]") and
        Str.contains(view(no_hints), "Buttons: [left] [up] [down] [right] [pump] [wait] [quit] [reset]") and
        !Str.contains(view(no_undos), "[undo]") and
        play(no_hints, ["hint"]) == { ..no_hints, notice: 20 } and
        play(no_undos, ["undo"]) == { ..no_undos, notice: 21 } and
        play(init(0), ["undo"]) == { ..init(0), notice: 21 }
}

## Undo is priced and capped: it replays all but the last action for
## 50 debt, and its snapshot restores exactly.
expect {
    undone = play(run(0, "22"), ["[Undo]"])
    undone.tick == 1 and undone.log == [2] and undone.py == 1 and undone.debt == 50 and
        undone.undos == 1 and undone.notice == 18 and restore(snapshot(undone)) == undone
}

## Debt survives reset, new and quit; re-deals are attempt-salted so
## the field is never the identical layout again.
expect {
    hinted = play(init(0), ["hint"])
    reset = play(hinted, ["reset"])
    shopped = play(hinted, ["new 3"])
    reset.debt == 75 and reset.attempt == 1 and reset.hints == 0 and reset.tick == 0 and
        rows_text(reset) != rows_text(init(0)) and restore(snapshot(reset)) == reset and
        shopped.seed == 3 and shopped.debt == 75 and shopped.attempt == 1 and
        rows_text(shopped) != rows_text(init(3))
}

## Quit forfeits: a loss at grade F plus 50 debt, snapshot/restore
## keeps the forfeit, next after the loss eases the cycle and keeps
## the debt, and a win's next escalates and settles the debt.
expect {
    quit_run = play({ ..run_at(0, 2, "22"), debt: 50, hints: 1 }, ["[Quit]"])
    eased = play(quit_run, ["next"])
    escalated = play({ ..init(0), phase: "won", cycle: 2, debt: 100, hints: 2 }, ["next"])
    quit_run.phase == "over" and quit_run.forfeit == 1 and quit_run.lives == 0 and
        quit_run.debt == 100 and grade(quit_run) == "F" and
        restore(snapshot(quit_run)) == quit_run and
        play(quit_run, ["undo"]).notice == 4 and play(quit_run, ["quit"]).notice == 4 and
        eased.cycle == 1 and eased.debt == 100 and eased.attempt == 1 and eased.phase == "play" and
        escalated.cycle == 3 and escalated.debt == 0 and escalated.attempt == 1
}

## Snapshot forgery bounds: inflated debt/hints/attempt, a tick that
## is not the action count, and a hint notice with no hint paid for
## all restore a fresh game; a fresh snapshot carries no additive keys.
expect {
    hinted = play(init(0), ["hint"])
    good = snapshot(hinted)
    big_debt = Str.join_with(Str.split_on(good, "\"debt\":50"), "\"debt\":999999")
    many_hints = Str.join_with(Str.split_on(good, "\"hints\":1"), "\"hints\":99")
    free_hint = Str.join_with(Str.split_on(good, ",\"debt\":50,\"hints\":1"), "")
    restore(good) == hinted and restore(big_debt) == init(0) and
        restore(many_hints) == init(0) and restore(free_hint) == init(0) and
        restore("{\"version\":1,\"seed\":0,\"tick\":99,\"score\":0,\"actions\":\"22\"}") == init(0) and
        !Str.contains(snapshot(init(0)), "debt") and !Str.contains(snapshot(init(0)), "attempt")
}

## Last-life DANGER warning, and net SCORE/GRADE lines in the view.
expect {
    last = { ..init(0), lives: 1 }
    danger(last) and Str.contains(view(last), "DANGER: last life") and
        Str.contains(view(play(init(0), ["hint"])), "SCORE: 0 (gross 0 - debt 50)")
}

# Pause uses pause/resume ONLY (preserving p = pump!), freezes time.tick, suppresses wants,
# renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    m0 = init(0)
    pumped = update(m0, 1, "p")
    paused = update(m0, 1, "pause")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":400,\"now\":400}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":400,\"now\":800}")
    !pumped.paused and pumped.tick == 1
    and paused.paused
    and wants(paused) == "{}"
    and after_tick.tick == paused.tick
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.tick == resumed.tick + 1
}

# Genuine in-loop endless progression: clearing level 3 advances to cycle 1 (wave 2) preserving score & lives with faster tick tempo.
expect {
    m0 = init(0)
    clearing_l3 = { ..m0, level: 3, score: 1200, lives: 3, enemies: [] }
    next_cycle = act(clearing_l3, 5)
    next_cycle.phase == "play"
    and next_cycle.cycle == 1
    and next_cycle.level == 1
    and next_cycle.score == 1200
    and next_cycle.lives == 3
    and Str.contains(wants(next_cycle), "time.tick:340")
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Regression (P4-I2): endless cycle > 9 and difficulty persist across snapshot/restore, and difficulty scales net_score & tick tempo.
expect {
    m_c12 = init_cycle(7, 12)
    m_hard = update(m_c12, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_hard.cycle == 12
        and r_hard.start_cycle == 12
        and r_hard.difficulty == "hard"
        and net_score({ ..m_hard, score: 200 }) == 300
        and Str.contains(wants(m_hard), "time.tick:240")
}

# Regression (P4-I3): non-zero score on hard/easy round-trips cleanly through restore(snapshot(m)) without double-scaling or wipe, and undo preserves difficulty & refused_caps.
expect {
    cmds = ["down", "down", "left", "left", "down", "down", "pump", "pump", "pump", "pump"]
    m_hard0 = update(init(0), 1, "difficulty hard")
    m_hard1 = List.fold(cmds, m_hard0, |acc, c| update(acc, 1, c))
    r_hard1 = restore(snapshot(m_hard1))
    m_easy0 = update(init(0), 1, "difficulty easy")
    m_easy1 = List.fold(cmds, m_easy0, |acc, c| update(acc, 1, c))
    r_easy1 = restore(snapshot(m_easy1))
    m_ref = update(m_hard1, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:400\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_undone = update(m_ref, 1, "undo")
    m_hard1.score == 250
        and r_hard1.score == 250
        and r_hard1.difficulty == "hard"
        and net_score(m_hard1) == 375
        and m_easy1.score == 250
        and r_easy1.score == 250
        and r_easy1.difficulty == "easy"
        and net_score(m_easy1) == 188
        and m_undone.difficulty == "hard"
        and OptionalCap.is_refused(m_undone.refused_caps, "time.tick")
}

