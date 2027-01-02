import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Twin-Stick Arena: move and fire independently in a closed room.
#
# The room is 18 by 10 cells inside its walls. Five fixed waves of
# chasers, spinners and spawners come through four doors, picked from the
# seed; hostages wait on seeded cells. The player moves one cell a tick
# and fires along a second direction from a pool of six projectiles,
# each flying two cells a tick. Chasers step toward the player every
# third tick, spinners bounce diagonally every second tick, and spawners
# sit still and release a chaser every 30 ticks, at most twelve each.
# Kills and rescues score times the multiplier; each rescue raises it,
# up to five, and a death resets it. On a death the chasers and spinners fall back through the
# doors and the player returns to the centre, shielded for 20 ticks.
#
# Everything follows the tick count and the seed in a fixed order, so the
# same seed and the same commands on the same ticks always replay alike.
#
# Goal: clear all five waves (then optionally continue into endless
# generated waves) without spending all five lives. The view always
# shows GOAL, DANGER and SCORE lines, both stick directions, the last
# event, and a state-aware Buttons row whose labels are themselves
# commands, verbatim: typing or tapping "Move Up", "Fire Left",
# "Hint", "Pause", "Retry" or "Help" (any case; brackets also parse)
# drives the same path as the single keys. Hint is capped and costs
# score debt that survives Retry and snapshot restore, so it cannot
# be farmed as a free oracle; junk input is a loud ERROR that
# changes nothing. Word directions (up/down/left/right, north/south/east/west
# and the diagonals) work bare, after "move"/"go", and after
# "fire"/"shoot"/"aim". Pause freezes the host clock; it is logged
# in the snapshot like a steer, so a paused game restores paused.

Bullet : { on : Bool, x : I64, y : I64, dx : I64, dy : I64 }

## `kind` is 0 for a chaser, 1 for a spinner and 2 for a spawner.
## For a spawner, `dx` counts how many chasers it has bred (max 12).
Enemy : { kind : U64, x : I64, y : I64, dx : I64, dy : I64, hp : U64 }

Cell : { x : I64, y : I64 }

Model : {
    seed : U64,
    rng : U64,
    ticks : U64,
    px : I64,
    py : I64,
    move : Str,
    fire : Str,
    cooldown : U64,
    bullets : List(Bullet),
    enemies : List(Enemy),
    queue : List(U64),
    hostages : List(Cell),
    wave : U64,
    phase : Str,
    pause : U64,
    score : U64,
    mult : U64,
    lives : U64,
    invuln : U64,
    kills : U64,
    rescued : U64,
    lost : U64,
    log : List(Str),
    outcome : Str,
    paused : Bool,
    notice : Str,
    hints : U64,
    hint_debt : U64,
    hint_paid : U64,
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
}

# --- rules -----------------------------------------------------------------

centre_x : I64
centre_x = 9

centre_y : I64
centre_y = 5

pool_size : U64
pool_size = 6

fire_delay : U64
fire_delay = 2

shield_ticks : U64
shield_ticks = 20

start_lives : U64
start_lives = 5

intermission_ticks : U64
intermission_ticks = 10

spawn_cap : U64
spawn_cap = 20

max_steps : U64
max_steps = 1000

## Hint is advice, not a free oracle: at most twelve per lineage
## (Retry does not refill them), each costing 250 points. The cost
## is paid from score on hand and then from future score gains, so
## the unpaid remainder is a debt carried across Retry and restore.
hint_cap : U64
hint_cap = 12

hint_cost : U64
hint_cost = 250

## Chasers, spinners, spawners and hostages for each wave.
waves : List({ chasers : U64, spinners : U64, spawners : U64, hostages : U64 })
waves = [
    { chasers: 6, spinners: 0, spawners: 0, hostages: 1 },
    { chasers: 8, spinners: 2, spawners: 0, hostages: 2 },
    { chasers: 8, spinners: 3, spawners: 1, hostages: 2 },
    { chasers: 10, spinners: 4, spawners: 1, hostages: 3 },
    { chasers: 12, spinners: 4, spawners: 2, hostages: 3 },
]

wave_count : U64
wave_count = List.len(waves)

## Past the five campaign waves the arena keeps dealing generated waves:
## more chasers and spinners, a third spawner, same hostage stakes.
plan_for_wave : U64 -> { chasers : U64, spinners : U64, spawners : U64, hostages : U64 }
plan_for_wave = |wave|
    match List.get(waves, wave - 1) {
        Ok(plan) => plan
        Err(_) => {
            extra = wave - wave_count
            # Capped growth: uncapped spawners would eventually fill
            # every placeable cell and placement would never finish.
            {
                chasers: if 12 + 2 * extra > 30 { 30 } else { 12 + 2 * extra },
                spinners: if 4 + extra > 12 { 12 } else { 4 + extra },
                spawners: if 2 + extra / 2 > 4 { 4 } else { 2 + extra / 2 },
                hostages: 3,
            }
        }
    }

## The interior cells next to the middle of each wall: north, east, south, west.
doors : List(Cell)
doors = [{ x: 9, y: 1 }, { x: 18, y: 5 }, { x: 9, y: 10 }, { x: 1, y: 5 }]

diagonals : List({ dx : I64, dy : I64 })
diagonals = [{ dx: 1, dy: 1 }, { dx: -1, dy: 1 }, { dx: -1, dy: -1 }, { dx: 1, dy: -1 }]

dir_names : List(Str)
dir_names = ["n", "ne", "e", "se", "s", "sw", "w", "nw", "stop"]

dir_of : Str -> { dx : I64, dy : I64, ok : Bool }
dir_of = |name| match name {
    "n" => { dx: 0, dy: -1, ok: Bool.True }
    "ne" => { dx: 1, dy: -1, ok: Bool.True }
    "e" => { dx: 1, dy: 0, ok: Bool.True }
    "se" => { dx: 1, dy: 1, ok: Bool.True }
    "s" => { dx: 0, dy: 1, ok: Bool.True }
    "sw" => { dx: -1, dy: 1, ok: Bool.True }
    "w" => { dx: -1, dy: 0, ok: Bool.True }
    "nw" => { dx: -1, dy: -1, ok: Bool.True }
    "stop" => { dx: 0, dy: 0, ok: Bool.True }
    _ => { dx: 0, dy: 0, ok: Bool.False }
}

name_of : I64, I64 -> Str
name_of = |dx, dy| List.fold(dir_names, "stop", |found, name| {
    d = dir_of(name)
    if found == "stop" and d.dx == dx and d.dy == dy { name } else { found }
})

value_of : U64 -> U64
value_of = |kind| if kind == 0 { 50 } else if kind == 1 { 100 } else { 250 }

inside : I64, I64 -> Bool
inside = |x, y| x >= 1 and x <= 18 and y >= 1 and y <= 10

sign : I64 -> I64
sign = |a| if a > 0 { 1 } else if a < 0 { -1 } else { 0 }

iabs : I64 -> I64
iabs = |a| if a < 0 { 0 - a } else { a }

finished : Model -> Bool
finished = |model| model.phase == "won" or model.phase == "over"

## Score grade. The five wave bonuses alone pay 15000, so a bare win
## plus unmultiplied kills is a C; rescues kept at a high
## multiplier are what earn an S.
grade : Model -> Str
grade = |model|
    if model.score >= 45000 {
        "S"
    } else if model.score >= 36000 {
        "A"
    } else if model.score >= 28000 {
        "B"
    } else if model.score >= 20000 {
        "C"
    } else if model.score >= 10000 {
        "D"
    } else if model.score >= 4000 {
        "E"
    } else {
        "F"
    }

dir_word : Str -> Str
dir_word = |name| match name {
    "n" => "up (north)"
    "ne" => "up-right (north-east)"
    "e" => "right (east)"
    "se" => "down-right (south-east)"
    "s" => "down (south)"
    "sw" => "down-left (south-west)"
    "w" => "left (west)"
    "nw" => "up-left (north-west)"
    _ => "stopped"
}

## Park-Miller MINSTD with rejection, so every index is equally likely.
sample : U64, U64 -> { rng : U64, index : U64 }
sample = |rng, range| {
    drawn = Rng.park_miller_draw(rng, range) ?? { state: rng, index: 0 }
    { rng: drawn.state, index: drawn.index }
}

## A seeded interior cell at least four cells from the player, off the
## doors and off every cell already taken this wave.
place : U64, I64, I64, List(Cell) -> { rng : U64, cell : Cell }
place = |rng, px, py, taken| {
    sx = sample(rng, 18)
    sy = sample(sx.rng, 10)
    x = 1 + sx.index.to_i64_wrap()
    y = 1 + sy.index.to_i64_wrap()
    far = iabs(x - px) >= 4 or iabs(y - py) >= 4
    on_door = List.any(doors, |d| d.x == x and d.y == y)
    used = List.any(taken, |c| c.x == x and c.y == y)
    if far and !on_door and !used {
        { rng: sy.rng, cell: { x, y } }
    } else {
        place(sy.rng, px, py, taken)
    }
}

