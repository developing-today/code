import lib.RocCap
import rng.Rng
import lib.RocList
import kit.Tape

# Horde Survival: last 480 beats in an arena that fills with monsters.
#
# The arena is 24 columns by 12 rows. W, A, S and D set the way you walk, one
# cell a beat, and X stops. Monsters come in from the edges: one every 6 beats
# at first, then faster every 80 beats down to every beat, in groups that grow
# by one every 160 beats. Bats walk every beat; from beat 120 some zombies
# (3 hit points) walk every second beat, and from beat 300 some brutes
# (6 hit points) every third. Each monster steps straight at you, along the
# longer gap first, and one that reaches you bites for 1 hit point and is gone.
#
# Your weapons fire on their own. The wand hits the nearest monster within 6
# steps, more often and harder as it levels. The whip hits everything next to
# you every third beat. Garlic stings everything within its level in steps
# every second beat. A slain monster leaves a gem worth 1, 2 or 3; gems within
# the magnet's reach roll toward you. Every 5 times your level in gems is a
# level up, which pauses the beat and offers three upgrades drawn from the
# run's stream: a weapon level (up to 5), a heart (3 more hit points, healed)
# or a stronger magnet (up to 6). Keys 1-3 take one.
#
# Spawns, monster kinds and offers all come from one xorshift stream seeded by
# the run, so a seed and the keys pressed replay exactly.
Foe : { x : I64, y : I64, hp : I64, kind : U64 }
Gem : { x : I64, y : I64, v : U64 }

Model : {
    seed : U64, rng : U64, beat : U64, hp : U64, max_hp : U64, level : U64, xp : U64, kills : U64,
    px : I64, py : I64, dx : I64, dy : I64,
    wand : U64, whip : U64, garlic : U64, magnet : U64,
    enemies : List(Foe), gems : List(Gem), offer : List(Str),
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

width : I64
width = 24

height : I64
height = 12

goal : U64
goal = 480

max_path : U64
max_path = 3000

seed_count : U64
seed_count = 90

upgrades : List(Str)
upgrades = ["wand", "whip", "garlic", "heart", "magnet"]

## Bats, zombies and brutes: hit points, gem value, beats per step, glyph.
kind_hp : U64 -> I64
kind_hp = |kind| if kind == 2 { 6 } else if kind == 1 { 3 } else { 1 }

kind_gem : U64 -> U64
kind_gem = |kind| kind + 1

kind_pace : U64 -> U64
kind_pace = |kind| kind + 1

kind_glyph : U64 -> Str
kind_glyph = |kind| if kind == 2 { "B" } else if kind == 1 { "z" } else { "b" }

clamp : I64, I64, I64 -> I64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

sign : I64 -> I64
sign = |v| if v > 0 { 1 } else if v < 0 { -1 } else { 0 }

steps : I64, I64, I64, I64 -> I64
steps = |ax, ay, bx, by| I64.abs(ax - bx) + I64.abs(ay - by)

reach : I64, I64, I64, I64 -> I64
reach = |ax, ay, bx, by| {
    h = I64.abs(ax - bx)
    v = I64.abs(ay - by)
    if h > v { h } else { v }
}

Spot : { x : I64, y : I64 }

## One step toward the target along the longer gap, sideways first on a tie.
toward : I64, I64, I64, I64 -> Spot
toward = |x, y, tx, ty| {
    gx = tx - x
    gy = ty - y
    if gx == 0 and gy == 0 {
        { x, y }
    } else if I64.abs(gx) >= I64.abs(gy) {
        { x: x + sign(gx), y }
    } else {
        { x, y: y + sign(gy) }
    }
}

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    {
        seed: s, rng: Rng.initialize(s + 1), beat: 0, hp: 10, max_hp: 10, level: 1, xp: 0, kills: 0,
        px: 12, py: 6, dx: 0, dy: 0, wand: 1, whip: 0, garlic: 0, magnet: 2,
        enemies: [], gems: [], offer: [], phase: "in_progress", path: "", event: "",
    }
}

