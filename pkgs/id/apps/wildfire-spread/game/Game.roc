# Wildfire Spread: hold a seeded forest fire back with firebreaks.
#
# Every square of the map has a fuel (rock, grass, brush or forest), a
# moisture level and an ignition threshold, all drawn from the seed. Each
# tick, every unburnt square takes heat from each burning neighbour: 30 from
# grass, 40 from brush and 50 from forest, plus 20 for each point of wind
# strength when the fire is running with the wind, or minus 15 when it is
# running into it. A square catches once its heat passes 20 plus its
# threshold plus 15 for each point of moisture, and then burns for 2, 3 or 4
# ticks by fuel. Heat never fades, so a square beside a long fire catches
# sooner or later. The fires start burning for 4 ticks.
#
# Your only tool is the firebreak: a cleared square that never burns. You
# have a budget of them, and crews won't clear a square within two squares
# of the flames. Breaks can be taken back only before the first tick. Save
# the target share of the burnable land by the time the fire is out.
#
# Buttons and typed words drive the same commands (case and brackets are
# ignored, unknown or extra-word input is rejected whole with a loud
# ERROR and no gameplay change). The Buttons row is state-aware: it lists
# only actions that are legal and useful right now, each label an exact
# command. Hint parks the cursor on the nearest legal ring square, costs
# 50 points and is capped at three per forest. Resetting after seeing the
# fire move (or after hints) charges crew debt that survives the reset,
# a level change and Next, so scouting a forest then replaying it clean
# is never free. Winning escalates a level, losing eases one. Every
# rejected input records a one-character tape token, so a restored
# snapshot shows the same notice the player saw; a tape stuffed with
# such tokens can still Step/Burn (the tokens trim away), so junk
# cannot lock the forest.
#
# Easy is 12 by 8 with one fire, 8 breaks and a 40% target, Normal 16 by 10
# with two fires, 12 breaks and 30%, and Hard 20 by 12 with three fires, 16
# breaks and 25%.
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

Land : { fuel : U64, damp : U64, threshold : U64 }
Model : {
    seed : U64, difficulty : U64, land : List(Land), wind : U64, strength : U64, fires : List(U64),
    state : List(U64), heat : List(U64), cursor : U64, breaks : U64, clock : U64, phase : Str, path : Str, note : Str, debt : U64,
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

missing : U64
missing = 9999

max_path : U64
max_path = 600

seed_count : U64
seed_count = 9000

max_debt : U64
max_debt = 600

cap_debt : U64 -> U64
cap_debt = |debt| if debt > max_debt { max_debt } else { debt }

## Square states: 0 unburnt, 1 to 4 ticks of burning left, 8 a firebreak,
## 9 ash.
firebreak : U64
firebreak = 8

ash : U64
ash = 9

## ---- the map -------------------------------------------------------------------

width : U64 -> U64
width = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 16 } else { 20 }

height : U64 -> U64
height = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 10 } else { 12 }

fire_count : U64 -> U64
fire_count = |difficulty| difficulty

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 12 } else { 16 }

target_share : U64 -> U64
target_share = |difficulty| if difficulty == 1 { 40 } else if difficulty == 2 { 30 } else { 25 }

emit : U64 -> U64
emit = |fuel| if fuel == 1 { 30 } else if fuel == 2 { 40 } else if fuel == 3 { 50 } else { 0 }

burn_time : U64 -> U64
burn_time = |fuel| if fuel == 1 { 2 } else if fuel == 2 { 3 } else { 4 }

Growing : { rng : U64, land : List(Land) }

grow : U64, Growing -> Growing
grow = |count, g|
    if List.len(g.land) >= count {
        g
    } else {
        f = Rng.park_miller_sample(g.rng, 10)
        d = Rng.park_miller_sample(f.rng, 3)
        t = Rng.park_miller_sample(d.rng, 60)
        fuel = if f.index == 0 { 0 } else if f.index < 4 { 1 } else if f.index < 7 { 2 } else { 3 }
        grow(count, { rng: t.rng, land: List.append(g.land, { fuel, damp: d.index, threshold: t.index }) })
    }

fuel_at : List(Land), U64 -> U64
fuel_at = |land, c| (List.get(land, c) ?? { fuel: 0, damp: 0, threshold: 0 }).fuel

Lighting : { rng : U64, fires : List(U64) }

light : U64, List(Land), Lighting -> Lighting
light = |difficulty, land, l|
    if List.len(l.fires) >= fire_count(difficulty) {
        l
    } else {
        w = width(difficulty)
        pick = Rng.park_miller_sample(l.rng, w * height(difficulty))
        c = pick.index
        x = c % w
        y = c / w
        ok = fuel_at(land, c) > 0 and x >= 2 and x + 2 < w and y >= 2 and y + 2 < height(difficulty) and !List.any(l.fires, |f| f == c)
        light(difficulty, land, { rng: pick.rng, fires: if ok { List.append(l.fires, c) } else { l.fires } })
    }