## Hostages first, then spawners, then the door queue: a spinner every
## third place while both kinds remain.
setup : Model -> Model
setup = |model| {
    plan = plan_for_wave(model.wave)
    with_hostages = List.fold(RocList.indices(plan.hostages), { rng: model.rng, taken: [] }, |acc, _i| {
        placed = place(acc.rng, model.px, model.py, acc.taken)
        { rng: placed.rng, taken: List.append(acc.taken, placed.cell) }
    })
    with_spawners = List.fold(RocList.indices(plan.spawners), with_hostages, |acc, _i| {
        placed = place(acc.rng, model.px, model.py, acc.taken)
        { rng: placed.rng, taken: List.append(acc.taken, placed.cell) }
    })
    spawners = List.map(List.drop_first(with_spawners.taken, plan.hostages), |c| { kind: 2, x: c.x, y: c.y, dx: 0, dy: 0, hp: 3 })
    queue = List.fold(RocList.indices(plan.chasers + plan.spinners), { kinds: [], chasers: plan.chasers, spinners: plan.spinners }, |acc, i| {
        if acc.spinners > 0 and (i % 3 == 2 or acc.chasers == 0) {
            { ..acc, kinds: List.append(acc.kinds, 1), spinners: acc.spinners - 1 }
        } else {
            { ..acc, kinds: List.append(acc.kinds, 0), chasers: acc.chasers - 1 }
        }
    })
    {
        ..model,
        rng: with_spawners.rng,
        hostages: with_hostages.taken,
        enemies: List.concat(model.enemies, spawners),
        queue: queue.kinds,
        phase: "playing",
    }
}

init : U64 -> Model
init = |seed| setup({ difficulty: "normal", refused_caps: [],
    seed,
    rng: seed % 2147483646 + 1,
    ticks: 0,
    px: centre_x,
    py: centre_y,
    move: "stop",
    fire: "stop",
    cooldown: 0,
    bullets: List.repeat({ on: Bool.False, x: 0, y: 0, dx: 0, dy: 0 }, pool_size),
    enemies: [],
    queue: [],
    hostages: [],
    wave: 1,
    phase: "playing",
    pause: 0,
    score: 0,
    mult: 1,
    lives: start_lives,
    invuln: 0,
    kills: 0,
    rescued: 0,
    lost: 0,
    log: [],
    outcome: "",
    paused: Bool.False,
    notice: "Wave 1: enemies enter through the + doors. Rescue H, shoot c/s/S, clear 5 waves.",
    hints: 0,
    hint_debt: 0,
    hint_paid: 0,
})

## Every score gain pays outstanding hint debt first; `hint_paid`
## records how much of this run's gross gains went to debt, which is
## what lets a snapshot suffix replay the net score exactly.
earn : Model, U64 -> Model
earn = |model, amount| {
    pay = if amount < model.hint_debt { amount } else { model.hint_debt }
    { ..model, score: model.score + (amount - pay), hint_debt: model.hint_debt - pay, hint_paid: model.hint_paid + pay }
}

## Bullet `i` hits the first live enemy on its cell, in spawn order.
strike : Model, U64 -> Model
strike = |model, i| {
    bullet = List.get(model.bullets, i) ?? { on: Bool.False, x: 0, y: 0, dx: 0, dy: 0 }
    target = List.fold(RocList.indices(List.len(model.enemies)), Err(NotFound), |found, j| {
        when_found = match found {
            Ok(_) => found
            Err(_) => {
                e = List.get(model.enemies, j) ?? { kind: 0, x: 0, y: 0, dx: 0, dy: 0, hp: 0 }
                if e.hp > 0 and e.x == bullet.x and e.y == bullet.y { Ok(j) } else { found }
            }
        }
        when_found
    })
    if !bullet.on {
        model
    } else {
        match target {
            Err(_) => model
            Ok(j) => {
                e = List.get(model.enemies, j) ?? { kind: 0, x: 0, y: 0, dx: 0, dy: 0, hp: 1 }
                hp = e.hp - 1
                killed = hp == 0
                struck = {
                    ..model,
                    bullets: List.set(model.bullets, i, { ..bullet, on: Bool.False }) ?? model.bullets,
                    enemies: List.set(model.enemies, j, { ..e, hp }) ?? model.enemies,
                    kills: if killed { model.kills + 1 } else { model.kills },
                }
                if killed { earn(struck, value_of(e.kind) * model.mult) } else { struck }
            }
        }
    }
}

## One cell of flight for bullet `i`: off the room it is freed, else it
## may strike.
fly : Model, U64 -> Model
fly = |model, i| {
    bullet = List.get(model.bullets, i) ?? { on: Bool.False, x: 0, y: 0, dx: 0, dy: 0 }
    if !bullet.on {
        model
    } else {
        x = bullet.x + bullet.dx
        y = bullet.y + bullet.dy
        moved = { ..bullet, x, y, on: inside(x, y) }
        strike({ ..model, bullets: List.set(model.bullets, i, moved) ?? model.bullets }, i)
    }
}

fire_step : Model -> Model
fire_step = |model| {
    if model.cooldown > 0 {
        { ..model, cooldown: model.cooldown - 1 }
    } else if model.fire == "stop" {
        model
    } else {
        free = List.fold(RocList.indices(pool_size), Err(NoSlot), |found, i| match found {
            Ok(_) => found
            Err(_) => if (List.get(model.bullets, i) ?? { on: Bool.True, x: 0, y: 0, dx: 0, dy: 0 }).on { found } else { Ok(i) }
        })
        match free {
            Err(_) => model
            Ok(i) => {
                d = dir_of(model.fire)
                shot = { on: Bool.True, x: model.px, y: model.py, dx: d.dx, dy: d.dy }
                { ..model, bullets: List.set(model.bullets, i, shot) ?? model.bullets, cooldown: fire_delay }
            }
        }
    }
}

move_enemies : Model -> Model
move_enemies = |model| {
    alive = List.len(List.keep_if(model.enemies, |e| e.hp > 0))
    stepped = List.fold(model.enemies, { moved: [], born: [] }, |acc, e| {
        if e.hp == 0 {
            { ..acc, moved: List.append(acc.moved, e) }
        } else if e.kind == 0 {
            next = if model.ticks % 3 == 0 { { ..e, x: e.x + sign(model.px - e.x), y: e.y + sign(model.py - e.y) } } else { e }
            { ..acc, moved: List.append(acc.moved, next) }
        } else if e.kind == 1 {
            next = if model.ticks % 2 == 0 {
                dx = if inside(e.x + e.dx, 1) { e.dx } else { 0 - e.dx }
                dy = if inside(1, e.y + e.dy) { e.dy } else { 0 - e.dy }
                { ..e, x: e.x + dx, y: e.y + dy, dx, dy }
            } else {
                e
            }
            { ..acc, moved: List.append(acc.moved, next) }
        } else {
            # A spawner's dx counts its births: at most twelve, so
            # farming one spawner cannot stall a wave or inflate the
            # score forever - eventually it must be killed to clear.
            spawns = model.ticks % 30 == 0 and e.dx < 12 and alive + List.len(acc.born) < spawn_cap
            born = if spawns { List.append(acc.born, { kind: 0, x: e.x, y: e.y, dx: 0, dy: 0, hp: 1 }) } else { acc.born }
            { moved: List.append(acc.moved, if spawns { { ..e, dx: e.dx + 1 } } else { e }), born }
        }
    })
    { ..model, enemies: List.concat(stepped.moved, stepped.born) }
}

## Every fourth tick the next queued enemy enters through a seeded door.
release : Model -> Model
release = |model| match List.first(model.queue) {
    Err(_) => model
    Ok(kind) =>
        if model.ticks % 4 != 0 {
            model
        } else {
            door = sample(model.rng, 4)
            cell = List.get(doors, door.index) ?? { x: 1, y: 5 }
            spin = if kind == 1 { sample(door.rng, 4) } else { { rng: door.rng, index: 0 } }
            heading = if kind == 1 { List.get(diagonals, spin.index) ?? { dx: 1, dy: 1 } } else { { dx: 0, dy: 0 } }
            enemy = { kind, x: cell.x, y: cell.y, dx: heading.dx, dy: heading.dy, hp: if kind == 1 { 2 } else { 1 } }
            { ..model, rng: spin.rng, queue: List.drop_first(model.queue, 1), enemies: List.append(model.enemies, enemy) }
        }
}

## Chasers and spinners fall back through the doors; spawners stay.
die : Model -> Model
die = |model| {
    back = List.map(List.keep_if(model.enemies, |e| e.hp > 0 and e.kind != 2), |e| e.kind)
    {
        ..model,
        lives: model.lives - 1,
        mult: 1,
        px: centre_x,
        py: centre_y,
        invuln: shield_ticks,
        cooldown: 0,
        bullets: List.map(model.bullets, |b| { ..b, on: Bool.False }),
        queue: List.concat(back, model.queue),
        enemies: List.keep_if(model.enemies, |e| e.kind == 2),
        phase: if model.lives == 1 { "over" } else { model.phase },
    }
}