init : U64 -> Model
init = |seed| start(seed)

## ---- the horde -----------------------------------------------------------------

gap : U64 -> U64
gap = |beat| if beat / 80 >= 5 { 1 } else { 6 - beat / 80 }

swarm : U64 -> U64
swarm = |beat| 1 + beat / 160

## Draw one monster at an edge cell; none lands on the player.
spawn_one : Model, U64 -> Model
spawn_one = |m, beat| {
    rng = Rng.step(m.rng)
    r = rng / 256
    pos = r / 4
    k = rng / 65536
    kind = if beat >= 300 and k % 5 == 0 { 2 } else if beat >= 120 and k % 3 == 0 { 1 } else { 0 }
    across = U64.to_i64_wrap(pos % 24)
    down = U64.to_i64_wrap(pos % 12)
    edge = r % 4
    spot = if edge == 0 { { x: across, y: 0 } } else if edge == 1 { { x: across, y: height - 1 } } else if edge == 2 { { x: 0, y: down } } else { { x: width - 1, y: down } }
    if spot.x == m.px and spot.y == m.py {
        { ..m, rng }
    } else {
        { ..m, rng, enemies: List.append(m.enemies, { x: spot.x, y: spot.y, hp: kind_hp(kind), kind }) }
    }
}

spawn : Model, U64 -> Model
spawn = |m, beat| if beat % gap(beat) == 0 { List.fold(RocList.indices(swarm(beat)), m, |acc, _| spawn_one(acc, beat)) } else { m }

Stride : { foes : List(Foe), hp : U64 }

## Monsters on their pace step at the player; one that arrives bites and goes.
march : Model, U64 -> Model
march = |m, beat| {
    went = List.fold(m.enemies, { foes: [], hp: m.hp }, |acc, e|
        if beat % kind_pace(e.kind) == 0 {
            next = toward(e.x, e.y, m.px, m.py)
            if next.x == m.px and next.y == m.py {
                { ..acc, hp: if acc.hp > 0 { acc.hp - 1 } else { 0 } }
            } else {
                { ..acc, foes: List.append(acc.foes, { ..e, x: next.x, y: next.y }) }
            }
        } else {
            { ..acc, foes: List.append(acc.foes, e) }
        })
    { ..m, enemies: went.foes, hp: went.hp }
}

## The slain leave gems where they fell.
reap : Model -> Model
reap = |m| List.fold(m.enemies, { ..m, enemies: [] }, |acc, e|
    if e.hp <= 0 {
        { ..acc, gems: List.append(acc.gems, { x: e.x, y: e.y, v: kind_gem(e.kind) }), kills: acc.kills + 1 }
    } else {
        { ..acc, enemies: List.append(acc.enemies, e) }
    })

Aim : { best : I64, at : U64, found : Bool }

wand : Model, U64 -> Model
wand = |m, beat| {
    lvl = m.wand
    every = if lvl >= 3 { 1 } else { 4 - lvl }
    if lvl == 0 or beat % every != 0 {
        m
    } else {
        aim = List.fold_with_index(m.enemies, { best: 0, at: 0, found: Bool.False }, |acc, e, i| {
            d = steps(e.x, e.y, m.px, m.py)
            if d <= 6 and (!acc.found or d < acc.best) { { best: d, at: i, found: Bool.True } } else { acc }
        })
        if aim.found {
            hurt = 1 + U64.to_i64_wrap(lvl / 2)
            reap({ ..m, enemies: List.map_with_index(m.enemies, |e, i| if i == aim.at { { ..e, hp: e.hp - hurt } } else { e }) })
        } else {
            m
        }
    }
}