start_with : U64, U64, U64 -> Model
start_with = |seed, difficulty, debt| {
    s = seed % seed_count
    count = width(difficulty) * height(difficulty)
    grown = grow(count, { rng: s + 1, land: [] })
    wd = Rng.park_miller_sample(grown.rng, 4)
    ws = Rng.park_miller_sample(wd.rng, 2)
    lit = light(difficulty, grown.land, { rng: ws.rng, fires: [] })
    blank = List.repeat(0, count)
    {
        seed: s, difficulty, land: grown.land, wind: wd.index, strength: ws.index + 1, fires: lit.fires,
        state: List.map_with_index(blank, |_z, c| if List.any(lit.fires, |f| f == c) { 4 } else { 0 }),
        heat: blank, cursor: (height(difficulty) / 2) * width(difficulty) + width(difficulty) / 2,
        breaks: budget(difficulty), clock: 0, phase: "in_progress", path: "", note: "", debt: cap_debt(debt),
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| start_with(seed, difficulty, 0)

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the fire ------------------------------------------------------------------

burning : U64 -> Bool
burning = |s| s >= 1 and s <= 4

state_at : Model, U64 -> U64
state_at = |m, c| List.get(m.state, c) ?? 0

## The neighbour that spreads onto `c` in direction 0 north, 1 east, 2 south
## or 3 west.
source : Model, U64, U64 -> U64
source = |m, c, dir| {
    w = width(m.difficulty)
    x = c % w
    y = c / w
    if dir == 0 { if y + 1 < height(m.difficulty) { c + w } else { missing } }
    else if dir == 1 { if x > 0 { c - 1 } else { missing } }
    else if dir == 2 { if y > 0 { c - w } else { missing } }
    else if x + 1 < w { c + 1 } else { missing }
}

incoming : Model, U64 -> U64
incoming = |m, c|
    List.fold(RocList.indices(4), 0, |sum, dir| {
        q = source(m, c, dir)
        if q == missing or !burning(state_at(m, q)) {
            sum
        } else {
            base = emit(fuel_at(m.land, q))
            if dir == m.wind { sum + base + 20 * m.strength }
            else if dir == (m.wind + 2) % 4 { sum + base - 15 }
            else { sum + base }
        }
    })

tick : Model -> Model
tick = |m| {
    heat = List.map_with_index(m.heat, |hv, c| if state_at(m, c) == 0 and fuel_at(m.land, c) > 0 { hv + incoming(m, c) } else { hv })
    state = List.map_with_index(m.state, |s, c| {
        spot = List.get(m.land, c) ?? { fuel: 0, damp: 0, threshold: 0 }
        if burning(s) { if s == 1 { ash } else { s - 1 } }
        else if s == 0 and spot.fuel > 0 and (List.get(heat, c) ?? 0) > 20 + spot.threshold + 15 * spot.damp { burn_time(spot.fuel) }
        else { s }
    })
    { ..m, heat, state, clock: m.clock + 1 }
}

ablaze : Model -> Bool
ablaze = |m| List.any(m.state, burning)

burn_out : Model -> Model
burn_out = |m| if ablaze(m) { burn_out(tick(m)) } else { m }

burnable : Model -> U64
burnable = |m| List.count_if(m.land, |spot| spot.fuel > 0)

saved : Model -> U64
saved = |m| List.count_if(RocList.indices(List.len(m.state)), |c| state_at(m, c) == 0 and fuel_at(m.land, c) > 0)

burnt : Model -> U64
burnt = |m| List.count_if(m.state, |s| s == ash)

target : Model -> U64
target = |m| (burnable(m) * target_share(m.difficulty) + 99) / 100

settle : Model -> Model
settle = |m|
    if ablaze(m) { m }
    else if saved(m) >= target(m) { { ..m, phase: "won" } }
    else { { ..m, phase: "lost" } }

## ---- play ----------------------------------------------------------------------

## Crews keep two squares clear of the flames.
too_close : Model, U64 -> Bool
too_close = |m, c| {
    w = width(m.difficulty)
    x = c % w
    y = c / w
    List.any(RocList.indices(List.len(m.state)), |q| {
        qx = q % w
        qy = q / w
        burning(state_at(m, q)) and qx + 2 >= x and x + 2 >= qx and qy + 2 >= y and y + 2 >= qy
    })
}

## Rejected inputs still record a tape token, so restore replays the same
## notice. The token characters are not commands: typing one just shows
## its notice, and none of them can move, clear, step or reset anything.
token_note : Str -> Str
token_note = |token|
    if token == "!" { "ERROR: Unknown or empty command, nothing changed. Try Break, Step, Burn, Hint, Level, Next or Reset." }
    else if token == "@" { "ERROR: Edge of the forest, can't move that way." }
    else if token == "#" { "ERROR: Too close to the flames: crews won't clear within two squares." }
    else if token == "$" { "ERROR: Can't clear there: only unburnt grass, brush or forest." }
    else if token == "%" { "ERROR: Out of firebreaks: Step or Burn to let it play out." }
    else if token == "&" { "ERROR: Not now: Level is before tick 1, Next after the fire is out." }
    else if token == "*" { "ERROR: No hints left: three per forest, 50 pts each." }
    else if token == "~" { "NOTICE: Already on the hint square: Break to cut it." }
    else if token == "+" { "ERROR: Firebreaks lock once the fire ticks: can't take that back." }
    else if token == ":" { "ERROR: Tape full: Reset to retry this forest (debt carries)." }
    else { "NOTICE: Cut downwind first; breaks lock after tick 1, hints cost 50 pts and debt survives Reset." }

feedback : Model, Str -> Model
feedback = |m, token|
    if Str.count_utf8_bytes(m.path) >= max_path {
        { ..m, note: token_note(":") }
    } else {
        { ..m, note: token_note(token), path: "${m.path}${token}" }
    }

clear : Model -> Model
clear = |m| {
    c = m.cursor
    s = state_at(m, c)
    if s == firebreak and m.clock == 0 {
        left = m.breaks + 1
        { ..m, state: List.set(m.state, c, 0) ?? m.state, breaks: left, path: "${m.path}x", note: "Firebreak taken back: ${left.to_str()} left (only before tick 1)." }
    } else if s == firebreak { feedback(m, "+") }
    else if m.breaks == 0 { feedback(m, "%") }
    else if too_close(m, c) { feedback(m, "#") }
    else if s != 0 or fuel_at(m.land, c) == 0 { feedback(m, "$") }
    else {
        left = m.breaks - 1
        { ..m, state: List.set(m.state, c, firebreak) ?? m.state, breaks: left, path: "${m.path}x", note: "Firebreak cleared: ${left.to_str()} left. Step, Burn, or keep cutting." }
    }
}

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    moved =
        if key == "w" and y > 0 { m.cursor - w }
        else if key == "s" and y + 1 < height(m.difficulty) { m.cursor + w }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < w { m.cursor + 1 }
        else { missing }
    if moved == missing { feedback(m, "@") } else { { ..m, cursor: moved, path: "${m.path}${key}", note: "" } }
}

## Typed words and button labels are canonicalised whole: case, spaces,
## brackets, hyphens and underscores are ignored, so "[Break]", "BREAK"
## and "break" are one command, while "nextplease" is unknown whole and
## never decomposes into letters. "v" stays the level key, so the down
## button is labelled [Down], never [v].
canonical : Str -> Str
canonical = |raw| {
    bytes = List.fold(Str.to_utf8(raw), [], |acc, b| {
        if b == 32 or b == 9 or b == 91 or b == 93 or b == 45 or b == 95 { acc }
        else if b >= 65 and b <= 90 { List.append(acc, b + 32) }
        else { List.append(acc, b) }
    })
    Str.from_utf8(bytes) ?? ""
}

is_token : Str -> Bool
is_token = |key|
    key == "!" or key == "@" or key == "#" or key == "$" or key == "%"
    or key == "&" or key == "*" or key == "~" or key == "+" or key == "?" or key == ":"

command_of : Str -> Str
command_of = |key|
    if key == "w" or key == "up" or key == "north" or key == "^" { "w" }
    else if key == "a" or key == "left" or key == "west" or key == "<" { "a" }
    else if key == "s" or key == "down" or key == "south" { "s" }
    else if key == "d" or key == "right" or key == "east" or key == ">" { "d" }
    else if key == "x" or key == "break" or key == "clear" or key == "firebreak" or key == "cut" { "x" }
    else if key == "n" or key == "step" or key == "tick" or key == "wait" { "n" }
    else if key == "g" or key == "burn" or key == "go" or key == "burnout" { "g" }
    else if key == "h" or key == "hint" { "h" }
    else if key == "v" or key == "level" or key == "difficulty" { "v" }
    else if key == "restart" { "reset" }
    else if key == "help" { "?" }
    else { key }

hints_used : Model -> U64
hints_used = |m| List.count_if(Str.to_utf8(m.path), |b| b == 104)

## Hint parks the cursor on the legal break square nearest the flames
## (highest fuel first): the ring a crew would cut first. Tape token h,
## so a replay parks on the same square.
hint_cell : Model -> U64
hint_cell = |m| {
    w = width(m.difficulty)
    dist = |c| List.fold(RocList.indices(List.len(m.state)), 999, |best, q| {
        qx = q % w
        qy = q / w
        cx = c % w
        cy = c / w
        dx = if qx > cx { qx - cx } else { cx - qx }
        dy = if qy > cy { qy - cy } else { cy - qy }
        d = if dx > dy { dx } else { dy }
        if burning(state_at(m, q)) and d < best { d } else { best }
    })
    List.fold(RocList.indices(List.len(m.state)), missing, |best, c| {
        legal = state_at(m, c) == 0 and fuel_at(m.land, c) > 0 and !too_close(m, c)
        if !legal { best }
        else if best == missing { c }
        else if dist(c) < dist(best) { c }
        else if dist(c) == dist(best) and fuel_at(m.land, c) > fuel_at(m.land, best) { c }
        else { best }
    })
}

penalty : Model -> U64
penalty = |m| m.debt + 50 * hints_used(m)

## Grades are target-relative so every band is reachable at every level
## (S at 150% of target, not an unreachable 200%), losses still grade
## D/E/F by how close they came, and scout/hint debt caps the top bands:
## 75+ penalty caps at B, 150+ caps at C.
grade_for : U64, U64, Str, U64 -> Str
grade_for = |saved_count, target_count, phase, penalty_points|
    if phase == "won" {
        raw =
            if saved_count * 2 >= target_count * 3 { "S" }
            else if saved_count * 4 >= target_count * 5 { "A" }
            else if saved_count * 10 >= target_count * 11 { "B" }
            else { "C" }
        if penalty_points >= 150 and raw != "C" { "C" }
        else if penalty_points >= 75 and (raw == "S" or raw == "A") { "B" }
        else { raw }
    } else if phase == "lost" {
        if saved_count * 4 >= target_count * 3 { "D" }
        else if saved_count * 2 >= target_count { "E" }
        else { "F" }
    } else { "-" }

grade : Model -> Str
grade = |m| grade_for(saved(m), target(m), m.phase, penalty(m))

## A reset is free only before anything was scouted or spent: no tick,
## no break placed, no hint taken. Otherwise it charges 75 plus the
## hint bill, and the debt rides into the retry.
reset_fee : Model -> U64
reset_fee = |m|
    if m.phase == "in_progress" and m.clock == 0 and m.breaks == budget(m.difficulty) and hints_used(m) == 0 { 0 }
    else { 75 + 50 * hints_used(m) }

## Trailing rejection tokens carry no gameplay state, so a tape stuffed
## with junk can be trimmed to make room for Step/Burn: junk can never
## lock the forest. (A tape full of real moves still needs Reset.)
trim_tokens : Str -> Str
trim_tokens = |path| {
    bytes = Str.to_utf8(path)
    last = List.last(bytes) ?? 0
    if List.contains([33, 63, 64, 35, 36, 37, 38, 42, 126, 43, 58], last) {
        trim_tokens(Str.from_utf8(List.drop_last(bytes, 1)) ?? "")
    } else { path }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = command_of(canonical(raw))
    cell = hint_cell(m)
    if key == "" { feedback(m, "!") }
    else if key == "reset" { start_with(m.seed, m.difficulty, cap_debt(m.debt + reset_fee(m))) }
    else if key == "next" {
        ## Win escalates a level (and jumps the seed), loss eases a
        ## level: neither is a free reroll at the same difficulty, and
        ## crew debt carries either way.
        if m.phase == "won" {
            start_with(m.seed + 137, if m.difficulty < 3 { m.difficulty + 1 } else { 3 }, m.debt)
        } else if m.phase == "lost" {
            start_with(m.seed + 29, if m.difficulty > 1 { m.difficulty - 1 } else { 1 }, m.debt)
        } else { feedback(m, "&") }
    } else if is_token(key) { feedback(m, key) }
    else if key == "v" {
        ## Level is setup: any time before the first tick, even after
        ## moving, asking for help or mistyping. It keeps the seed, and
        ## the hint bill follows as debt so it cannot be cycled away.
        if m.clock == 0 and m.phase == "in_progress" { start_with(m.seed, 1 + m.difficulty % 3, cap_debt(m.debt + 50 * hints_used(m))) } else { feedback(m, "&") }
    } else if m.phase != "in_progress" { feedback(m, "&") }
    else if key == "n" or key == "g" {
        room = if Str.count_utf8_bytes(m.path) >= max_path { trim_tokens(m.path) } else { m.path }
        if Str.count_utf8_bytes(room) >= max_path { feedback(m, ":") }
        else if key == "n" {
            stepped = settle(tick({ ..m, path: "${room}n", note: "" }))
            if stepped.phase == "in_progress" {
                { ..stepped, note: "Tick ${stepped.clock.to_str()}: fire spreads. Saved ${saved(stepped).to_str()}, target ${target(stepped).to_str()}." }
            } else { stepped }
        } else { settle(burn_out({ ..m, path: "${room}g", note: "" })) }
    } else if Str.count_utf8_bytes(m.path) >= max_path { feedback(m, ":") }
    else if key == "h" {
        if m.breaks == 0 { feedback(m, "%") }
        else if hints_used(m) >= 3 { feedback(m, "*") }
        else if cell == missing { feedback(m, "&") }
        else if cell == m.cursor { feedback(m, "~") }
        else { { ..m, cursor: cell, path: "${m.path}h", note: "Hint (-50 pts): cursor on nearest legal ring square. Break to cut it." } }
    } else if key == "x" { clear(m) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { feedback(m, "!") }
}

wants : Model -> Str
wants = |_m| "{}"

## Live score while it burns: 10 a saved square, less 5 a burnt one. The
## fire out with the target met adds 500 a difficulty level (so farming
## Easy cannot match Hard) and 25 an unspent break, so a lean defence
## beats a maximal one. Each hint costs 50 and crew debt is deducted in
## every phase, so hinting or scouting then resetting is never free.
points : Model -> U64
points = |m| {
    base =
        if m.phase == "won" { 500 * m.difficulty + 10 * saved(m) + 25 * m.breaks }
        else if m.phase == "lost" { 10 * saved(m) }
        else if 10 * saved(m) > 5 * burnt(m) { 10 * saved(m) - 5 * burnt(m) }
        else { 0 }
    cost = penalty(m)
    if base > cost { base - cost } else { 0 }
}

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Rock o, grass , brush " forest T, fire *, ash . and firebreak =. The
## cursor is a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    s = state_at(m, c)
    fuel = fuel_at(m.land, c)
    mark = if c == m.cursor { ">" } else { " " }
    shown =
        if s == firebreak { "=" }
        else if burning(s) { "*" }
        else if s == ash { "." }
        else if fuel == 0 { "o" }
        else if fuel == 1 { "," }
        else if fuel == 2 { "\"" }
        else { "T" }
    "${mark}${shown}"
}

board : Model -> Str
board = |m| {
    w = width(m.difficulty)
    Str.join_with(List.map(RocList.indices(height(m.difficulty)), |y| Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

wind_heading : Model -> Str
wind_heading = |m| if m.wind == 0 { "north" } else if m.wind == 1 { "east" } else if m.wind == 2 { "south" } else { "west" }

wind_text : Model -> Str
wind_text = |m| {
    force = if m.strength == 1 { "light" } else { "strong" }
    "Wind ${force}, blowing ${wind_heading(m)}"
}

## The message line is worked out from the state (the recorded note wins),
## so a replay shows the same. GOAL and DANGER ride their own line in the
## view, so feedback can never mask them.
notice : Model -> Str
notice = |m|
    if m.note != "" { m.note }
    else if m.phase == "won" { "The fire is out and you saved ${saved(m).to_str()} squares! Grade ${grade(m)}. Next escalates a level." }
    else if m.phase == "lost" { "The fire is out, but only ${saved(m).to_str()} squares were saved (grade ${grade(m)}). Next eases a level, Reset retries with debt." }
    else if m.debt > 0 and m.clock == 0 and m.path == "" { "Crew debt ${m.debt.to_str()} pts carries over: scouting and hints are not free." }
    else if too_close(m, m.cursor) { "Too close to the flames: crews won't clear here." }
    else if m.breaks == 0 { "Out of breaks. N steps a tick, G lets it burn out." }
    else if m.clock == 0 { "Place firebreaks, then N steps a tick or G lets it burn." }
    else { "Breaks can't go within two squares of the flames." }

goal_line : Model -> Str
goal_line = |m| {
    goal = "GOAL: save at least ${target(m).to_str()} of ${burnable(m).to_str()} burnable squares."
    if m.phase == "won" { "${goal} DANGER: none, the fire is out (grade ${grade(m)})." }
    else if m.phase == "lost" { "${goal} DANGER: target missed, only ${saved(m).to_str()} saved (grade ${grade(m)})." }
    else if saved(m) < target(m) { "${goal} DANGER: only ${saved(m).to_str()} saved squares stand, below target." }
    else if saved(m) < target(m) + 10 { "${goal} DANGER: margin is only ${(saved(m) - target(m)).to_str()} squares and the wind blows ${wind_heading(m)}." }
    else { "${goal} DANGER: wind blows ${wind_heading(m)}; crews can't clear within two squares of the flames." }
}

can_clear : Model -> Bool
can_clear = |m|
    (state_at(m, m.cursor) == firebreak and m.clock == 0)
    or (m.breaks > 0 and state_at(m, m.cursor) == 0 and fuel_at(m.land, m.cursor) > 0 and !too_close(m, m.cursor))

can_hint : Model -> Bool
can_hint = |m| m.breaks > 0 and hints_used(m) < 3 and hint_cell(m) != missing and hint_cell(m) != m.cursor

add_if : List(Str), Bool, Str -> List(Str)
add_if = |list, wanted, label| if wanted { List.append(list, label) } else { list }

## State-aware buttons: every label is an exact command the parser
## accepts, and only legal/useful actions are listed. Next never shows
## mid-forest, Level never after tick 1, moves never into the edge,
## Break/Hint only when they would work, and a finished forest offers
## only Next/Reset/Help. A button-only player can win (move, Break,
## Burn, Next) and lose (Burn, Next).
buttons : Model -> Str
buttons = |m| {
    w = width(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    labels =
        if m.phase != "in_progress" { ["[Next]", "[Reset]", "[Help]"] }
        else if Str.count_utf8_bytes(m.path) >= max_path {
            if Str.count_utf8_bytes(trim_tokens(m.path)) < max_path { ["[Step]", "[Burn]", "[Reset]", "[Help]"] }
            else { ["[Reset]", "[Help]"] }
        }
        else {
            b1 = add_if([], y > 0, "[Up]")
            b2 = add_if(b1, x > 0, "[Left]")
            b3 = add_if(b2, y + 1 < height(m.difficulty), "[Down]")
            b4 = add_if(b3, x + 1 < w, "[Right]")
            b5 = add_if(b4, can_clear(m), "[Break]")
            b6 = List.append(List.append(b5, "[Step]"), "[Burn]")
            b7 = add_if(b6, can_hint(m), "[Hint]")
            b8 = add_if(b7, m.clock == 0, "[Level]")
            b9 = add_if(b8, m.path != "", "[Reset]")
            List.append(b9, "[Help]")
        }
    "Buttons: ${Str.join_with(labels, " ")}"
}

view : Model -> Str
view = |m| {
    debt_text = if m.debt > 0 { "  Debt ${m.debt.to_str()} pts" } else { "" }
    status = "Breaks left ${m.breaks.to_str()}  Saved ${saved(m).to_str()} of ${burnable(m).to_str()}  Target ${target(m).to_str()}  Burnt ${burnt(m).to_str()}${debt_text}"
    help_line = if m.phase != "in_progress" { "Next: win escalates, loss eases  Reset retries (debt carries)  Help" } else { "WASD/arrows move  X break  N step  G burn  H hint (-50)  V level (before tick 1)  Help" }
    "WILDFIRE  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${wind_text(m)}\n${board(m)}\n${status}\n${goal_line(m)}\n${notice(m)}\n${buttons(m)}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "wildfire-spread", title: "Wildfire Spread", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "saved", value: saved(m) }, { name: "burnt", value: burnt(m) }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Legacy WF1 snapshots (seed 0..89, no debt) keep their exact format
# and replay unchanged. Anything else (seed up to 8999, or crew debt)
# uses WF2:<seed>:<difficulty>:<debt>:<path>. Restore only accepts a
# canonical, in-bounds string whose replay re-snapshots to itself, so
# forged debt, out-of-range seeds and non-reproducing tapes fall back
# to init(0) instead of minting score or state.
snapshot : Model -> Str
snapshot = |m|
    if m.debt == 0 and m.seed <= 89 { Tape.write("WF1", m.seed, m.difficulty, m.path) }
    else { "WF2:${m.seed.to_str()}:${m.difficulty.to_str()}:${m.debt.to_str()}:${m.path}" }

tape_byte : U8 -> Bool
tape_byte = |b| List.contains([119, 97, 115, 100, 120, 110, 103, 104, 118, 33, 63, 64, 35, 36, 37, 38, 42, 126, 43, 58], b)

restore_wf2 : Str -> Model
restore_wf2 = |text| {
    parts = Str.split_on(text, ":")
    seed = U64.from_str(List.get(parts, 1) ?? "") ?? 999999
    difficulty = U64.from_str(List.get(parts, 2) ?? "") ?? 999999
    debt = U64.from_str(List.get(parts, 3) ?? "") ?? 999999
    path = List.get(parts, 4) ?? "?"
    valid =
        List.len(parts) == 5 and seed < seed_count and difficulty >= 1 and difficulty <= 3
        and debt <= max_debt and Str.count_utf8_bytes(path) <= max_path
        and List.all(Str.to_utf8(path), tape_byte)
    if !valid { init(0) }
    else {
        replayed = play(start_with(seed, difficulty, debt), path)
        if snapshot(replayed) == text { replayed } else { init(0) }
    }
}

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "WF2:") { restore_wf2(text) }
    else { Tape.replay(text, "WF1", { seeds: 90, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0) }

## ---- tests -------------------------------------------------------------------

route_zero : Str
route_zero = "aawwwwwxsxsxsxsxsxsxsxsxsxg"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and saved(out) == 59 and out.clock == 19 and points(out) == 1640 and out.breaks == 2 and restore(snapshot(out)) == out
}
expect init(0).wind == 2 and init(0).strength == 1 and init(0).fires == [41, 109] and burnable(init(0)) == 144 and target(init(0)) == 44
expect play(init(0), "g").phase == "lost" and saved(play(init(0), "g")) == 0 and play(init(0), "g").clock == 28
expect {
    easy = start(7, 1)
    easy.wind == 0 and easy.fires == [30] and burnable(easy) == 82 and target(easy) == 33 and easy.cursor == 54
    and play(easy, "g").phase == "lost" and saved(play(easy, "g")) == 5 and play(easy, "g").clock == 20
}
expect {
    hard = start(3, 3)
    hard.wind == 3 and hard.strength == 2 and hard.fires == [189, 65, 73] and target(hard) == 55
    and saved(play(hard, "g")) == 2 and burnt(play(hard, "g")) == 217 and play(hard, "g").clock == 28
}
expect play(init(0), "dwx").breaks == 12 and play(init(0), "dwx").path == "dw#" and Str.contains(play(init(0), "dwx").note, "Too close")
expect {
    toggled = play(init(0), "xxx")
    toggled.breaks == 11 and toggled.path == "xxx" and state_at(toggled, 88) == firebreak
}
expect Str.count_utf8_bytes(play(init(0), "nnnx").path) == 4 and play(init(0), "nnnx").breaks == 12 and play(init(0), "nnnx").note != "" and List.count_if(play(init(0), "nnnx").state, burning) == 9
expect play(init(0), "xnx").path == "xn+" and state_at(play(init(0), "xnx"), 88) == firebreak and Str.contains(play(init(0), "xnx").note, "lock")
expect {
    five = play(init(0), "nnnnn")
    burnt(five) == 8 and saved(five) == 122 and Str.contains(view(five), "\n \" T T \" , , T o>* * * , o . , T\n")
}
expect Str.contains(view(init(0)), "WILDFIRE  Normal  tick 0  1420 pts\nWind light, blowing south\n o \" o o \" T , \" \" T , , \" \" \" ,\n")
expect Str.contains(view(init(0)), "\nBreaks left 12  Saved 142 of 144  Target 44  Burnt 0\nGOAL: save at least 44 of 144 burnable squares. DANGER: wind blows south; crews can't clear within two squares of the flames.\nPlace firebreaks, then N steps a tick or G lets it burn.\nButtons: [Up] [Left] [Down] [Right] [Break] [Step] [Burn] [Hint] [Level] [Help]\nWASD/arrows move  X break  N step  G burn  H hint (-50)  V level (before tick 1)  Help")
expect Str.contains(view(play(init(0), route_zero)), "The fire is out and you saved 59 squares!") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1640")
expect play(init(0), "v").difficulty == 3 and play(init(0), "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
expect update(play(init(0), route_zero), 1, "reset").debt == 75 and update(play(init(0), route_zero), 1, "reset").seed == 0 and update(play(init(0), route_zero), 1, "x").phase == "won" and Str.contains(update(play(init(0), route_zero), 1, "x").note, "Not now") and init(9005) == init(5) and init(95).seed == 95
expect play(init(0), "wwwwwwwwww").cursor == 8 and play(init(0), "wwwwwwwwww").path == "wwwww@@@@@" and play(init(0), "ddddddddddd").cursor == 95 and play(init(0), "ddddddddddd").path == "ddddddd@@@@"
expect restore(snapshot(play(start(4, 1), "axnn"))) == play(start(4, 1), "axnn") and restore("${snapshot(play(init(0), "ax"))}q") == init(0)
expect restore("WF1104") == init(0) and restore("WF1002") == init(0) and restore("WF1") == init(0) and restore("bad") == init(0)
# Buttons/arrows, difficulty-keeping reset, next forest, live score.
expect update(init(0), 1, "Down").cursor == 104 and update(init(0), 1, "Down").difficulty == 2 and update(init(0), 1, "Down").path == "s"
expect update(init(0), 1, "up").path == "w" and update(init(0), 1, "left").path == "a"
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.seed == 137 and nxt.difficulty == 3 and nxt.phase == "in_progress" and update(init(0), 1, "next").path == "&" and update(init(0), 1, "next").seed == 0
}
expect points(play(init(0), "nnnnn")) > 0 and points(init(0)) == 1420

# Lane UB: word/button aliases, hint ring, next after a loss, grade.
expect update(init(0), 1, "break") == update(init(0), 1, "x")
    and update(init(0), 1, "step") == update(init(0), 1, "n")
    and update(init(0), 1, "burn") == update(init(0), 1, "g")
    and update(init(0), 1, "level").difficulty == 3
expect {
    hinted = update(init(0), 1, "hint")
    hinted.path == "h" and !too_close(hinted, hinted.cursor)
        and state_at(hinted, hinted.cursor) == 0 and fuel_at(hinted.land, hinted.cursor) > 0
        and restore(snapshot(hinted)) == hinted
        and update(hinted, 1, "break").breaks == 11
}
expect {
    lost = play(init(0), "g")
    lost.phase == "lost" and update(lost, 1, "next").seed == 29
        and update(lost, 1, "next").difficulty == 1
        and update(lost, 1, "next").phase == "in_progress"
        and Str.contains(view(lost), "Next eases a level")
        and grade(play(init(0), route_zero)) == "A"
}

# Lane WY: exact button labels, canonicalisation, feedback, hint cost/cap.
expect update(init(0), 1, "[Break]") == update(init(0), 1, "x")
    and update(init(0), 1, "BREAK") == update(init(0), 1, "x")
    and update(init(0), 1, "Step") == update(init(0), 1, "n")
    and Str.contains(update(init(0), 1, "Step").note, "Tick 1")
    and update(init(0), 1, "Burn").phase == "lost"
    and update(play(init(0), "d"), 1, "[RESET]") == init(0)
    and update(init(0), 1, "S") == update(init(0), 1, "Down")
    and update(init(0), 1, "^").path == "w" and update(init(0), 1, ">").path == "d"
expect {
    unknown = update(init(0), 1, "Banana")
    unknown.path == "!" and unknown.breaks == 12 and unknown.clock == 0 and unknown.cursor == 88
        and Str.contains(unknown.note, "Unknown command")
        and update(init(0), 1, "nextplease") == unknown
        and update(init(0), 1, "Breaks") == unknown
        and restore(snapshot(unknown)) == unknown
        and update(unknown, 1, "Level").difficulty == 3
}
expect {
    helped = update(init(0), 1, "help")
    helped.path == "?" and Str.contains(helped.note, "downwind")
        and restore(snapshot(helped)) == helped
        and update(init(0), 1, "Next").path == "&"
        and update(play(init(0), "g"), 1, "Next").seed == 29
}
expect {
    once = play(init(0), "h")
    twice = play(init(0), "hh")
    points(once) == 1370 and twice.path == "h~" and twice.cursor == once.cursor
        and points(twice) == 1370 and hints_used(twice) == 1
}
expect {
    capped = play(init(0), "hxhxhxh")
    capped.path == "hxhxhx*" and capped.breaks == 9 and hints_used(capped) == 3
        and points(capped) == 1240 and Str.contains(capped.note, "No hints left")
        and restore(snapshot(capped)) == capped
}
expect play(init(0), "aaaaaaaawwwwwx").path == "aaaaaaaawwwww$"
    and Str.contains(play(init(0), "aaaaaaaawwwwwx").note, "Can't clear there")
expect Str.contains(view(play(init(0), "g")), "GOAL: save at least 44 of 144 burnable squares. DANGER: target missed")
    and Str.contains(view(play(init(0), "g")), "Buttons: [Next] [Reset] [Help]")
    and Str.contains(view(play(init(0), "g")), "Next: win escalates, loss eases")

# Arcade-quarter second pass: state-aware buttons, debt, grades, junk, snapshots.
expect {
    labels = ["Left", "Left", "Up", "Up", "Up", "Up", "Up", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Down", "Break", "Burn"]
    won = List.fold(labels, init(0), |m, cmd| update(m, 1, cmd))
    won.phase == "won" and saved(won) == 59 and points(won) == 1640
        and update(won, 1, "Next").difficulty == 3
        and update(init(0), 1, "Burn").phase == "lost"
        and update(update(init(0), 1, "Burn"), 1, "Next").difficulty == 1
}
expect {
    corner = play(init(0), "aaaaaaaawwwww")
    !Str.contains(view(corner), "[Up]") and !Str.contains(view(corner), "[Left]")
        and Str.contains(view(corner), "[Down]") and !Str.contains(view(corner), "[Break]")
        and !Str.contains(view(play(init(0), "n")), "[Level]")
        and !Str.contains(view(play(init(0), "n")), "[Next]")
        and Str.contains(view(play(init(0), "n")), "[Reset]")
        and !Str.contains(view(play(init(0), "hxhxhxh")), "[Hint]")
        and !Str.contains(view(init(0)), "[Next]") and !Str.contains(view(init(0)), "[Reset]")
}
expect {
    scouted = update(play(init(0), "g"), 1, "reset")
    replayed = play(scouted, route_zero)
    scouted.debt == 75 and points(scouted) == 1345 and restore(snapshot(scouted)) == scouted
        and replayed.phase == "won" and points(replayed) == 1565 and grade(replayed) == "B"
        and update(play(init(0), "h"), 1, "reset").debt == 125
        and update(play(init(0), "h"), 1, "level").debt == 50
        and update(play(init(0), "d"), 1, "reset") == init(0)
}
expect grade_for(66, 44, "won", 0) == "S" and grade_for(55, 44, "won", 0) == "A"
    and grade_for(49, 44, "won", 0) == "B" and grade_for(44, 44, "won", 0) == "C"
    and grade_for(33, 44, "lost", 0) == "D" and grade_for(22, 44, "lost", 0) == "E"
    and grade_for(0, 44, "lost", 0) == "F" and grade_for(66, 44, "won", 75) == "B"
    and grade_for(66, 44, "won", 150) == "C" and grade_for(66, 44, "in_progress", 0) == "-"
expect {
    junk = update(init(0), 1, "break now")
    junk.path == "!" and junk.breaks == 12 and junk.clock == 0 and junk.cursor == 88
        and Str.contains(junk.note, "ERROR")
        and update(init(0), 1, "break step") == junk
        and update(init(0), 1, "") == junk
        and update(init(0), 1, "   ") == junk
        and update(junk, 1, "banana").path == "!!"
        and play(init(0), "??").path == "??"
        and points(play(init(0), "??")) == 1420
}
expect {
    stuffed = { ..init(0), path: Str.repeat("!?", 300) }
    burned = update(stuffed, 1, "Burn")
    Str.contains(view(stuffed), "Buttons: [Step] [Burn] [Reset] [Help]")
        and burned.phase == "lost" and burned.path == "g" and restore(snapshot(burned)) == burned
}
expect restore("WF1102") == init(0) and restore("WF1102ax") == play(init(0), "ax")
    and restore("WF2:137:3:0:g").phase == "lost" and snapshot(restore("WF2:137:3:0:g")) == "WF2:137:3:0:g"
    and restore("WF2:0:2:601:") == init(0) and restore("WF2:9000:2:0:") == init(0)
    and restore("WF2:0:2:0:") == init(0) and restore("WF2:137:3:0:z") == init(0)
    and restore("WF2:137:4:0:") == init(0) and restore("WF2:137:3:0:v") == init(0)
expect points({ ..init(0), phase: "won", difficulty: 1 }) == 2220
    and points({ ..init(0), phase: "won", difficulty: 3 }) == 3220
    and update(play(start(3, 3), "g"), 1, "next").difficulty == 2
    and update(play(start(7, 1), "g"), 1, "next").difficulty == 1
expect play(init(0), "ax").path == "a"
expect play(init(0), "ax").path == "a@"
expect play(init(0), "ax").path == "a~"
expect play(init(0), "ax").path == "a+"
expect play(init(0), "ax").path == "a$"
expect play(init(0), "ax").path == "a&"
expect play(init(0), "ax").path == "a*"
expect Str.count_utf8_bytes(play(init(0), "ax").path) == 1
expect Str.count_utf8_bytes(play(init(0), "ax").path) == 2

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "Unknown")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "unknown")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "Unrecognised")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "Unrecognized")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "not a command")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "ERROR")
}

expect {
    unknown = update(init(0), 1, "Banana")
    Str.contains(unknown.note, "Banana")
}