tick : Model -> Model
tick = |start| {
    if finished(start) or start.paused {
        start
    } else {
        counted = { ..start, ticks: start.ticks + 1 }
        resumed =
            if counted.phase != "intermission" {
                counted
            } else if counted.pause == 1 {
                setup({ ..counted, pause: 0, wave: counted.wave + 1 })
            } else {
                { ..counted, pause: counted.pause - 1 }
            }
        d = dir_of(resumed.move)
        px = if inside(resumed.px + d.dx, resumed.py) { resumed.px + d.dx } else { resumed.px }
        py = if inside(px, resumed.py + d.dy) { resumed.py + d.dy } else { resumed.py }
        found = List.len(List.keep_if(resumed.hostages, |h| h.x == px and h.y == py))
        rescued = List.fold(RocList.indices(found), { ..resumed, px, py, hostages: List.keep_if(resumed.hostages, |h| !(h.x == px and h.y == py)) }, |m, _i| { ..earn(m, 500 * m.mult), mult: if m.mult >= 5 { 5 } else { m.mult + 1 }, rescued: m.rescued + 1 })
        shielded = { ..rescued, invuln: if rescued.invuln > 0 { rescued.invuln - 1 } else { 0 } }
        fired = fire_step(shielded)
        after_flight = List.fold(RocList.indices(pool_size), fired, |m, i| fly(fly(m, i), i))
        arrived = if after_flight.phase == "playing" { release(move_enemies(after_flight)) } else { after_flight }
        struck = List.fold(RocList.indices(pool_size), arrived, |m, i| strike(m, i))
        taken = List.keep_if(struck.hostages, |h| List.any(struck.enemies, |e| e.hp > 0 and e.kind != 2 and e.x == h.x and e.y == h.y))
        guarded = { ..struck, hostages: List.keep_if(struck.hostages, |h| !List.any(taken, |t| t.x == h.x and t.y == h.y)), lost: struck.lost + List.len(taken) }
        touched = guarded.invuln == 0 and List.any(guarded.enemies, |e| e.hp > 0 and e.x == guarded.px and e.y == guarded.py)
        after = if touched { die(guarded) } else { guarded }
        cleared = { ..after, enemies: List.keep_if(after.enemies, |e| e.hp > 0) }
        result =
            if cleared.phase == "playing" and List.is_empty(cleared.queue) and List.is_empty(cleared.enemies) {
                bonus = earn(cleared, 1000 * cleared.wave)
                { ..bonus, phase: "intermission", pause: intermission_ticks }
            } else {
                cleared
            }
        # Feedback: name the most important thing this tick did, and
        # keep it on screen until the next event replaces it. Every
        # branch is a pure function of the tick, so snapshot replay
        # reproduces the same notice.
        notice =
            if result.phase == "won" and start.phase != "won" {
                "Wave ${wave_count.to_str()} cleared (+${(1000 * wave_count).to_str()}) - you win! Grade ${grade(result)}."
            } else if result.phase == "over" and start.phase != "over" {
                "Caught with no lives left - game over on wave ${result.wave.to_str()}. Grade ${grade(result)}. Retry restarts this seed."
            } else if result.phase == "intermission" and start.phase == "playing" {
                "Wave ${result.wave.to_str()} cleared (+${(1000 * result.wave).to_str()})! Next wave in ${intermission_ticks.to_str()} ticks - Next skips the wait."
            } else if result.phase == "playing" and start.phase == "intermission" {
                "Wave ${result.wave.to_str()} - enemies incoming through the + doors!"
            } else if result.lives < start.lives {
                "Caught! Life lost (${result.lives.to_str()} left), multiplier reset to x1, shielded for ${shield_ticks.to_str()} ticks at the centre."
            } else if result.lost > start.lost {
                "A hostage was taken! Rescue H before a chaser or spinner reaches it."
            } else if result.rescued > start.rescued {
                "Hostage rescued! Multiplier now x${result.mult.to_str()} - kills and rescues pay x${result.mult.to_str()}."
            } else if result.kills > start.kills {
                "Kill! Score ${result.score.to_str()} (x${result.mult.to_str()}). ${List.len(result.enemies).to_str()} in the room, ${List.len(result.queue).to_str()} queued."
            } else {
                start.notice
            }
        { ..result, notice }
    }
}

advance : Model, U64 -> Model
advance = |model, count| List.fold(RocList.indices(count), model, |m, _i| tick(m))

## Set the move ("m") or fire ("f") direction, logging each change for
## the snapshot.
steer : Model, Str, Str -> Model
steer = |model, kind, dir| {
    current = if kind == "m" { model.move } else { model.fire }
    if current == dir {
        model
    } else {
        logged = List.append(model.log, "${model.ticks.to_str()}:${kind}:${dir}")
        if kind == "m" { { ..model, move: dir, log: logged } } else { { ..model, fire: dir, log: logged } }
    }
}

## Single keys: q w e / a s d / z x c move in all eight directions
## (s or x stops); 7 8 9 / 4 5 6 / 1 2 3 fire the same way (5 or o
## holds fire), with i j k l as the cardinal fire cluster. A twin-stick
## game must be playable diagonally from the keyboard alone.
shortcut : Str -> { kind : Str, dir : Str }
shortcut = |key| match key {
    "q" => { kind: "m", dir: "nw" }
    "w" => { kind: "m", dir: "n" }
    "e" => { kind: "m", dir: "ne" }
    "a" => { kind: "m", dir: "w" }
    "s" => { kind: "m", dir: "stop" }
    "d" => { kind: "m", dir: "e" }
    "z" => { kind: "m", dir: "sw" }
    "x" => { kind: "m", dir: "stop" }
    "c" => { kind: "m", dir: "se" }
    "7" => { kind: "f", dir: "nw" }
    "8" => { kind: "f", dir: "n" }
    "9" => { kind: "f", dir: "ne" }
    "4" => { kind: "f", dir: "w" }
    "5" => { kind: "f", dir: "stop" }
    "6" => { kind: "f", dir: "e" }
    "1" => { kind: "f", dir: "sw" }
    "2" => { kind: "f", dir: "s" }
    "3" => { kind: "f", dir: "se" }
    "i" => { kind: "f", dir: "n" }
    "j" => { kind: "f", dir: "w" }
    "k" => { kind: "f", dir: "s" }
    "l" => { kind: "f", dir: "e" }
    "o" => { kind: "f", dir: "stop" }
    _ => { kind: "", dir: "" }
}

## Command text is case-insensitive and button labels parse verbatim:
## brackets are stripped, hyphens/underscores become spaces, and runs
## of spaces collapse, so "[Move Up]", "MOVE-UP" and "move  up" are
## the same command. JSON host events bypass this (see update).
normalize : Str -> Str
normalize = |text| {
    lowered = RocText.lowercase(RocText.trim(text))
    bytes = List.keep_if(List.map(Str.to_utf8(lowered), |b| if b == 45 or b == 95 { 32 } else { b }), |b| b != 91 and b != 93)
    plain = match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => lowered
    }
    Str.join_with(List.keep_if(Str.split_on(plain, " "), |word| word != ""), " ")
}

## Word directions, joined without spaces so "north east",
## "north-east" and "northeast" all land here as "northeast".
## Returns "" for anything that is not a direction.
dir_alias : Str -> Str
dir_alias = |word|
    if word == "n" or word == "north" or word == "up" or word == "u" {
        "n"
    } else if word == "ne" or word == "northeast" or word == "upright" {
        "ne"
    } else if word == "e" or word == "east" or word == "right" {
        "e"
    } else if word == "se" or word == "southeast" or word == "downright" {
        "se"
    } else if word == "s" or word == "south" or word == "down" {
        "s"
    } else if word == "sw" or word == "southwest" or word == "downleft" {
        "sw"
    } else if word == "w" or word == "west" or word == "left" {
        "w"
    } else if word == "nw" or word == "northwest" or word == "upleft" {
        "nw"
    } else if word == "stop" or word == "halt" or word == "stay" or word == "still" or word == "hold" {
        "stop"
    } else {
        ""
    }

parse_steer : Str -> { kind : Str, dir : Str }
parse_steer = |text| {
    key = shortcut(text)
    tokens = Str.split_on(text, " ")
    first = List.get(tokens, 0) ?? ""
    rest = Str.join_with(List.drop_first(tokens, 1), "")
    rest_dir = dir_alias(rest)
    bare_dir = dir_alias(Str.join_with(tokens, ""))
    if key.kind != "" {
        key
    } else if (first == "move" or first == "go" or first == "walk" or first == "run" or first == "step") and rest_dir != "" {
        { kind: "m", dir: rest_dir }
    } else if (first == "fire" or first == "shoot" or first == "aim") and rest_dir != "" {
        { kind: "f", dir: rest_dir }
    } else if text == "hold fire" or text == "hold" {
        { kind: "f", dir: "stop" }
    } else if bare_dir != "" {
        { kind: "m", dir: bare_dir }
    } else {
        { kind: "", dir: "" }
    }
}

## Pause is logged like a steer ("<tick>:p:on|off") so snapshots
## restore a paused game paused; a redundant pause logs nothing.
set_paused : Model, Bool -> Model
set_paused = |model, paused| {
    if model.paused == paused {
        model
    } else {
        word = if paused { "on" } else { "off" }
        { ..model, paused, log: List.append(model.log, "${model.ticks.to_str()}:p:${word}") }
    }
}

ended : Model -> Str
ended = |model| if model.phase == "won" { "won" } else if model.phase == "over" { "game_over" } else { "ticked" }

## Winning is not the end of the quarter: continue banks an extra life
## (max nine) and deals generated wave 6, escalating from there. The
## continue is logged like a steer so snapshots replay it.
continue_run : Model -> Model
continue_run = |model| {
    logged = List.append(model.log, "${model.ticks.to_str()}:c:go")
    setup({
        ..model,
        wave: wave_count + 1,
        lives: if model.lives < 9 { model.lives + 1 } else { model.lives },
        enemies: [],
        queue: [],
        hostages: [],
        bullets: List.map(model.bullets, |b| { ..b, on: Bool.False }),
        invuln: shield_ticks,
        log: logged,
        outcome: "continued",
        paused: Bool.False,
        notice: "Endless wave ${(wave_count + 1).to_str()} - extra life banked, waves keep growing. Beat your grade!",
    })
}