whip : Model, U64 -> Model
whip = |m, beat|
    if m.whip == 0 or beat % 3 != 0 {
        m
    } else {
        hurt = U64.to_i64_wrap(m.whip)
        reap({ ..m, enemies: List.map(m.enemies, |e| if reach(e.x, e.y, m.px, m.py) <= 1 { { ..e, hp: e.hp - hurt } } else { e }) })
    }

garlic : Model, U64 -> Model
garlic = |m, beat|
    if m.garlic == 0 or beat % 2 != 0 {
        m
    } else {
        ring = U64.to_i64_wrap(m.garlic)
        reap({ ..m, enemies: List.map(m.enemies, |e| if steps(e.x, e.y, m.px, m.py) <= ring { { ..e, hp: e.hp - 1 } } else { e }) })
    }

## Gems in the magnet's reach roll one cell closer; those that reach you count.
gather : Model -> Model
gather = |m| {
    pull = U64.to_i64_wrap(m.magnet)
    List.fold(m.gems, { ..m, gems: [] }, |acc, g| {
        spot = if steps(g.x, g.y, m.px, m.py) <= pull { toward(g.x, g.y, m.px, m.py) } else { { x: g.x, y: g.y } }
        if spot.x == m.px and spot.y == m.py {
            { ..acc, xp: acc.xp + g.v }
        } else {
            { ..acc, gems: List.append(acc.gems, { ..g, x: spot.x, y: spot.y }) }
        }
    })
}

## ---- level ups -------------------------------------------------------------------

open_upgrade : Model, Str -> Bool
open_upgrade = |m, name|
    if name == "wand" { m.wand < 5 }
    else if name == "whip" { m.whip < 5 }
    else if name == "garlic" { m.garlic < 5 }
    else if name == "magnet" { m.magnet < 6 }
    else { Bool.True }

swap : List(Str), U64, U64 -> List(Str)
swap = |items, i, j| {
    a = List.get(items, i) ?? ""
    b = List.get(items, j) ?? ""
    when_set(when_set(items, i, b), j, a)
}

when_set : List(Str), U64, Str -> List(Str)
when_set = |items, index, value|
    match List.set(items, index, value) {
        Ok(updated) => updated
        Err(_) => items
    }

## Up to three distinct upgrades: the front of a partial Fisher-Yates shuffle.
draw_offer : Model -> Model
draw_offer = |m| {
    avail = List.keep_if(upgrades, |u| open_upgrade(m, u))
    n = List.len(avail)
    picks = if n < 3 { n } else { 3 }
    drawn = List.fold(RocList.indices(picks), { rng: m.rng, items: avail }, |acc, i| {
        rng = Rng.step(acc.rng)
        j = i + (rng / 256) % (n - i)
        { rng, items: swap(acc.items, i, j) }
    })
    { ..m, rng: drawn.rng, offer: List.take_first(drawn.items, picks) }
}

take : Model, Str -> Model
take = |m, name|
    if name == "wand" { { ..m, wand: m.wand + 1 } }
    else if name == "whip" { { ..m, whip: m.whip + 1 } }
    else if name == "garlic" { { ..m, garlic: m.garlic + 1 } }
    else if name == "magnet" { { ..m, magnet: m.magnet + 1 } }
    else { { ..m, max_hp: m.max_hp + 3, hp: if m.hp + 3 > m.max_hp + 3 { m.max_hp + 3 } else { m.hp + 3 } } }

## ---- play ----------------------------------------------------------------------

