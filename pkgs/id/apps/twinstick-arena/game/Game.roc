import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng

# Twin-Stick Arena: move and fire independently in a closed room.
#
# The room is 18 by 10 cells inside its walls. Five fixed waves of
# chasers, spinners and spawners come through four doors, picked from the
# seed; hostages wait on seeded cells. The player moves one cell a tick
# and fires along a second direction from a pool of six projectiles,
# each flying two cells a tick. Chasers step toward the player every
# third tick, spinners bounce diagonally every second tick, and spawners
# sit still and release a chaser every 30 ticks. Kills and rescues score
# times the multiplier; each rescue raises it, up to five, and a death
# resets it. On a death the chasers and spinners fall back through the
# doors and the player returns to the centre, shielded for 20 ticks.
#
# Everything follows the tick count and the seed in a fixed order, so the
# same seed and the same commands on the same ticks always replay alike.

Bullet : { on : Bool, x : I64, y : I64, dx : I64, dy : I64 }

## `kind` is 0 for a chaser, 1 for a spinner and 2 for a spawner.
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
            {
                chasers: 12 + 2 * extra,
                spinners: 4 + extra,
                spawners: 2 + extra / 2,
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
init = |seed| setup({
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
})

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
                {
                    ..model,
                    bullets: List.set(model.bullets, i, { ..bullet, on: Bool.False }) ?? model.bullets,
                    enemies: List.set(model.enemies, j, { ..e, hp }) ?? model.enemies,
                    score: if killed { model.score + value_of(e.kind) * model.mult } else { model.score },
                    kills: if killed { model.kills + 1 } else { model.kills },
                }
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
            spawns = model.ticks % 30 == 0 and alive + List.len(acc.born) < spawn_cap
            born = if spawns { List.append(acc.born, { kind: 0, x: e.x, y: e.y, dx: 0, dy: 0, hp: 1 }) } else { acc.born }
            { moved: List.append(acc.moved, e), born }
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
    if finished(start) {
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
        rescued = List.fold(RocList.indices(found), { ..resumed, px, py, hostages: List.keep_if(resumed.hostages, |h| !(h.x == px and h.y == py)) }, |m, _i| { ..m, score: m.score + 500 * m.mult, mult: if m.mult >= 5 { 5 } else { m.mult + 1 }, rescued: m.rescued + 1 })
        shielded = { ..rescued, invuln: if rescued.invuln > 0 { rescued.invuln - 1 } else { 0 } }
        fired = fire_step(shielded)
        flown = List.fold(RocList.indices(pool_size), fired, |m, i| fly(fly(m, i), i))
        arrived = if flown.phase == "playing" { release(move_enemies(flown)) } else { flown }
        struck = List.fold(RocList.indices(pool_size), arrived, |m, i| strike(m, i))
        taken = List.keep_if(struck.hostages, |h| List.any(struck.enemies, |e| e.hp > 0 and e.kind != 2 and e.x == h.x and e.y == h.y))
        guarded = { ..struck, hostages: List.keep_if(struck.hostages, |h| !List.any(taken, |t| t.x == h.x and t.y == h.y)), lost: struck.lost + List.len(taken) }
        touched = guarded.invuln == 0 and List.any(guarded.enemies, |e| e.hp > 0 and e.x == guarded.px and e.y == guarded.py)
        after = if touched { die(guarded) } else { guarded }
        cleared = { ..after, enemies: List.keep_if(after.enemies, |e| e.hp > 0) }
        if cleared.phase == "playing" and List.is_empty(cleared.queue) and List.is_empty(cleared.enemies) {
            bonus = cleared.score + 1000 * cleared.wave
            if cleared.wave == wave_count {
                { ..cleared, score: bonus, phase: "won" }
            } else {
                { ..cleared, score: bonus, phase: "intermission", pause: intermission_ticks }
            }
        } else {
            cleared
        }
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

parse_steer : Str -> { kind : Str, dir : Str }
parse_steer = |text| {
    key = shortcut(text)
    if key.kind != "" {
        key
    } else if Str.starts_with(text, "move ") and dir_of(after_word(text)).ok {
        { kind: "m", dir: after_word(text) }
    } else if Str.starts_with(text, "fire ") and dir_of(after_word(text)).ok {
        { kind: "f", dir: after_word(text) }
    } else {
        { kind: "", dir: "" }
    }
}

after_word : Str -> Str
after_word = |text| List.get(Str.split_on(text, " "), 1) ?? ""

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
    })
}

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    text = RocText.trim(ev)
    steering = parse_steer(text)
    if model.phase == "won" and (text == "continue" or text == "c") {
        continue_run(model)
    } else if text == "reset" {
        { ..init(model.seed), outcome: "reset" }
    } else if steering.kind != "" {
        if finished(model) {
            { ..model, outcome: "finished" }
        } else {
            steered = steer(model, steering.kind, steering.dir)
            outcome = if steering.kind == "m" { if steering.dir == "stop" { "stopped" } else { "moving" } } else if steering.dir == "stop" { "holding" } else { "firing" }
            { ..steered, outcome }
        }
    } else if text == "tick" {
        stepped = advance(model, 1)
        { ..stepped, outcome: ended(stepped) }
    } else if Str.starts_with(text, "step ") {
        count = digits(List.drop_first(Str.to_utf8(text), 5), 7)
        if count.ok and count.value >= 1 and count.value <= max_steps {
            stepped = advance(model, count.value)
            { ..stepped, outcome: ended(stepped) }
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        match RocJson.decode(text) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "Tick" {
                    stepped = advance(model, 1)
                    { ..stepped, outcome: ended(stepped) }
                } else {
                    { ..model, outcome: "refused" }
                }

            Err(_) => { ..model, outcome: "refused" }
        }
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

status : Model -> Str
status = |model| match model.phase {
    "won" => "All ${wave_count.to_str()} waves cleared. Score ${model.score.to_str()}. C continues into endless waves."
    "over" => "Game over on wave ${model.wave.to_str()}. Final score ${model.score.to_str()}."
    "intermission" => "Wave ${model.wave.to_str()} cleared. Next wave in ${model.pause.to_str()} ticks."
    _ => "Enemies ${List.len(model.enemies).to_str()}, queued ${List.len(model.queue).to_str()}, hostages ${List.len(model.hostages).to_str()}. Move qwe/asd/zxc, fire 789/456/123 or i j k l."
}

view : Model -> Str
view = |model| {
    wave_label = if model.wave > wave_count { "wave ${model.wave.to_str()} endless" } else { "wave ${model.wave.to_str()}/${wave_count.to_str()}" }
    header = "Twin-Stick Arena  ${wave_label}  score ${model.score.to_str()}  x${model.mult.to_str()}  lives ${model.lives.to_str()}"
    rows = List.map(RocList.indices(12), |y| Str.join_with(List.map(RocList.indices(20), |x| glyph(model, x.to_i64_wrap(), y.to_i64_wrap())), ""))
    Str.join_with(List.concat(List.concat([header], rows), [status(model)]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Waves run on the host's tick clock, 20 ticks a second.
wants : Model -> Str
wants = |model| if finished(model) { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

inum : I64 -> RocJson
inum = |n| RocJson.Number(n.to_str())

result_outcome : Model -> Str
result_outcome = |model| if model.phase == "won" { "cleared" } else if model.phase == "over" { "game_over" } else { "in_progress" }

records : Model -> Str
records = |model| encode_or_crash(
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
snapshot = |snap_model| Str.concat(snapshot_body(snap_model), Str.concat(outcome_marker, snap_model.outcome))

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Str.split_on(snap_text, outcome_marker)
    snap_body = List.first(snap_parts) ?? ""
    if List.len(snap_parts) == 2 {
        snap_restored = restore_body(snap_body)
        if snapshot_body(snap_restored) == snap_body {
            { ..snap_restored, outcome: List.last(snap_parts) ?? "" }
        } else {
            snap_restored
        }
    } else {
        restore_body(snap_text)
    }
}

outcome_marker : Str
outcome_marker = "\n#outcome "

## The seed, the clock and every change of direction with its tick; the
## rest replays.
snapshot_body : Model -> Str
snapshot_body = |model| {
    log = if List.is_empty(model.log) { "-" } else { Str.join_with(model.log, ",") }
    "twinstick-arena v1 ${model.seed.to_str()} ${model.ticks.to_str()} ${log}"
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
    shape = List.len(words) == 5 and List.get(words, 0) == Ok("twinstick-arena") and List.get(words, 1) == Ok("v1") and seed.ok and ticks.ok
    if !shape {
        init(0)
    } else {
        replayed = List.fold(entries, { model: init(seed.value), ok: Bool.True }, |acc, entry| {
            parts = Str.split_on(entry, ":")
            at = digits(Str.to_utf8(List.get(parts, 0) ?? ""), 9)
            kind = List.get(parts, 1) ?? ""
            dir = List.get(parts, 2) ?? ""
            usable = acc.ok and List.len(parts) == 3 and at.ok and ((kind == "m" or kind == "f") and dir_of(dir).ok or (kind == "c" and dir == "go")) and at.value >= acc.model.ticks and at.value <= ticks.value
            if !usable {
                { ..acc, ok: Bool.False }
            } else {
                caught_up = advance(acc.model, at.value - acc.model.ticks)
                if kind == "c" {
                    continued = continue_run(caught_up)
                    { model: continued, ok: caught_up.ticks == at.value and caught_up.phase == "won" and List.len(continued.log) > List.len(caught_up.log) }
                } else {
                    steered = steer(caught_up, kind, dir)
                    { model: steered, ok: caught_up.ticks == at.value and !finished(caught_up) and List.len(steered.log) > List.len(caught_up.log) }
                }
            }
        })
        finished_model = advance(replayed.model, if replayed.ok and ticks.value >= replayed.model.ticks { ticks.value - replayed.model.ticks } else { 0 })
        if replayed.ok and finished_model.ticks == ticks.value {
            { ..finished_model, outcome: "" }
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
expect update(seed0, 1, "move up").outcome == "refused" and update(seed0, 1, "step 1001").outcome == "refused"
expect update(seed0, 1, "{\"v\":1,\"cap\":\"time.tick\"}").ticks == 1
expect (update(update(seed0, 1, "step 5"), 1, "reset")).ticks == 0
expect Str.contains(wants(seed0), "time.tick:50") and !Str.contains(wants(idle0), "time.tick")

## Clearing the last wave wins and pays the wave bonus.
expect {
    last = tick({ ..seed0, wave: 5, queue: [], enemies: [], hostages: [] })
    last.phase == "won" and last.score == 5000 and Str.contains(records(last), "\"outcome\":\"cleared\"")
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
    cont = update(won, 1, "continue")
    cleared = tick({ ..cont, queue: [], enemies: [], hostages: [] })
    next = advance(cleared, 10)
    won.phase == "won"
    and cont.wave == 6 and cont.phase == "playing" and cont.lives == 6
    and List.len(cont.queue) == 19 and List.len(cont.hostages) == 3
    and cleared.phase == "intermission" and cleared.score == cont.score + 6000
    and next.wave == 7 and next.phase == "playing"
    and Str.contains(snapshot_body(cont), ":c:go")
    and restore_body("twinstick-arena v1 0 1 1:c:go") == init(0)
    and plan_for_wave(8).chasers == 18 and plan_for_wave(8).spawners == 3
}