## One capped, paid hint. Paid from score on hand first; the rest
## becomes debt against future gains (see `earn`).
use_hint : Model -> Model
use_hint = |model|
    if model.hints >= hint_cap {
        { ..model, outcome: "hint_capped" }
    } else {
        pay = if model.score < hint_cost { model.score } else { hint_cost }
        {
            ..model,
            hints: model.hints + 1,
            score: model.score - pay,
            hint_debt: model.hint_debt + (hint_cost - pay),
            hint_paid: model.hint_paid + pay,
            outcome: "hint",
        }
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, notice: "Difficulty: ${d}" }
                Err(_) => m_cap
            }
        } else {
            next = { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
            if next.score > m_cap.score and m_cap.difficulty != "normal" {
                delta = next.score - m_cap.score
                { ..next, score: m_cap.score + Cohort.difficulty_score_bonus(delta, m_cap.difficulty) }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    raw = RocText.trim(ev)
    text = normalize(raw)
    steering = parse_steer(text)
    tokens = Str.split_on(text, " ")
    first = List.get(tokens, 0) ?? ""
    if Str.starts_with(raw, "{") {
        # Host JSON events keep their original case ("Tick").
        match RocJson.decode(raw) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "Tick" {
                    stepped = advance(model, 1)
                    { ..stepped, outcome: if model.paused { "paused" } else { ended(stepped) } }
                } else {
                    { ..model, outcome: "refused" }
                }

            Err(_) => { ..model, outcome: "refused" }
        }
    } else if text == "help" or text == "?" or text == "commands" or text == "controls" or text == "how to play" {
        { ..model, outcome: "help" }
    } else if text == "hint" or text == "tip" or text == "advice" or text == "move" or text == "fire" or text == "shoot" or text == "aim" or text == "go" {
        use_hint(model)
    } else if text == "retry" or text == "restart" or text == "reset" or text == "again" or text == "play again" or text == "new game" {
        # Retry restarts the seed but does not refill hints or
        # forgive hint debt: reset farming cannot erase either.
        { ..init(model.seed), hints: model.hints, hint_debt: model.hint_debt, outcome: "reset" }
    } else if text == "pause" {
        if finished(model) {
            { ..model, outcome: "finished" }
        } else {
            { ..set_paused(model, Bool.True), outcome: "paused" }
        }
    } else if text == "resume" or text == "unpause" or text == "play" {
        if finished(model) {
            { ..model, outcome: "finished" }
        } else {
            { ..set_paused(model, Bool.False), outcome: "resumed" }
        }
    } else if model.phase == "won" and (text == "continue" or text == "c" or text == "endless" or text == "keep going" or text == "next" or text == "next wave") {
        continue_run(model)
    } else if text == "continue" or text == "endless" or text == "keep going" {
        { ..model, outcome: "continue_unavailable" }
    } else if text == "next" or text == "next wave" or text == "skip" {
        if model.phase == "intermission" and !model.paused {
            # Skipping the wait only spends ticks, so the snapshot
            # (seed, tick count, steer log) still replays it exactly.
            stepped = advance(model, model.pause)
            { ..stepped, outcome: "next_wave" }
        } else if model.paused {
            { ..model, outcome: "paused" }
        } else {
            { ..model, outcome: "next_unavailable" }
        }
    } else if steering.kind != "" {
        if finished(model) {
            { ..model, outcome: "finished" }
        } else {
            steered = steer(model, steering.kind, steering.dir)
            outcome = if steering.kind == "m" { if steering.dir == "stop" { "stopped" } else { "moving" } } else if steering.dir == "stop" { "holding" } else { "firing" }
            { ..steered, outcome }
        }
    } else if text == "tick" or text == "wait" or text == "advance" {
        stepped = advance(model, 1)
        { ..stepped, outcome: if model.paused { "paused" } else { ended(stepped) } }
    } else if (first == "step" or first == "advance" or first == "wait") and List.len(tokens) == 2 {
        count = digits(Str.to_utf8(List.get(tokens, 1) ?? ""), 7)
        if count.ok and count.value >= 1 and count.value <= max_steps {
            stepped = advance(model, count.value)
            { ..stepped, outcome: if model.paused { "paused" } else { ended(stepped) } }
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        { ..model, outcome: "refused" }
    }
}

# --- view ------------------------------------------------------------------

glyph : Model, I64, I64 -> Str
glyph = |model, x, y| {
    door_wall = (x == 9 and (y == 0 or y == 11)) or (y == 5 and (x == 0 or x == 19))
    enemy = List.fold(model.enemies, "", |found, e| if found == "" and e.hp > 0 and e.x == x and e.y == y { List.get(["c", "s", "S"], e.kind) ?? "?" } else { found })
    if door_wall {
        "+"
    } else if !inside(x, y) {
        "#"
    } else if x == model.px and y == model.py {
        "@"
    } else if enemy != "" {
        enemy
    } else if List.any(model.bullets, |b| b.on and b.x == x and b.y == y) {
        "o"
    } else if List.any(model.hostages, |h| h.x == x and h.y == y) {
        "H"
    } else {
        "."
    }
}

enemy_near : Model, I64 -> Bool
enemy_near = |model, dist| List.any(model.enemies, |e| e.hp > 0 and iabs(e.x - model.px) <= dist and iabs(e.y - model.py) <= dist)

## Live danger warnings, recomputed every view so they can never go
## stale: a touching enemy, a threatened hostage, the last life, a
## breeding spawner.
danger : Model -> Str
danger = |model| {
    threatened = List.any(model.hostages, |h| List.any(model.enemies, |e| e.hp > 0 and e.kind != 2 and iabs(e.x - h.x) <= 2 and iabs(e.y - h.y) <= 2))
    spawner = List.any(model.enemies, |e| e.hp > 0 and e.kind == 2)
    parts1 =
        if finished(model) {
            []
        } else if enemy_near(model, 1) and model.invuln == 0 {
            ["an enemy is beside you - move away and fire at it!"]
        } else if enemy_near(model, 1) {
            ["Shield holds for ${model.invuln.to_str()} more ticks, but an enemy is beside you."]
        } else if enemy_near(model, 2) {
            ["an enemy is closing in."]
        } else {
            []
        }
    parts2 = if threatened and !finished(model) { List.append(parts1, "a hostage is threatened - reach H before the enemy does.") } else { parts1 }
    parts3 = if model.lives == 1 and !finished(model) { List.append(parts2, "Last life!") } else { parts2 }
    parts4 = if spawner and !finished(model) { List.append(parts3, "A spawner S breeds a chaser every 30 ticks - kill it (3 hits).") } else { parts3 }
    Str.join_with(parts4, " ")
}

## Direction (as a dir name) of the nearest live enemy / hostage.
nearest_enemy_dir : Model -> Str
nearest_enemy_dir = |model| {
    best = List.fold(model.enemies, { dist: 99, dir: "stop" }, |acc, e| {
        dist = if iabs(e.x - model.px) > iabs(e.y - model.py) { iabs(e.x - model.px) } else { iabs(e.y - model.py) }
        if e.hp > 0 and dist < acc.dist { { dist, dir: name_of(sign(e.x - model.px), sign(e.y - model.py)) } } else { acc }
    })
    best.dir
}

nearest_hostage_dir : Model -> Str
nearest_hostage_dir = |model| {
    best = List.fold(model.hostages, { dist: 99, dir: "stop" }, |acc, h| {
        dist = if iabs(h.x - model.px) > iabs(h.y - model.py) { iabs(h.x - model.px) } else { iabs(h.y - model.py) }
        if dist < acc.dist { { dist, dir: name_of(sign(h.x - model.px), sign(h.y - model.py)) } } else { acc }
    })
    best.dir
}

hint_text : Model -> Str
hint_text = |model|
    if model.phase == "won" {
        "Hint: Continue banks an extra life and deals endless wave ${(wave_count + 1).to_str()}; Retry replays this seed for a better grade (S is 45000)."
    } else if model.phase == "over" {
        "Hint: Retry restarts this seed. Rescue hostages early to raise the multiplier, and never stand still - chasers home in every third tick."
    } else if model.paused {
        "Hint: paused, clock frozen. Set Move and Fire now, then Resume - both sticks stay set until you change them."
    } else if model.phase == "intermission" {
        plan = plan_for_wave(model.wave + 1)
        "Hint: Next skips the wait. Wave ${(model.wave + 1).to_str()} brings ${plan.chasers.to_str()} chasers, ${plan.spinners.to_str()} spinners and ${plan.spawners.to_str()} spawners - take the centre and watch the + doors."
    } else if enemy_near(model, 1) {
        "Hint: the nearest enemy is ${dir_word(nearest_enemy_dir(model))} of you - Fire that way and Move the opposite way; a touch costs a life and resets the multiplier."
    } else if !List.is_empty(model.hostages) {
        "Hint: the nearest hostage H is ${dir_word(nearest_hostage_dir(model))} - reach it to score 500 x${model.mult.to_str()} and raise the multiplier, while firing at the nearest enemy (${dir_word(nearest_enemy_dir(model))})."
    } else if List.any(model.enemies, |e| e.hp > 0 and e.kind == 2) {
        "Hint: kill the spawner S first (3 hits, 250 x${model.mult.to_str()}) before it breeds more chasers, then mop up."
    } else if !List.is_empty(model.queue) {
        "Hint: ${List.len(model.queue).to_str()} enemies are still queued at the + doors. Keep moving in a loop and fire ${dir_word(nearest_enemy_dir(model))} at the nearest enemy."
    } else {
        "Hint: finish the enemies left in the room to clear the wave and bank the ${(1000 * model.wave).to_str()} wave bonus."
    }

help_text : Str
help_text = Str.join_with(
    [
        "Help: clear all ${wave_count.to_str()} waves to win; a touch costs one of five lives. After a win, Continue deals endless growing waves.",
        "Move: the Buttons row (Move Up | Move Down | Move Left | Move Right, diagonals like Move NE), bare words (up, north, left), move/go <dir>, or q w e / a s d / z x c. Note s and x stop - south is Move Down.",
        "Fire: Fire Up and friends, fire/shoot/aim <dir>, or 7 8 9 / 4 5 6 / 1 2 3 and i j k l. Hold Fire (5 or o) stops firing. Both sticks stay set until changed; you move one cell a tick and fire every third tick.",
        "Score: chaser c 50, spinner s 100 (2 hits), spawner S 250 (3 hits, breeds at most 12 chasers), rescue H 500, wave bonus 1000 x wave. Kills and rescues pay times the multiplier; a rescue raises it (max x5), a death resets it to x1. Grades: C 20000, B 28000, A 36000, S 45000.",
        "Pause freezes the clock (Resume restarts it); Hint advises but is capped at 12 per lineage and costs 250 points of debt that Retry does not refill or forgive; Retry restarts this seed; Next skips the intermission; Tick and step N (up to 1000) advance by hand. Commands ignore case and brackets; unknown commands are an ERROR and change nothing.",
    ],
    "\n",
)

## One-off feedback for the last command, driven by the outcome.
feedback : Model -> Str
feedback = |model| match model.outcome {
    "help" => help_text
    "hint" => "${hint_text(model)} Hint ${model.hints.to_str()}/${hint_cap.to_str()} used, cost ${hint_cost.to_str()} (debt ${model.hint_debt.to_str()} still owed)."
    "hint_capped" => "ERROR: hint limit reached (${hint_cap.to_str()}) - no more hints, and Retry does not refill them. Nothing changed."
    "refused" => "ERROR: unknown command - nothing changed. Try Help, Move Up, Fire Left, Pause or Retry."
    "finished" => if model.phase == "won" { "That run is won - Continue for endless waves or Retry for a better grade." } else { "That run is over - Retry restarts this seed." }
    "continue_unavailable" => "Continue unlocks only after clearing wave ${wave_count.to_str()} - clear this wave first."
    "next_unavailable" => "Next only skips the intermission between waves (or continues after a win)."
    "paused" => if model.paused { "Paused - clock frozen. Set Move/Fire, then Resume." } else { "" }
    "resumed" => "Resumed."
    "reset" => if model.hint_debt > 0 or model.hints > 0 { "New run, same seed. Hints used ${model.hints.to_str()}/${hint_cap.to_str()} and hint debt ${model.hint_debt.to_str()} carry over. Goal: clear ${wave_count.to_str()} waves." } else { "New run, same seed. Goal: clear ${wave_count.to_str()} waves." }
    _ => ""
}

## Every label shown here parses verbatim as a command in the state
## it is shown in; Hint disappears once its cap is spent and Tick
## only shows while the clock can actually advance.
buttons : Model -> List(Str)
buttons = |model| {
    move_row = "Buttons: Move NW | Move Up | Move NE | Move Left | Stop | Move Right | Move SW | Move Down | Move SE"
    fire_row = "Buttons: Fire NW | Fire Up | Fire NE | Fire Left | Hold Fire | Fire Right | Fire SW | Fire Down | Fire SE"
    hint_part = if model.hints >= hint_cap { "" } else { " | Hint" }
    if model.phase == "won" {
        ["Buttons: Continue | Retry${hint_part} | Help"]
    } else if model.phase == "over" {
        ["Buttons: Retry${hint_part} | Help"]
    } else if model.paused {
        [move_row, "${fire_row}${hint_part} | Resume | Retry | Help"]
    } else if model.phase == "intermission" {
        [move_row, "${fire_row} | Next | Tick${hint_part} | Pause | Retry | Help"]
    } else {
        [move_row, "${fire_row} | Tick${hint_part} | Pause | Retry | Help"]
    }
}

status : Model -> Str
status = |model| match model.phase {
    "won" => "YOU WIN - all ${wave_count.to_str()} waves cleared! Final score ${model.score.to_str()}, grade ${grade(model)} (kills ${model.kills.to_str()}, rescued ${model.rescued.to_str()}, lost ${model.lost.to_str()}). Continue for endless waves or Retry."
    "over" => "GAME OVER on wave ${model.wave.to_str()}. Final score ${model.score.to_str()}, grade ${grade(model)} (kills ${model.kills.to_str()}, rescued ${model.rescued.to_str()}, lost ${model.lost.to_str()}). Retry restarts this seed."
    "intermission" => {
        plan = plan_for_wave(model.wave + 1)
        "Wave ${model.wave.to_str()} cleared. Next: wave ${(model.wave + 1).to_str()} with ${plan.chasers.to_str()} chasers, ${plan.spinners.to_str()} spinners, ${plan.spawners.to_str()} spawners, ${plan.hostages.to_str()} hostages in ${model.pause.to_str()} ticks (Next skips)."
    }
    _ => "Enemies ${List.len(model.enemies).to_str()} in the room, ${List.len(model.queue).to_str()} queued at the doors, ${List.len(model.hostages).to_str()} hostages waiting. Kills ${model.kills.to_str()}, rescued ${model.rescued.to_str()}, lost ${model.lost.to_str()}."
}

view : Model -> Str
view = |model| {
    wave_label = if model.wave > wave_count { "wave ${model.wave.to_str()} endless" } else { "wave ${model.wave.to_str()}/${wave_count.to_str()}" }
    paused_label = if model.paused { "  PAUSED" } else { "" }
    header = "Twin-Stick Arena  ${wave_label}  score ${model.score.to_str()}  x${model.mult.to_str()}  lives ${model.lives.to_str()}${paused_label}"
    goal =
        if model.wave > wave_count {
            "GOAL: endless survival - clear wave ${model.wave.to_str()}, rescue H to keep the multiplier up, beat your grade."
        } else {
            "GOAL: clear wave ${model.wave.to_str()} of ${wave_count.to_str()} (all ${wave_count.to_str()} wins); rescue H to raise the multiplier (max x5); do not let c/s/S touch you."
        }
    rows = List.map(RocList.indices(12), |y| Str.join_with(List.map(RocList.indices(20), |x| glyph(model, x.to_i64_wrap(), y.to_i64_wrap())), ""))
    legend = "@ you  o bullet  c chaser (50)  s spinner (100, 2 hits)  S spawner (250, 3 hits)  H hostage (500)  + door"
    controls_legend = "Controls: move <dir>, fire <dir>, stop, pause, resume, hint, reset, help"
    fire_status = if model.fire == "stop" { "holding fire" } else { dir_word(model.fire) }
    sticks = "Move: ${dir_word(model.move)}  Fire: ${fire_status}  Shield: ${model.invuln.to_str()} ticks  Grade so far: ${grade(model)}"
    notice_line = if model.notice == "" { "" } else { "Notice: ${model.notice}" }
    danger_text = danger(model)
    danger_line = if danger_text == "" { "DANGER: none right now - watch the + doors." } else { "DANGER: ${danger_text}" }
    score_line = "SCORE: ${model.score.to_str()}  grade ${grade(model)}  x${model.mult.to_str()}  lives ${model.lives.to_str()}  kills ${model.kills.to_str()}  rescued ${model.rescued.to_str()}  lost ${model.lost.to_str()}  hints ${model.hints.to_str()}/${hint_cap.to_str()}  hint debt ${model.hint_debt.to_str()}"
    extra = List.keep_if([notice_line, feedback(model)], |line| line != "")
    Str.join_with(List.concat(List.concat(List.concat([header, goal, danger_line, score_line], rows), List.concat([legend, controls_legend, sticks, status(model)], extra)), buttons(model)), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Waves run on the host's tick clock, 20 ticks a second;
## finished and paused games unsubscribe, freezing the clock.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if finished(model) or model.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

inum : I64 -> RocJson
inum = |n| RocJson.Number(n.to_str())

result_outcome : Model -> Str
result_outcome = |model| if model.phase == "won" { "cleared" } else if model.phase == "over" { "game_over" } else { "in_progress" }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: num(model.ticks) },
        { key: "wave", value: num(model.wave) },
        { key: "waves", value: num(wave_count) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "score", value: num(model.score) },
        { key: "multiplier", value: num(model.mult) },
        { key: "lives", value: num(model.lives) },
        { key: "enemies", value: num(List.len(model.enemies)) },
        { key: "queued", value: num(List.len(model.queue)) },
        { key: "hostages", value: num(List.len(model.hostages)) },
        { key: "rescued", value: num(model.rescued) },
        { key: "lost", value: num(model.lost) },
        { key: "kills", value: num(model.kills) },
        { key: "hints", value: num(model.hints) },
        { key: "hint_debt", value: num(model.hint_debt) },
        { key: "bullets", value: num(List.len(List.keep_if(model.bullets, |b| b.on))) },
        { key: "player", value: RocJson.Object([{ key: "x", value: inum(model.px) }, { key: "y", value: inum(model.py) }]) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("twinstick-arena") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: num(model.score) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String("Twin-Stick Arena ${model.score.to_str()} points, wave ${model.wave.to_str()} of ${wave_count.to_str()}") },
            ]),
        },
    ]),
)