tick : Model -> Model
tick = |m| {
    beat = m.beat + 1
    moved = { ..m, beat, path: "${m.path}.", event: "", px: clamp(m.px + m.dx, 0, width - 1), py: clamp(m.py + m.dy, 0, height - 1) }
    fought = gather(garlic(whip(wand(march(spawn(moved, beat), beat), beat), beat), beat))
    need = 5 * fought.level
    if fought.hp == 0 {
        { ..fought, phase: "lost", event: "The horde overran you." }
    } else {
        leveled = if fought.xp >= need { draw_offer({ ..fought, xp: fought.xp - need, level: fought.level + 1, event: "Level up!" }) } else { fought }
        if beat >= goal { { ..leveled, phase: "won", event: "You outlasted the horde!" } } else { leveled }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

walk : Model, I64, I64, Str -> Model
walk = |m, dx, dy, key| capped({ ..m, dx, dy, path: "${m.path}${key}", event: if key == "x" { "NOTICE: stopped." } else { "NOTICE: heading ${key}." } })

## Invalid input: ERROR feedback only, zero game-state/path change (not taped).
err : Model, Str -> Model
err = |m, msg| { ..m, event: "ERROR: ${msg}" }

pick : Model, Str -> Model
pick = |m, key| {
    n = U64.from_str(key) ?? 0
    if List.len(m.offer) == 0 {
        err(m, "no upgrade on offer; walk with w/a/s/d, x stops.")
    } else if n == 0 {
        err(m, "pick 1, 2 or 3.")
    } else {
        match List.get(m.offer, n - 1) {
            Ok(name) => capped({ ..take(m, name), offer: [], path: "${m.path}${key}", event: "NOTICE: took the ${name}." })
            Err(_) => err(m, "that upgrade is not on offer; pick ${offer_line(m)}.")
        }
    }
}


## Arrow escapes, direction words and space map onto the tape keys, so
## buttons/keyboard/text all record identically. Pause is tape parity:
## an odd count of p in the path means paused (snapshot-safe, no field).
canon : Str -> Str
canon = |key|
    if key == "W" { "w" }
    else if key == "A" { "a" }
    else if key == "S" { "s" }
    else if key == "D" { "d" }
    else if key == "X" { "x" }
    else if key == "P" { "p" }
    else if key == "up" or key == "\u(1b)[A" { "w" }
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
    if key == "reset" { init(m.seed) }
    else if key == "help" { { ..m, event: "NOTICE: GOAL survive ${goal.to_str()} beats. w/a/s/d walk, x stop, p pause, 1/2/3 take an upgrade, reset restarts this seed." } }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1) }
    else if key == "next" { err(m, "next is only after the run ends; reset restarts this seed.") }
    else if m.phase != "in_progress" { err(m, "run over; type next for a new seed or reset to retry this seed.") }
    else if List.len(m.offer) > 0 and !(key == "1" or key == "2" or key == "3") { err(m, "level up paused the horde; pick ${offer_line(m)}.") }
    else if key == "p" or key == "pause" { capped({ ..m, path: "${m.path}p", event: if paused(m) { "NOTICE: resumed." } else { "NOTICE: paused." } }) }
    else if paused(m) { err(m, "paused; p resumes, reset restarts.") }
    else if RocCap.is_beat(key) { if m.path == "" { err(m, "press w/a/s/d or x to start the beat clock.") } else { capped(tick(m)) } }
    else if key == "w" { walk(m, 0, -1, key) }
    else if key == "s" { walk(m, 0, 1, key) }
    else if key == "a" { walk(m, -1, 0, key) }
    else if key == "d" { walk(m, 1, 0, key) }
    else if key == "x" or key == "stop" { walk(m, 0, 0, "x") }
    else if key == "1" or key == "2" or key == "3" { pick(m, key) }
    else { err(m, "unknown command; type help.") }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and List.len(m.offer) == 0 and !(paused(m)), 250)

## ---- view ----------------------------------------------------------------------

square : Model, I64, I64 -> Str
square = |m, row, col|
    if m.px == col and m.py == row {
        if m.phase == "lost" { "X" } else { "@" }
    } else {
        match List.first(List.keep_if(m.enemies, |e| e.x == col and e.y == row)) {
            Ok(e) => kind_glyph(e.kind)
            Err(_) => if List.any(m.gems, |g| g.x == col and g.y == row) { "*" } else { "." }
        }
    }