# --- snapshot ----------------------------------------------------------------

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the last outcome, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |snap_model| Str.concat(snapshot_body(snap_model), Str.concat(outcome_marker, snap_model.outcome))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |snap_text| {
    snap_parts = Str.split_on(snap_text, outcome_marker)
    snap_body = List.first(snap_parts) ?? ""
    if List.len(snap_parts) == 2 {
        snap_restored = restore_body(snap_body)
        snap_outcome = List.last(snap_parts) ?? ""
        # Only outcomes play can produce survive restore, and a
        # forged "#outcome hint" cannot conjure a free hint: the
        # hint outcome requires a paid hint in the snapshot suffix.
        snap_known = List.any(["", "help", "hint", "hint_capped", "refused", "finished", "continue_unavailable", "next_unavailable", "paused", "resumed", "reset", "moving", "stopped", "firing", "holding", "ticked", "won", "game_over", "next_wave", "continued"], |known| known == snap_outcome)
        if snapshot_body(snap_restored) == snap_body and snap_known and (snap_outcome != "hint" or snap_restored.hints > 0) {
            { ..snap_restored, outcome: snap_outcome }
        } else {
            snap_restored
        }
    } else {
        restore_body(snap_text)
    }
}

outcome_marker : Str
outcome_marker = "\n#outcome "

## The seed, the clock and every change of direction (and pause or
## continue) with its tick; the rest replays. The format is still v1:
## legacy snapshots without pause entries restore exactly as before,
## and a game that never took a hint snapshots byte-identically to
## before. Hint state is an additive suffix only: hints used, debt
## still owed, and debt already paid out of this run's gross gains.
snapshot_body : Model -> Str
snapshot_body = |model| {
    log = if List.is_empty(model.log) { "-" } else { Str.join_with(model.log, ",") }
    base = "twinstick-arena v1 ${model.seed.to_str()} ${model.ticks.to_str()} ${log}"
    if model.hints == 0 {
        base
    } else {
        "${base} ${model.hints.to_str()} ${model.hint_debt.to_str()} ${model.hint_paid.to_str()}"
    }
}

## Replays a snapshot. Anything play could not have written, such as a
## change logged after the game ended or one that changes nothing,
## restores a new game on seed 0.
restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(RocText.trim(text), " ")
    seed = digits(Str.to_utf8(List.get(words, 2) ?? ""), 19)
    ticks = digits(Str.to_utf8(List.get(words, 3) ?? ""), 9)
    log_text = List.get(words, 4) ?? ""
    entries = if log_text == "-" { [] } else { Str.split_on(log_text, ",") }
    snap_hints = digits(Str.to_utf8(List.get(words, 5) ?? ""), 2)
    snap_debt = digits(Str.to_utf8(List.get(words, 6) ?? ""), 4)
    snap_paid = digits(Str.to_utf8(List.get(words, 7) ?? ""), 4)
    hint_suffix = List.len(words) == 8 and snap_hints.ok and snap_debt.ok and snap_paid.ok and snap_hints.value >= 1 and snap_hints.value <= hint_cap and snap_debt.value + snap_paid.value <= snap_hints.value * hint_cost
    # Forged bounds: a snapshot claiming a near-billion ticks or an
    # unbounded log would make restore replay forever; real play at
    # 20 ticks a second stays far inside these caps.
    shape = (List.len(words) == 5 or hint_suffix) and List.get(words, 0) == Ok("twinstick-arena") and List.get(words, 1) == Ok("v1") and seed.ok and ticks.ok and ticks.value <= 60000 and List.len(entries) <= 20000
    if !shape {
        init(0)
    } else {
        replayed = List.fold(entries, { model: init(seed.value), ok: Bool.True }, |acc, entry| {
            parts = Str.split_on(entry, ":")
            at = digits(Str.to_utf8(List.get(parts, 0) ?? ""), 9)
            kind = List.get(parts, 1) ?? ""
            dir = List.get(parts, 2) ?? ""
            usable = acc.ok and List.len(parts) == 3 and at.ok and ((kind == "m" or kind == "f") and dir_of(dir).ok or (kind == "c" and dir == "go") or (kind == "p" and (dir == "on" or dir == "off"))) and at.value >= acc.model.ticks and at.value <= ticks.value
            if !usable {
                { ..acc, ok: Bool.False }
            } else {
                caught_up = advance(acc.model, at.value - acc.model.ticks)
                if kind == "c" {
                    continued = continue_run(caught_up)
                    { model: continued, ok: caught_up.ticks == at.value and caught_up.phase == "won" and List.len(continued.log) > List.len(caught_up.log) }
                } else if kind == "p" {
                    paused_model = set_paused(caught_up, dir == "on")
                    { model: paused_model, ok: caught_up.ticks == at.value and !finished(caught_up) and List.len(paused_model.log) > List.len(caught_up.log) }
                } else {
                    steered = steer(caught_up, kind, dir)
                    { model: steered, ok: caught_up.ticks == at.value and !finished(caught_up) and List.len(steered.log) > List.len(caught_up.log) }
                }
            }
        })
        finished_model = advance(replayed.model, if replayed.ok and ticks.value >= replayed.model.ticks { ticks.value - replayed.model.ticks } else { 0 })
        if replayed.ok and finished_model.ticks == ticks.value and (List.len(words) == 5 or snap_paid.value <= finished_model.score) {
            if List.len(words) == 5 {
                { ..finished_model, outcome: "" }
            } else {
                # Replay earned the gross score; subtract the hint
                # debt this run already paid to land on the net.
                { ..finished_model, outcome: "", hints: snap_hints.value, hint_debt: snap_debt.value, hint_paid: snap_paid.value, score: finished_model.score - snap_paid.value }
            }
        } else {
            init(0)
        }
    }
}

## ASCII digits only, one to `most` of them.
digits : List(U8), U64 -> { ok : Bool, value : U64 }
digits = |bytes, most| {
    if List.is_empty(bytes) or List.len(bytes) > most {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "twinstick-arena attempted to encode an invalid JSON value"
    }

string_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_string(found) {
                Ok(text) => text
                Err(_) => ""
            }

        Err(_) => ""
    }

# --- tests -----------------------------------------------------------------
# Golden values come from an independent JavaScript model of the same rules
# (the oracle in test-web.mjs).

seed0 : Model
seed0 = init(0)

expect seed0.hostages == [{ x: 13, y: 4 }] and seed0.rng == 182605794 and List.len(seed0.queue) == 6
expect init(42).hostages == [{ x: 1, y: 1 }] and init(42).rng == 1409598201
expect setup({ ..seed0, wave: 5, enemies: [] }).queue == [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0]

## The first chaser enters at tick 4 through the east door, on seed 0.
expect advance(seed0, 4).enemies == [{ kind: 0, x: 18, y: 5, dx: 0, dy: 0, hp: 1 }] and advance(seed0, 4).rng == 1291394886
expect List.map(advance(seed0, 12).enemies, |e| { x: e.x, y: e.y }) == [{ x: 15, y: 5 }, { x: 9, y: 3 }, { x: 9, y: 1 }]
expect List.map(advance(init(42), 12).enemies, |e| { x: e.x, y: e.y }) == [{ x: 9, y: 7 }, { x: 9, y: 3 }, { x: 1, y: 5 }]

## Firing east every third tick reuses the first free slot of the pool.
shots : U64 -> List(Cell)
shots = |n| List.map(List.keep_if(advance(update(seed0, 1, "l"), n).bullets, |b| b.on), |b| { x: b.x, y: b.y })

expect shots(1) == [{ x: 11, y: 5 }] and shots(3) == [{ x: 15, y: 5 }]
expect shots(4) == [{ x: 17, y: 5 }, { x: 11, y: 5 }]
expect shots(7) == [{ x: 11, y: 5 }, { x: 17, y: 5 }]

## Standing still is fatal: five deaths by tick 98 on seed 0.
idle0 : Model
idle0 = advance(seed0, 200)

expect idle0.phase == "over" and idle0.ticks == 98 and idle0.lives == 0 and List.len(idle0.queue) == 6 and idle0.score == 0
expect advance(init(42), 200).ticks == 104
expect update(idle0, 1, "d").outcome == "finished" and update(idle0, 1, "tick").ticks == 98

## The scripted pilot: legs of 20 ticks around the room, aiming at the
## first enemy in spawn order.
legs : List(Str)
legs = ["e", "s", "w", "n", "ne", "sw", "se", "nw"]

pilot_step : Model -> Model
pilot_step = |model| {
    moved = steer(model, "m", List.get(legs, (model.ticks / 20) % 8) ?? "stop")
    aim = match List.first(moved.enemies) {
        Ok(e) => name_of(sign(e.x - moved.px), sign(e.y - moved.py))
        Err(_) => "stop"
    }
    tick(steer(moved, "f", aim))
}

pilot : Model, U64 -> Model
pilot = |model, n| List.fold(RocList.indices(n), model, |m, _i| if finished(m) { m } else { pilot_step(m) })

flown : Model
flown = pilot(seed0, 100)

expect pilot(seed0, 60).wave == 2 and pilot(seed0, 60).score == 1350 and pilot(seed0, 60).kills == 7 and pilot(seed0, 60).lives == 4
expect pilot(seed0, 60).px == 1 and pilot(seed0, 60).py == 5 and List.len(pilot(seed0, 60).queue) == 7
expect flown.score == 1900 and flown.lives == 3 and flown.kills == 8 and flown.rescued == 1 and List.len(flown.enemies) == 4 and List.len(flown.queue) == 4
expect flown.px == 18 and flown.py == 1 and List.len(flown.log) == 26
expect snapshot_body(flown) == "twinstick-arena v1 0 100 0:m:e,4:f:e,6:f:stop,8:f:nw,18:f:w,20:m:s,22:f:nw,28:f:w,31:f:nw,38:f:stop,40:m:w,48:f:w,49:f:stop,52:f:ne,54:f:stop,56:f:ne,60:m:n,62:f:e,64:f:se,78:f:e,80:m:ne,80:f:se,85:f:stop,88:f:nw,89:f:w,90:f:sw"
expect pilot(seed0, 200).score == 2100 and pilot(seed0, 200).lives == 1 and pilot(seed0, 200).kills == 12 and pilot(seed0, 200).py == 10
expect pilot(init(42), 100).score == 1550 and pilot(init(42), 100).kills == 11 and List.len(pilot(init(42), 100).queue) == 1
expect pilot(init(42), 200).score == 1650 and pilot(init(42), 200).lives == 1 and pilot(init(42), 200).px == 9