board_rows : Model -> List(Str)
board_rows = |m| List.map(RocList.indices(12), |r| Str.join_with(List.map(RocList.indices(24), |c| square(m, U64.to_i64_wrap(r), U64.to_i64_wrap(c))), ""))

offer_line : Model -> Str
offer_line = |m| Str.join_with(List.map_with_index(m.offer, |name, i| "${(i + 1).to_str()} ${name}"), "  ")

## Kills and survival, plus a win bonus scaled by remaining HP.
points : Model -> U64
points = |m| m.kills * 10 + m.beat + (if m.phase == "won" { 500 + m.hp * 20 } else { 0 })

grade : Model -> Str
grade = |m| {
    pts = points(m)
    if pts >= 5500 { "S" } else if pts >= 4500 { "A" } else if pts >= 3500 { "B" } else if pts >= 2500 { "C" } else if pts >= 1500 { "D" } else { "F" }
}

buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "Buttons: [next] [reset] [help]" }
    else if List.len(m.offer) == 1 { "Buttons: [1] [reset] [help]" }
    else if List.len(m.offer) == 2 { "Buttons: [1] [2] [reset] [help]" }
    else if List.len(m.offer) >= 3 { "Buttons: [1] [2] [3] [reset] [help]" }
    else if paused(m) { "Buttons: [p] [reset] [help]" }
    else { "Buttons: [w] [a] [s] [d] [x] [p] [reset] [help]" }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if Str.starts_with(m.event, "ERROR") { m.event }
    else if m.phase == "won" { "YOU WIN - you outlasted the horde! Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if m.phase == "lost" and m.event == "Out of moves." { "GAME OVER - out of moves. Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if m.phase == "lost" { "GAME OVER - the horde overran you. Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if paused(m) { "PAUSED. p resumes." }
    else if List.len(m.offer) > 0 { "Level up! Pick: ${offer_line(m)}" }
    else if m.hp <= 3 { "DANGER: HP low - keep away from the horde!" }
    else if List.len(m.enemies) >= 15 { "DANGER: ${List.len(m.enemies).to_str()} foes closing in - keep moving!" }
    else if m.event != "" { m.event }
    else if m.path == "" { "w a s d walk, x stops. Your weapons fire on their own. Last ${goal.to_str()} beats." }
    else { "Keep moving and gather the gems." }

view : Model -> Str
view = |m| {
    head = "HORDE SURVIVAL  Beat ${m.beat.to_str()} of ${goal.to_str()}  HP ${m.hp.to_str()}/${m.max_hp.to_str()}  Level ${m.level.to_str()}  XP ${m.xp.to_str()}/${(5 * m.level).to_str()}  Kills ${m.kills.to_str()}"
    gear = "Wand ${m.wand.to_str()}  Whip ${m.whip.to_str()}  Garlic ${m.garlic.to_str()}  Magnet ${m.magnet.to_str()}  Foes ${List.len(m.enemies).to_str()}  Score ${points(m).to_str()}  Grade ${grade(m)}"
    kinds = if m.beat >= 300 { "bats+zombies+brutes" } else if m.beat >= 120 { "bats+zombies (brutes at 300)" } else { "bats (zombies at 120, brutes at 300)" }
    goal_line = "GOAL: survive ${goal.to_str()} beats. DANGER: ${swarm(m.beat).to_str()} foe(s) every ${gap(m.beat).to_str()} beat(s), ${kinds}; a bite costs 1 HP."
    "${head}\n${goal_line}\n${Str.join_with(board_rows(m), "\n")}\n${gear}\n${notice(m)}\n${buttons(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"horde-survival\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Horde Survival ${m.phase} at beat ${m.beat.to_str()}, ${m.kills.to_str()} kills\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    offer = Str.join_with(List.map(m.offer, quoted), ",")
    gear = "\"wand\":${m.wand.to_str()},\"whip\":${m.whip.to_str()},\"garlic\":${m.garlic.to_str()},\"magnet\":${m.magnet.to_str()}"
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"beat\":${m.beat.to_str()},\"hp\":${m.hp.to_str()},\"max_hp\":${m.max_hp.to_str()},\"level\":${m.level.to_str()},\"xp\":${m.xp.to_str()},\"kills\":${m.kills.to_str()},${gear},\"grade\":\"${grade(m)}\",\"offer\":[${offer}],\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole run.
snapshot : Model -> Str
snapshot = |m| Tape.write_seed("HS1", m.seed, m.path)

restore : Str -> Model
restore = |text| Tape.replay_seed(text, "HS1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 5: a full run to beat 480 with 449 kills and every weapon at level 5.
route_five : Str
route_five = "x...................w..s...x.......s..w..s.w..2x..........................................................................................................................s..x.................d.a..w...x.1.d.w.d.x.....................................................................s..2.x.....d.x.1..................s..x..................................a.s.a.x.w.a.w.x.2w..d.s.d..w.x..w..1s.x.d.w.x....a.w..a.w.1x.........a.w.a.w...d.3w.s.x....w.....a.w..2d.w........s.x.s.x..a..s.x.....d.a.d.x.2..s.d.x..............d.x.3.w.x...s.x.w.a.w.x.2s.x.a.x.s.x...........s.d.x.2.a..w.d.x.....a.w..s.x.2s...."

## Seed 0: standing still, always taking the first offer, falls at beat 220.
idle_zero : Str
idle_zero = "x...............................................................................................................................................................................1............................................."

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

foe : I64, I64, I64, U64 -> Foe
foe = |x, y, hp, kind| { x, y, hp, kind }

expect {
    out = play(init(5), route_five)
    out.phase == "won" and out.beat == 480 and out.hp == 7 and out.level == 15 and out.kills == 449
    and out.wand == 5 and out.whip == 5 and out.garlic == 5 and out.magnet == 2
    and restore(snapshot(out)) == out and Str.contains(view(out), "you outlasted the horde")
}
expect {
    idle = play(init(0), idle_zero)
    idle.phase == "lost" and idle.beat == 220 and idle.kills == 39 and idle.level == 2 and idle.max_hp == 13 and idle.hp == 0
    and Str.contains(view(idle), "GAME OVER") and Str.contains(view(idle), "Grade F") and restore(snapshot(idle)) == idle
}

# Beats wait for the first key; walking stops at the wall.
expect play(init(0), "....").beat == 0 and play(init(0), "....").path == "" and Str.contains(view(play(init(0), ".")), "ERROR") and init(0).rng == 1 and init(95) == init(5)
expect {
    walked = play(init(0), "d..")
    walked.px == 14 and walked.py == 6 and walked.beat == 2
}
expect {
    up = play(init(0), "w${dots(12)}")
    up.px == 12 and up.py == 0 and up.kills == 1 and up.enemies == [foe(20, 0, 1, 0)] and up.gems == [{ x: 15, y: 0, v: 1 }]
}

# The first bat spawns on beat 6 from the shared stream and the wand drops it.
expect {
    first = play(init(0), "x${dots(10)}")
    first.rng == Rng.step(1) and first.kills == 1 and first.enemies == [] and first.gems == [{ x: 15, y: 3, v: 1 }]
}

# A monster that reaches you bites for 1 and is gone.
expect {
    bit = tick({ ..init(0), beat: 1, enemies: [foe(13, 6, 1, 0), foe(12, 4, 3, 1)] })
    bit.hp == 9 and bit.enemies == [foe(12, 5, 3, 1)] and bit.kills == 0
}

# Whip and garlic on beat 6: a zombie and a bat fall, their gems roll in.
expect {
    hit = tick({ ..init(0), beat: 5, wand: 0, whip: 2, garlic: 2, enemies: [foe(14, 7, 3, 1), foe(12, 9, 1, 0), foe(0, 0, 6, 2)] })
    hit.kills == 2 and hit.enemies == [foe(1, 0, 6, 2), foe(16, 1, 1, 0)] and hit.gems == [{ x: 12, y: 7, v: 2 }, { x: 12, y: 7, v: 1 }]
}

# Level ups pause the beat and offer up to three open upgrades.
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    up.level == 2 and up.xp == 0 and up.offer == ["whip", "wand", "heart"] and update(up, 1, "tick").path == up.path and Str.contains(view(update(up, 1, "tick")), "ERROR")
    and (wants(up) == "{}") and Str.contains(view(up), "1 whip  2 wand  3 heart")
}
expect draw_offer({ ..init(0), wand: 5, whip: 5, garlic: 5 }).offer == ["heart", "magnet"]
expect draw_offer({ ..init(0), wand: 5, whip: 5, garlic: 5, magnet: 6 }).offer == ["heart"]
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    took = update(up, 1, "1")
    took.whip == 1 and took.offer == [] and update(up, 1, "4").offer == up.offer and Str.contains(view(update(up, 1, "4")), "ERROR") and Str.contains(view(update(up, 1, "w")), "ERROR") and update(up, 1, "w").path == up.path
    and update({ ..up, hp: 9 }, 1, "3").hp == 12 and update({ ..up, hp: 9 }, 1, "3").max_hp == 13
}

expect {
    out = play(init(5), route_five)
    update(out, 1, "d").phase == "won" and update(out, 1, "d").path == out.path and Str.contains(view(update(out, 1, "d")), "ERROR") and update(out, 1, "reset") == init(5) and Str.contains(view(out), "YOU WIN") and Str.contains(view(out), "Grade S")
}
expect restore(snapshot(play(init(7), "dd.w..x."))) == play(init(7), "dd.w..x.")
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("HS1") == init(0) and restore("HS100d.") == init(0) and restore("bad") == init(0) and restore("HS199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"won\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !Str.contains(wants(init(0)), "time.tick")

expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
expect {
    held = play(init(0), "dp")
    paused(held) and update(held, 1, "tick").beat == held.beat and Str.contains(view(update(held, 1, "tick")), "ERROR") and Str.contains(view(held), "Buttons: [p] [reset] [help]") and !(paused(play(held, "p"))) and restore(snapshot(held)) == held
}
expect {
    idle = play(init(0), idle_zero)
    update(idle, 1, "next") == start(1) and Str.contains(view(idle), "Buttons: [next] [reset] [help]") and Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [p] [reset] [help]") and Str.contains(view(init(0)), "GOAL: survive 480 beats") and Str.contains(view({ ..init(0), hp: 2, path: "d" }), "DANGER")
}

# Arcade pass: button-label-only routes (w/a/s/d/x/1/2/3; dots are host beats)
# win and lose to completion; invalid input errors with zero game change.
expect {
    out = play(init(5), route_five)
    idle = play(init(0), idle_zero)
    out.phase == "won" and idle.phase == "lost"
    and Str.contains(records(out), "\"grade\":\"S\"") and Str.contains(records(idle), "\"grade\":\"F\"")
}
expect {
    m = play(init(0), "d..")
    bad = update(m, 1, "jump")
    bad.path == m.path and bad.beat == m.beat and bad.hp == m.hp and bad.enemies == m.enemies
    and Str.contains(view(bad), "ERROR") and Str.contains(view(update(m, 1, "1")), "ERROR")
    and Str.contains(view(update(m, 1, "next")), "ERROR") and Str.contains(view(update(m, 1, "help")), "NOTICE: GOAL")
    and update(m, 1, "help").path == m.path and update(m, 1, "W") == update(m, 1, "w")
}
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    Str.contains(view(up), "Buttons: [1] [2] [3] [reset] [help]")
    and update(up, 1, "p").path == up.path and Str.contains(view(update(up, 1, "p")), "ERROR")
}