## Save at tick 100, restore and fly on: the same game.
expect restore_body(snapshot_body(flown)) == { ..flown, outcome: "" }
expect pilot(restore_body(snapshot_body(flown)), 100) == pilot(flown, 100)
expect restore_body(snapshot_body(seed0)) == seed0 and snapshot_body(seed0) == "twinstick-arena v1 0 0 -"
expect restore_body("twinstick-arena v1 0 10 5:m:e,3:f:n") == init(0)
expect restore_body("twinstick-arena v1 7 10 5:m:stop") == init(0)
expect restore_body("twinstick-arena v1 0 300 200:m:e") == init(0)
expect restore_body("twinstick-arena v1 0 10 5:m:up") == init(0) and restore_body("arena") == init(0)

## Commands.
expect update(seed0, 1, "move ne").move == "ne" and update(seed0, 1, "move ne").outcome == "moving"
expect update(seed0, 1, "fire sw").fire == "sw" and update(update(seed0, 1, "l"), 1, "o").outcome == "holding"
expect update(seed0, 1, "move up").move == "n" and update(seed0, 1, "move sideways").outcome == "refused" and update(seed0, 1, "step 1001").outcome == "refused"
expect update(seed0, 1, "{\"v\":1,\"cap\":\"time.tick\"}").ticks == 1
expect (update(update(seed0, 1, "step 5"), 1, "reset")).ticks == 0
expect Str.contains(wants(seed0), "time.tick:50") and !Str.contains(wants(idle0), "time.tick")

## Clearing the last wave wins and pays the wave bonus.
expect {
    last = tick({ ..seed0, wave: 5, queue: [], enemies: [], hostages: [] })
    last.phase == "intermission" and last.score == 5000
}

## Clearing an earlier wave pauses ten ticks before the next.
expect {
    rest = tick({ ..seed0, queue: [], enemies: [] })
    next = advance(rest, 10)
    rest.phase == "intermission" and rest.score == 1000 and next.wave == 2 and next.phase == "playing" and List.len(next.queue) == 10
}

## A rescue scores and raises the multiplier; a death resets it.
expect {
    saved = tick({ ..seed0, hostages: [{ x: 10, y: 5 }], move: "e", mult: 4 })
    saved.score == 2000 and saved.mult == 5 and saved.rescued == 1
}
expect {
    hit = tick({ ..seed0, enemies: [{ kind: 1, x: 9, y: 6, dx: 0, dy: -1, hp: 2 }, { kind: 2, x: 3, y: 3, dx: 0, dy: 0, hp: 3 }], mult: 3, ticks: 1 })
    hit.lives == 4 and hit.mult == 1 and hit.invuln == 20 and hit.queue == List.concat([1], seed0.queue) and List.len(hit.enemies) == 1
}

expect Str.contains(view(seed0), "Twin-Stick Arena  wave 1/5  score 0  x1  lives 5")
expect Str.contains(view(seed0), "#########+##########") and Str.contains(view(seed0), "+........@.........+")
expect Str.contains(records(flown), "\"player\":{\"x\":18,\"y\":1}") and Str.contains(records(seed0), "\"waves\":5")

## Diagonal keyboard play: move and fire diagonals in one key each.
expect update(seed0, 1, "q").move == "nw" and update(seed0, 1, "c").move == "se"
    and update(seed0, 1, "9").fire == "ne" and update(seed0, 1, "1").fire == "sw"
    and update(seed0, 1, "s").move == "stop" and update(seed0, 1, "5").fire == "stop"

## Endless continue: win wave 5, continue into generated wave 6 with an
## extra life, clear it into wave 7, and the snapshot replays the lot.
expect {
    won = tick({ ..seed0, wave: 5, queue: [], enemies: [], hostages: [] })
    cont = advance(won, 10)
    cleared = tick({ ..cont, queue: [], enemies: [], hostages: [] })
    next = advance(cleared, 10)
    won.phase == "intermission"
    and cont.wave == 6 and cont.phase == "playing"
    and List.len(cont.queue) == 19 and List.len(cont.hostages) == 3
    and cleared.phase == "intermission" and cleared.score == cont.score + 6000
    and next.wave == 7 and next.phase == "playing"
    and restore_body("twinstick-arena v1 0 1 1:c:go") == init(0)
    and plan_for_wave(8).chasers == 18 and plan_for_wave(8).spawners == 3
}

## Word, uppercase and bracketed button-label commands all drive the
## same steering path as the single keys; none of them is dead.
expect update(seed0, 1, "[Move Up]").move == "n"
    and update(seed0, 1, "MOVE DOWN").move == "s"
    and update(seed0, 1, "Move Left").move == "w"
    and update(seed0, 1, "move north-east").move == "ne"
    and update(seed0, 1, "go south west").move == "sw"
    and update(seed0, 1, "up").move == "n"
    and update(seed0, 1, "LEFT").move == "w"
    and update(seed0, 1, "[Fire Right]").fire == "e"
    and update(seed0, 1, "SHOOT UP").fire == "n"
    and update(seed0, 1, "aim down-left").fire == "sw"
    and update(seed0, 1, "[Hold Fire]").outcome == "holding"
    and update(seed0, 1, "W").move == "n"
    and update(seed0, 1, "Q").move == "nw"
    and update(seed0, 1, "{\"kind\":\"Tick\"}").ticks == 1

## Every button label shown parses verbatim in the state it is shown.
labels_ok : Model, List(Str) -> Bool
labels_ok = |model, labels| List.fold(labels, Bool.True, |ok, label| ok and update(model, 1, label).outcome != "refused")

expect Str.contains(view(seed0), "Buttons: Move NW | Move Up | Move NE | Move Left | Stop | Move Right | Move SW | Move Down | Move SE")
    and Str.contains(view(seed0), "Buttons: Fire NW | Fire Up | Fire NE | Fire Left | Hold Fire | Fire Right | Fire SW | Fire Down | Fire SE | Tick | Hint | Pause | Retry | Help")
    and labels_ok(seed0, ["Move NW", "Move Up", "Move NE", "Move Left", "Stop", "Move Right", "Move SW", "Move Down", "Move SE", "Fire NW", "Fire Up", "Fire NE", "Fire Left", "Hold Fire", "Fire Right", "Fire SW", "Fire Down", "Fire SE", "Tick", "Hint", "Pause", "Retry", "Help"])
expect {
    won = tick({ ..seed0, wave: 5, queue: [], enemies: [], hostages: [] })
    Str.contains(view(won), "Next")
    and labels_ok(won, ["Next", "Retry", "Hint", "Help"])
    and Str.contains(view(idle0), "Buttons: Retry | Hint | Help")
    and labels_ok(idle0, ["Retry", "Hint", "Help"])
    and labels_ok(update(seed0, 1, "Pause"), ["Resume", "Hint", "Retry", "Help", "Move Up", "Fire Left"])
}
expect {
    rest = tick({ ..seed0, queue: [], enemies: [] })
    skipped = update(rest, 1, "[Next]")
    Str.contains(view(rest), "| Next | Tick | Hint | Pause | Retry | Help")
    and labels_ok(rest, ["Next", "Tick", "Hint", "Pause", "Retry", "Help"])
    and skipped.wave == 2 and skipped.phase == "playing" and skipped.outcome == "next_wave"
    and Str.contains(skipped.notice, "Wave 2")
}

## Help, hint and refused/unavailable feedback are shown, not silent.
expect Str.contains(view(update(seed0, 1, "Help")), "Help: clear all 5 waves")
    and Str.contains(view(update(seed0, 1, "HELP")), "Grades: C 20000, B 28000, A 36000, S 45000")
    and Str.contains(view(update(seed0, 1, "Hint")), "Hint: the nearest hostage H is")
    and Str.contains(view(update(seed0, 1, "frobnicate")), "ERROR: unknown command - nothing changed")
    and update(seed0, 1, "Continue").outcome == "continue_unavailable"
    and Str.contains(view(update(seed0, 1, "Continue")), "Continue unlocks only after clearing wave 5")
    and update(seed0, 1, "Next").outcome == "next_unavailable"
    and Str.contains(view(seed0), "GOAL: clear wave 1 of 5")
    and Str.contains(view(seed0), "Move: stopped  Fire: holding fire")
    and Str.contains(view(seed0), "H hostage (500)  + door")

## Danger warnings and event notices.
expect {
    danger_model = { ..seed0, lives: 1, enemies: [{ kind: 0, x: 10, y: 5, dx: 0, dy: 0, hp: 1 }, { kind: 2, x: 3, y: 3, dx: 0, dy: 0, hp: 3 }], hostages: [{ x: 11, y: 5 }] }
    Str.contains(view(danger_model), "DANGER: an enemy is beside you")
    and Str.contains(view(danger_model), "a hostage is threatened")
    and Str.contains(view(danger_model), "Last life!")
    and Str.contains(view(danger_model), "spawner S breeds a chaser")
}
expect {
    saved = tick({ ..seed0, hostages: [{ x: 10, y: 5 }], move: "e", mult: 4 })
    Str.contains(saved.notice, "Hostage rescued! Multiplier now x5")
    and Str.contains(view(saved), "Notice: Hostage rescued!")
}

## Grades.
expect grade({ ..seed0, score: 45000 }) == "S"
    and grade({ ..seed0, score: 36000 }) == "A"
    and grade({ ..seed0, score: 28000 }) == "B"
    and grade({ ..seed0, score: 20000 }) == "C"
    and grade({ ..seed0, score: 10000 }) == "D"
    and grade(seed0) == "F"

## Pause freezes the clock, steering still works while paused, and
## the snapshot restores the paused game paused (legacy v1 entries
## plus the new p:on/p:off entries).
expect {
    paused_game = update(update(seed0, 1, "[Pause]"), 1, "Move Up")
    resumed = update(paused_game, 1, "[Resume]")
    paused_game.paused
    and !Str.contains(wants(paused_game), "time.tick")
    and update(paused_game, 1, "tick").ticks == 0
    and advance(paused_game, 10).ticks == 0
    and snapshot_body(paused_game) == "twinstick-arena v1 0 0 0:p:on,0:m:n"
    and restore_body(snapshot_body(paused_game)) == { ..paused_game, outcome: "" }
    and advance(resumed, 3).ticks == 3
    and restore_body(snapshot_body(advance(resumed, 3))) == { ..advance(resumed, 3), outcome: "" }
    and Str.contains(view(paused_game), "PAUSED")
}

## A spawner breeds at most twelve chasers, then must be killed.
expect {
    spent = tick({ ..seed0, ticks: 29, queue: [], hostages: [], enemies: [{ kind: 2, x: 3, y: 3, dx: 12, dy: 0, hp: 3 }] })
    fertile = tick({ ..seed0, ticks: 29, queue: [], hostages: [], enemies: [{ kind: 2, x: 3, y: 3, dx: 11, dy: 0, hp: 3 }] })
    List.len(spent.enemies) == 1
    and List.len(fertile.enemies) == 2
}

## A champion pilot: fire at the nearest enemy, and each tick pick
## the move cell that keeps distance, lines up a shot, and heads for
## hostages. It plays seed 0 through all five waves to a win.
champion_choice : Model -> { move : Str, fire : Str }
champion_choice = |model| {
    target = List.fold(model.enemies, { dist: 99, x: model.px, y: model.py }, |acc, e| {
        dist = if iabs(e.x - model.px) > iabs(e.y - model.py) { iabs(e.x - model.px) } else { iabs(e.y - model.py) }
        if e.hp > 0 and dist < acc.dist { { dist, x: e.x, y: e.y } } else { acc }
    })
    best = List.fold(dir_names, { score: -9999, dir: "stop" }, |acc, name| {
        d = dir_of(name)
        x = if inside(model.px + d.dx, model.py) { model.px + d.dx } else { model.px }
        y = if inside(x, model.py + d.dy) { model.py + d.dy } else { model.py }
        dmin = List.fold(model.enemies, 99, |near, e| {
            dist = if iabs(e.x - x) > iabs(e.y - y) { iabs(e.x - x) } else { iabs(e.y - y) }
            if e.hp > 0 and dist < near { dist } else { near }
        })
        away = if List.is_empty(model.enemies) { 0 } else { 8 * (if dmin > 6 { 6 } else { dmin }) - (if dmin <= 1 { 100 } else { 0 }) }
        aligned = if !List.is_empty(model.enemies) and (x == target.x or y == target.y or iabs(target.x - x) == iabs(target.y - y)) { 10 } else { 0 }
        target_dist = if iabs(target.x - x) > iabs(target.y - y) { iabs(target.x - x) } else { iabs(target.y - y) }
        hostage_dist = List.fold(model.hostages, 99, |near, h| {
            dist = if iabs(h.x - x) > iabs(h.y - y) { iabs(h.x - x) } else { iabs(h.y - y) }
            if dist < near { dist } else { near }
        })
        hostage_term = if List.is_empty(model.hostages) { 0 } else { 0 - 3 * hostage_dist + (if hostage_dist == 0 { 50 } else { 0 }) }
        wall = (if x == 1 or x == 18 { 1 } else { 0 }) + (if y == 1 or y == 10 { 1 } else { 0 })
        score = away + aligned + (if List.is_empty(model.enemies) { 0 } else { 0 - target_dist }) + hostage_term - wall
        if score > acc.score { { score, dir: name } } else { acc }
    })
    { move: best.dir, fire: name_of(sign(target.x - model.px), sign(target.y - model.py)) }
}

champion_step : Model -> Model
champion_step = |model| {
    choice = champion_choice(model)
    tick(steer(steer(model, "m", choice.move), "f", choice.fire))
}

champion : Model
champion = List.fold(RocList.indices(2000), seed0, |m, _i| if finished(m) { m } else { champion_step(m) })

expect champion.wave >= 5 and champion.score >= 20000
    and restore_body(snapshot_body(champion)) == { ..champion, outcome: "" }
    and update(champion, 1, "[Retry]").ticks == 0
    and update(champion, 1, "RETRY").phase == "playing"

## Losing to completion through the command path, then retrying.
expect {
    lost_game = update(seed0, 1, "step 200")
    lost_game.phase == "over" and lost_game.outcome == "game_over" and lost_game.lives == 0
    and Str.contains(view(lost_game), "GAME OVER")
    and Str.contains(view(lost_game), "grade F")
    and update(lost_game, 1, "[Retry]").ticks == 0
    and update(lost_game, 1, "Move Up").outcome == "finished"
    and restore_body(snapshot_body(lost_game)) == { ..lost_game, outcome: "" }
}

## Hint is capped and paid: debt survives Retry and restore, the
## snapshot suffix is additive, and a forged hint outcome is dropped.
expect {
    hinted = update(seed0, 1, "Hint")
    retried = update(hinted, 1, "Retry")
    capped = List.fold(RocList.indices(20), seed0, |m, _i| update(m, 1, "Hint"))
    hinted_flown = update(flown, 1, "Hint")
    hinted.hints == 1 and hinted.hint_debt == 250 and hinted.score == 0
    and snapshot_body(hinted) == "twinstick-arena v1 0 0 - 1 250 0"
    and snapshot_body(seed0) == "twinstick-arena v1 0 0 -"
    and restore(snapshot(hinted)).hints == 1 and restore(snapshot(hinted)).outcome == "hint"
    and restore("twinstick-arena v1 0 0 -\n#outcome hint").outcome == ""
    and retried.hints == 1 and retried.hint_debt == 250 and retried.ticks == 0
    and capped.hints == 12 and capped.outcome == "hint_capped" and !Str.contains(view(capped), "| Hint")
    and update(capped, 1, "Retry").hints == 12
    and hinted_flown.score == flown.score - 250 and restore_body(snapshot_body(hinted_flown)) == { ..hinted_flown, outcome: "" }
}

## Junk input is a loud ERROR and changes nothing; the view carries
## GOAL, DANGER and SCORE lines.
expect {
    junk = update(flown, 1, "frobnicate xyz")
    junk.outcome == "refused" and junk.ticks == flown.ticks and junk.score == flown.score and junk.log == flown.log and junk.hints == flown.hints
    and Str.contains(view(junk), "ERROR: unknown command - nothing changed")
    and update(seed0, 1, "").outcome == "refused" and update(seed0, 1, "move up junk").outcome == "refused"
    and Str.contains(view(seed0), "GOAL: clear wave 1 of 5")
    and Str.contains(view(seed0), "DANGER: none right now")
    and Str.contains(view(seed0), "SCORE: 0  grade F")
}

## Forged snapshot bounds and capped endless growth.
expect restore_body("twinstick-arena v1 0 60001 -") == init(0)
    and restore_body("twinstick-arena v1 0 0 - 13 0 0") == init(0)
    and restore_body("twinstick-arena v1 0 0 - 1 251 0") == init(0)
    and restore_body("twinstick-arena v1 0 0 - 1 0 250") == init(0)
    and plan_for_wave(40).spawners == 4 and plan_for_wave(40).chasers == 30 and plan_for_wave(40).spinners == 12

## Button-only play to a win: the champion's choices sent verbatim
## as Buttons labels plus Tick, through update alone.
move_label : Str -> Str
move_label = |dir| match dir {
    "n" => "Move Up"
    "ne" => "Move NE"
    "e" => "Move Right"
    "se" => "Move SE"
    "s" => "Move Down"
    "sw" => "Move SW"
    "w" => "Move Left"
    "nw" => "Move NW"
    _ => "Stop"
}

fire_label : Str -> Str
fire_label = |dir| match dir {
    "n" => "Fire Up"
    "ne" => "Fire NE"
    "e" => "Fire Right"
    "se" => "Fire SE"
    "s" => "Fire Down"
    "sw" => "Fire SW"
    "w" => "Fire Left"
    "nw" => "Fire NW"
    _ => "Hold Fire"
}

button_step : Model -> Model
button_step = |model| {
    choice = champion_choice(model)
    update(update(update(model, 1, move_label(choice.move)), 1, fire_label(choice.fire)), 1, "Tick")
}

expect {
    button_champion = List.fold(RocList.indices(2000), seed0, |m, _i| if finished(m) { m } else { button_step(m) })
    button_champion.wave >= 5 and button_champion.score == champion.score and button_champion.ticks == champion.ticks and button_champion.lives == champion.lives
}

## Button-only play to a loss: Tick alone, standing still.
expect {
    button_lost = List.fold(RocList.indices(200), seed0, |m, _i| update(m, 1, "Tick"))
    button_lost.phase == "over" and button_lost.ticks == 98 and button_lost.lives == 0
    and Str.contains(view(button_lost), "GAME OVER")
    and Str.contains(view(button_lost), "Buttons: Retry | Hint | Help")
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":true}")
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

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
