import lib.RocCap
import rng.Rng
import lib.RocList
import kit.Tape

# Missile Command: defend six cities with three silos.
#
# Warheads fall from the sky toward the cities and silos on the ground row.
# Move the crosshair with W A S D (or the arrow keys / [Up] [Down] [Left]
# [Right] buttons) and launch an interceptor from the left, middle or right
# silo with J K L, or from the nearest silo with stock with F ([Fire]).
# Capitals and words canonicalise to the same tape tokens, so snapshots and
# replays are unchanged. [Restart] replays the seed; [Next] starts seed + 1.
# An interceptor flies two cells a beat and bursts where the crosshair stood;
# its cloud grows from radius 1 to 2 and back over four beats. Every warhead
# caught in a cloud is destroyed for 25 points and bursts in a smaller cloud
# of its own, so one well-placed shot can set off a chain. From the second wave
# some warheads are MIRVs (V): on row 5 they split, sending two more warheads
# at targets of their own. A warhead that lands destroys the city or silo it
# was aimed at, and a destroyed silo loses its stock for the wave.
#
# Five waves of 8, 10, 12, 14 and 16 warheads fall faster each wave. A wave
# ends when the sky is clear; each surviving city scores 100 and each unspent
# interceptor 5, then the silos are rebuilt and restocked with 10 each. Losing
# every city ends the game; surviving the fifth wave wins.
#
# Where each warhead starts, what it aims at, which ones split and where their
# children go all come from one xorshift stream seeded by the run, so a seed
# and the keys pressed replay exactly.
Warhead : { sx : I64, sy : I64, tx : I64, k : I64, n : I64, mirv : Bool }
Shot : { sx : I64, sy : I64, tx : I64, ty : I64, t : I64, n : I64 }
Blast : { x : I64, y : I64, age : U64, kind : U64 }
Spot : { x : I64, y : I64 }

Model : {
    seed : U64, rng : U64, beat : U64, wave : U64, wave_beat : U64, spawned : U64, score : U64,
    cx : I64, cy : I64, cities : List(Bool), silos : List(Bool), ammo : List(U64),
    warheads : List(Warhead), shots : List(Shot), blasts : List(Blast), kills : U64,
    phase : Str, path : Str, event : Str, paused : Bool, show_help : Bool,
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
width = 25

ground : I64
ground = 13

split_row : I64
split_row = 5

last_wave : U64
last_wave = 5

max_path : U64
max_path = 8000

seed_count : U64
seed_count = 90

stock : U64
stock = 10

silo_xs : List(I64)
silo_xs = [2, 12, 22]

city_xs : List(I64)
city_xs = [5, 7, 9, 15, 17, 19]

aim_xs : List(I64)
aim_xs = [2, 5, 7, 9, 12, 15, 17, 19, 22]

quota : U64 -> U64
quota = |wave| 6 + 2 * wave

gap : U64 -> U64
gap = |wave| if wave >= 5 { 3 } else { 8 - wave }

pace : U64 -> U64
pace = |wave| if wave == 1 { 4 } else if wave == 2 { 3 } else { 2 }

## Cloud radius by age: an interceptor's grows 1, 2, 2, 1; a warhead's bursts 1, 1.
radius : Blast -> I64
radius = |b| {
    sizes = if b.kind == 0 { [1, 2, 2, 1] } else { [1, 1] }
    List.get(sizes, b.age) ?? -1
}

lifetime : U64 -> U64
lifetime = |kind| if kind == 0 { 4 } else { 2 }




index_of : List(I64), I64 -> U64
index_of = |xs, v| List.fold_with_index(xs, 99, |acc, x, i| if acc == 99 and x == v { i } else { acc })

count_true : List(Bool) -> U64
count_true = |xs| List.fold(xs, 0, |acc, b| if b { acc + 1 } else { acc })

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |acc, v| acc + v)

clamp : I64, I64, I64 -> I64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

cheb : I64, I64, I64, I64 -> I64
cheb = |ax, ay, bx, by| {
    dx = I64.abs(ax - bx)
    dy = I64.abs(ay - by)
    if dx > dy { dx } else { dy }
}

## A straight line from a to b, k steps of n along.
lerp : I64, I64, I64, I64 -> I64
lerp = |a, b, k, n|
    if n == 0 { b }
    else if b >= a { a + (b - a) * k // n }
    else { a - (a - b) * k // n }

warhead_at : Warhead -> Spot
warhead_at = |w| { x: lerp(w.sx, w.tx, w.k, w.n), y: w.sy + w.k }

shot_at : Shot -> Spot
shot_at = |s| { x: lerp(s.sx, s.tx, s.t, s.n), y: lerp(s.sy, s.ty, s.t, s.n) }

warhead : I64, I64, I64, Bool -> Warhead
warhead = |sx, sy, tx, mirv| { sx, sy, tx, k: 0, n: ground - sy, mirv }

in_cloud : List(Blast), I64, I64 -> Bool
in_cloud = |blasts, x, y| List.any(blasts, |b| cheb(x, y, b.x, b.y) <= radius(b))

## ---- start -----------------------------------------------------------------------

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    {
        seed: s, rng: Rng.initialize(s + 1), beat: 0, wave: 1, wave_beat: 0, spawned: 0, score: 0,
        cx: 12, cy: 6, cities: List.repeat(Bool.True, 6), silos: List.repeat(Bool.True, 3), ammo: List.repeat(stock, 3),
        warheads: [], shots: [], blasts: [], kills: 0, phase: "in_progress", path: "", event: "",
        paused: Bool.False, show_help: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed)

## ---- launching -------------------------------------------------------------------

fire : Model, U64 -> Model
fire = |m, i| {
    left = List.get(m.ammo, i) ?? 0
    if !(List.get(m.silos, i) ?? Bool.False) or left == 0 {
        m
    } else {
        sx = List.get(silo_xs, i) ?? 0
        sy = ground - 1
        reach = (cheb(sx, sy, m.cx, m.cy) + 1) // 2
        shot = { sx, sy, tx: m.cx, ty: m.cy, t: 0, n: if reach < 1 { 1 } else { reach } }
        { ..m, ammo: RocList.replace_at(m.ammo, i, left - 1), shots: List.append(m.shots, shot) }
    }
}

## The armed silo closest to the crosshair, leftmost on a tie, or 3 when none is.
nearest : Model -> U64
nearest = |m| {
    best = List.fold(RocList.indices(3), { at: 3, d: 1000 }, |acc, i| {
        armed = (List.get(m.silos, i) ?? Bool.False) and (List.get(m.ammo, i) ?? 0) > 0
        d = I64.abs((List.get(silo_xs, i) ?? 0) - m.cx)
        if armed and d < acc.d { { at: i, d } } else { acc }
    })
    best.at
}

## ---- a beat ------------------------------------------------------------------------

## A landing warhead announces what it took; rubble hit again stays silent.
strike : Model, I64 -> Model
strike = |m, tx| {
    c = index_of(city_xs, tx)
    s = index_of(silo_xs, tx)
    if c < 99 and (List.get(m.cities, c) ?? Bool.False) {
        hit = { ..m, cities: RocList.replace_at(m.cities, c, Bool.False) }
        { ..hit, event: "A city has fallen — ${count_true(hit.cities).to_str()} left!" }
    } else if s < 99 and (List.get(m.silos, s) ?? Bool.False) {
        { ..m, silos: RocList.replace_at(m.silos, s, Bool.False), ammo: RocList.replace_at(m.ammo, s, 0), event: "Silo destroyed — its stock is lost!" }
    } else {
        m
    }
}

fly_shots : Model -> Model
fly_shots = |m| {
    out = List.fold(m.shots, { shots: [], blasts: m.blasts }, |acc, s| {
        t = s.t + 1
        if t >= s.n {
            { ..acc, blasts: List.append(acc.blasts, { x: s.tx, y: s.ty, age: 0, kind: 0 }) }
        } else {
            { ..acc, shots: List.append(acc.shots, { ..s, t }) }
        }
    })
    { ..m, shots: out.shots, blasts: out.blasts }
}

fall : Model -> Model
fall = |m|
    if m.beat % pace(m.wave) != 0 {
        m
    } else {
        List.fold(m.warheads, { ..m, warheads: [] }, |acc, old| {
            w = { ..old, k: old.k + 1 }
            at = warhead_at(w)
            if w.k >= w.n {
                strike(acc, w.tx)
            } else if w.mirv and at.y == split_row {
                r1 = Rng.step(acc.rng)
                r2 = Rng.step(r1)
                t1 = List.get(aim_xs, (r1 // 256) % 9) ?? 12
                t2 = List.get(aim_xs, (r2 // 256) % 9) ?? 12
                kids = [{ ..w, mirv: Bool.False }, warhead(at.x, at.y, t1, Bool.False), warhead(at.x, at.y, t2, Bool.False)]
                { ..acc, rng: r2, warheads: List.concat(acc.warheads, kids) }
            } else {
                { ..acc, warheads: List.append(acc.warheads, w) }
            }
        })
    }

burst : Model -> Model
burst = |m| {
    out = List.fold(m.warheads, { alive: [], chain: [], score: m.score, kills: m.kills }, |acc, w| {
        at = warhead_at(w)
        if in_cloud(m.blasts, at.x, at.y) {
            { ..acc, score: acc.score + 25, kills: acc.kills + 1, chain: List.append(acc.chain, { x: at.x, y: at.y, age: 0, kind: 1 }) }
        } else {
            { ..acc, alive: List.append(acc.alive, w) }
        }
    })
    aged = List.keep_if(List.map(m.blasts, |b| { ..b, age: b.age + 1 }), |b| b.age < lifetime(b.kind))
    { ..m, warheads: out.alive, blasts: List.concat(aged, out.chain), score: out.score, kills: out.kills }
}

spawn : Model -> Model
spawn = |m|
    if m.spawned >= quota(m.wave) or m.wave_beat % gap(m.wave) != 0 {
        m
    } else {
        next = Rng.step(m.rng)
        r = next // 256
        sx = U64.to_i64_wrap(r % 25)
        tx = List.get(aim_xs, (r // 32) % 9) ?? 12
        mirv = m.wave >= 2 and (r // 1024) % 4 == 0
        { ..m, rng: next, spawned: m.spawned + 1, warheads: List.append(m.warheads, warhead(sx, 0, tx, mirv)) }
    }

wave_end : Model -> Model
wave_end = |m|
    if m.spawned < quota(m.wave) or List.len(m.warheads) > 0 or List.len(m.shots) > 0 or List.len(m.blasts) > 0 {
        m
    } else {
        bonus = 100 * count_true(m.cities) + 5 * total(m.ammo)
        paid = { ..m, score: m.score + bonus }
        if m.wave >= last_wave {
            { ..paid, phase: "won", event: "The cities held through every wave!" }
        } else {
            {
                ..paid,
                wave: m.wave + 1, wave_beat: 0, spawned: 0,
                silos: List.repeat(Bool.True, 3), ammo: List.repeat(stock, 3),
                event: "Wave ${m.wave.to_str()} cleared: ${bonus.to_str()} bonus.",
            }
        }
    }

tick : Model -> Model
tick = |m| {
    moved = burst(fall(fly_shots({ ..m, beat: m.beat + 1, wave_beat: m.wave_beat + 1, path: "${m.path}.", event: "" })))
    if count_true(moved.cities) == 0 {
        { ..moved, phase: "lost", event: "Every city has fallen." }
    } else {
        wave_end(spawn(moved))
    }
}

capped : Model -> Model
capped = |m|
    if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path {
        { ..m, phase: "lost", event: "Out of moves." }
    } else {
        m
    }

keyed : Model, Str -> Model
keyed = |m, key| capped({ ..m, path: "${m.path}${key}" })

aim : Model, I64, I64 -> Model
aim = |m, dx, dy| { ..m, cx: clamp(m.cx + dx, 0, width - 1), cy: clamp(m.cy + dy, 0, ground - 2) }

## G snaps the crosshair to a lead point under the lowest warhead, so a
## shot fired at once bursts in its path; Q E Z C leap five cells diagonally.
## One-cell nudges alone could not cross a 25-wide sky in time.
track : Model -> Model
track = |m| {
    lowest = List.fold(m.warheads, { x: -1, y: -1 }, |acc, w| {
        at = warhead_at(w)
        if at.y > acc.y { at } else { acc }
    })
    if lowest.x < 0 { m } else { { ..m, cx: lowest.x, cy: clamp(lowest.y + 1, 0, ground - 2) } }
}

launch : Model, U64, Str -> Model
launch = |m, i, key| {
    fired = fire(m, i)
    if fired == m { m } else { keyed(fired, key) }
}

## Word, arrow and capital aliases canonicalise to the existing tape tokens,
## so a button press, a capital and the plain key all record identically and
## old snapshots replay exactly as before.
canon : Str -> Str
canon = |key|
    if key == "W" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "arrowup" or key == "↑" { "w" }
    else if key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "arrowdown" or key == "↓" { "s" }
    else if key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "ArrowLeft" or key == "arrowleft" or key == "←" { "a" }
    else if key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "arrowright" or key == "→" { "d" }
    else if key == "Q" or key == "up-left" or key == "UpLeft" { "q" }
    else if key == "E" or key == "up-right" or key == "UpRight" { "e" }
    else if key == "Z" or key == "down-left" or key == "DownLeft" { "z" }
    else if key == "C" or key == "down-right" or key == "DownRight" { "c" }
    else if key == "J" or key == "fire-left" or key == "FireLeft" { "j" }
    else if key == "K" or key == "fire-middle" or key == "FireMiddle" or key == "fire-center" { "k" }
    else if key == "L" or key == "fire-right" or key == "FireRight" { "l" }
    else if key == "F" or key == "fire" or key == "Fire" or key == "FIRE" or key == "shoot" or key == "Shoot" or key == "space" or key == "Space" or key == " " or key == "enter" or key == "Enter" { "f" }
    else if key == "G" or key == "track" or key == "Track" or key == "TRACK" { "g" }
    else if key == "restart" or key == "Restart" or key == "RESTART" or key == "r" or key == "R" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" or key == "new" or key == "New" { "next" }
    else if key == "Tick" or key == "TICK" { "tick" }
    else if key == "P" { "p" }
    else if key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "Resume" or key == "RESUME" { "resume" }
    else if key == "Help" or key == "HELP" or key == "?" { "help" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    k = canon(key)
    if k == "reset" { init(m.seed) }
    else if k == "next" { init(m.seed + 1) }
    else if k == "help" { { ..m, show_help: !m.show_help } }
    else if m.phase != "in_progress" { m }
    else if k == "p" { { ..m, paused: !m.paused } }
    else if k == "pause" { { ..m, paused: Bool.True } }
    else if k == "resume" { { ..m, paused: Bool.False } }
    else if m.paused { m }
    else if RocCap.is_beat(k) { if m.path == "" { m } else { capped(tick(m)) } }
    else if k == "w" { keyed(aim({ ..m, show_help: Bool.False }, 0, -1), k) }
    else if k == "s" { keyed(aim({ ..m, show_help: Bool.False }, 0, 1), k) }
    else if k == "a" { keyed(aim({ ..m, show_help: Bool.False }, -1, 0), k) }
    else if k == "d" { keyed(aim({ ..m, show_help: Bool.False }, 1, 0), k) }
    else if k == "j" { launch({ ..m, show_help: Bool.False }, 0, k) }
    else if k == "k" { launch({ ..m, show_help: Bool.False }, 1, k) }
    else if k == "l" { launch({ ..m, show_help: Bool.False }, 2, k) }
    else if k == "f" { launch({ ..m, show_help: Bool.False }, nearest(m), k) }
    else if k == "g" { if track(m) == m { m } else { keyed(track({ ..m, show_help: Bool.False }), k) } }
    else if k == "q" { keyed(aim({ ..m, show_help: Bool.False }, -5, -5), k) }
    else if k == "e" { keyed(aim({ ..m, show_help: Bool.False }, 5, -5), k) }
    else if k == "z" { keyed(aim({ ..m, show_help: Bool.False }, -5, 5), k) }
    else if k == "c" { keyed(aim({ ..m, show_help: Bool.False }, 5, 5), k) }
    else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 200)

## ---- view ----------------------------------------------------------------------------

ground_square : Model, I64 -> Str
ground_square = |m, x| {
    c = index_of(city_xs, x)
    s = index_of(silo_xs, x)
    if c < 99 {
        if List.get(m.cities, c) ?? Bool.False { "C" } else { "_" }
    } else if s < 99 {
        if !(List.get(m.silos, s) ?? Bool.False) { "x" } else if (List.get(m.ammo, s) ?? 0) > 0 { "A" } else { "a" }
    } else {
        "="
    }
}

square : Model, I64, I64 -> Str
square = |m, x, y| {
    falling = List.keep_if(m.warheads, |w| warhead_at(w) == { x, y })
    if x == m.cx and y == m.cy { "+" }
    else if List.len(falling) > 0 { if List.any(List.take_first(falling, 1), |w| w.mirv) { "V" } else { "v" } }
    else if List.any(m.shots, |s| shot_at(s) == { x, y }) { "^" }
    else if in_cloud(m.blasts, x, y) { "*" }
    else if y == ground { ground_square(m, x) }
    else { "." }
}

board_rows : Model -> List(Str)
board_rows = |m| List.map(RocList.indices(14), |r| Str.join_with(List.map(RocList.indices(25), |c| square(m, U64.to_i64_wrap(c), U64.to_i64_wrap(r))), ""))

notice : Model -> Str
notice = |m| {
    low = List.count_if(m.warheads, |w| warhead_at(w).y >= ground - 3)
    mirv = List.any(m.warheads, |w| w.mirv)
    bonus = 100 * count_true(m.cities) + 5 * total(m.ammo)
    if m.phase != "in_progress" { "${m.event} [Next] for a new seed, [Restart] to replay this one." }
    else if m.paused { "PAUSED  [Resume] P/resume  [Reset] restart  [Help] ?" }
    else if m.event != "" { m.event }
    else if low > 0 { "DANGER: ${low.to_str()} warhead(s) about to land — G tracks the lowest!" }
    else if total(m.ammo) == 0 { "No interceptors left in the silos — ride out the wave!" }
    else if mirv { "MIRV (V) in the sky — burst it before row 5 or it splits into three!" }
    else if m.path == "" { "Press a key to start the first wave. Hint: lead each warhead — burst where it will be, and clouds chain." }
    else { "Wave ${m.wave.to_str()}: ${(quota(m.wave) - m.spawned).to_str()} warheads still to launch. Bonus if the sky clears now: ${bonus.to_str()}." }
}

view : Model -> Str
view = |m| {
    stocks = Str.join_with(List.map(m.ammo, |a| a.to_str()), " ")
    paused_note = if m.paused { "  PAUSED" } else { "" }
    help_line = if m.show_help { "\nHelp: WASD/arrows aim, QEZC leap, G tracks lowest, JKL/F fire, P pause, ? help, R restart, N next seed." } else { "" }
    head = "MISSILE COMMAND  Wave ${m.wave.to_str()} of 5  Beat ${m.beat.to_str()}  Cities ${count_true(m.cities).to_str()}  Silos ${stocks}  Kills ${m.kills.to_str()}  Score ${m.score.to_str()}${paused_note}"
    "${head}\n${Str.join_with(board_rows(m), "\n")}\n${notice(m)}${help_line}\nGoal: keep a city alive through wave 5 — 25 per warhead, 100 per city and 5 per spare interceptor each wave.\n[Up] [Down] [Left] [Right] [Fire] [Track] [Restart] [Next]\nW A S D / arrows aim  Q E Z C leap  G track lowest  J K L fire silo  F fire nearest  P pause  ? help  R restart  N next seed"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

flags : List(Bool) -> Str
flags = |xs| Str.join_with(List.map(xs, |b| if b { "true" } else { "false" }), ",")

records : Model -> Str
records = |m| {
    pts = m.score.to_str()
    paused_json = if m.paused { "true" } else { "false" }
    result = "{\"app_id\":\"missile-command\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Missile Command ${m.phase} in wave ${m.wave.to_str()} at beat ${m.beat.to_str()} with ${count_true(m.cities).to_str()} cities\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    ammo = Str.join_with(List.map(m.ammo, |a| a.to_str()), ",")
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"paused\":${paused_json},\"score\":${pts},\"p1\":${pts},\"wave\":${m.wave.to_str()},\"beat\":${m.beat.to_str()},\"cities\":[${flags(m.cities)}],\"silos\":[${flags(m.silos)}],\"ammo\":[${ammo}],\"warheads\":${List.len(m.warheads).to_str()},\"kills\":${m.kills.to_str()},\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot --------------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole run. MC2 preserves paused state without altering path.
snapshot : Model -> Str
snapshot = |m| Tape.write_seed(if m.paused { "MC2" } else { "MC1" }, m.seed, m.path)

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "MC2") {
        match Tape.replay_seed(text, "MC2", { seeds: seed_count, budget: max_path }, start, step_key, |m| Tape.write_seed("MC2", m.seed, m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        Tape.replay_seed(text, "MC1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) ?? init(0)
    }

## ---- tests -------------------------------------------------------------------

## Seed 5: every city survives all five waves by beat 317.
route_five : Str
route_five = "f.......ddddddddddwwwwwwk..............aaaaaaaaaaaaaaaaaasj..............dddddddddddddddddwk.......aaaaaaaaaaaaaj.......aaaaaj.......dddddddddddddddddddddk...............aaaaaaaaaaaaaasj....dsl..............aaaaaawj....dsl..ddddddddwj............ddddj............aaaaaaaaaaaaaaaj..............ddddddddddddddddsk..........aaaaaaaaaaj..........ddddddddddddddk.....aaaaaaaaaaaaaaaaaaaawj...j............dddddddddddddddsk.....aaaaj..........dwk.............aaaaaaaaasj..ddssssl......ddddddddddddddddwwwwk....aaaaaaaaaaaj....aaaaaaaaassj....wwl............ddddddddj....aaaaaaaaaaaaj.wj...sk.ddddddddddddddddddddk...........aaaaaaaaaaaaaaaj...........aaawj...dddddddddddsj..j.aaaaaaaawj.ddssl...........dddddddddddddddwwk.wk.aassssk....aaaaaaaawwwj..j..........ddddddddddddk...aaaaaaaaasj......aaaaaaaaaaj........"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

falling : I64, I64 -> Warhead
falling = |x, y| { sx: x, sy: y, tx: x, k: 0, n: ground - y, mirv: Bool.False }

all_up : List(Bool)
all_up = List.repeat(Bool.True, 6)

expect {
    out = play(init(5), route_five)
    out.phase == "won" and out.beat == 317 and out.wave == 5 and out.score == 5015
    and out.cities == all_up and out.ammo == [2, 6, 9]
    and restore(snapshot(out)) == out and Str.contains(view(out), "The cities held through every wave!")
    and List.get(board_rows(out), 13) == Ok("==A==C=C=C==A==C=C=C==A==")
}

# Holding fire, the last city falls on beat 207 in the second wave.
expect {
    idle = play(init(0), "s${dots(400)}")
    idle.phase == "lost" and idle.beat == 207 and idle.wave == 2 and idle.score == 400
    and idle.cities == List.repeat(Bool.False, 6) and idle.silos == [Bool.False, Bool.True, Bool.False]
    and Str.contains(view(idle), "Every city has fallen.") and restore(snapshot(idle)) == idle
}

# A fresh game waits for a key; the first warhead launches on the seventh beat.
expect {
    fresh = init(0)
    fresh.rng == 1 and fresh.cx == 12 and fresh.cy == 6 and fresh.ammo == [10, 10, 10]
    and play(fresh, "....") == fresh and init(95) == init(5)
    and List.get(board_rows(fresh), 13) == Ok("==A==C=C=C==A==C=C=C==A==")
}
expect {
    early = play(init(0), "s${dots(6)}")
    first = play(init(0), "s${dots(7)}")
    early.warheads == [] and first.rng == Rng.step(1)
    and first.warheads == [{ sx: 16, sy: 0, tx: 7, k: 0, n: 13, mirv: Bool.False }]
    and List.first(board_rows(first)) == Ok("................v........")
    and List.get(board_rows(first), 7) == Ok("............+............")
}

# F launches from the nearest armed silo; an interceptor flies two cells a beat.
expect {
    shot = update(init(0), 1, "f")
    dry = { ..init(0), ammo: [0, 0, 0] }
    shot.shots == [{ sx: 12, sy: 12, tx: 12, ty: 6, t: 0, n: 3 }] and shot.ammo == [10, 9, 10] and shot.path == "f"
    and update(dry, 1, "f") == dry and update(dry, 1, "j") == dry
    and nearest({ ..init(0), cx: 3, silos: [Bool.False, Bool.True, Bool.True] }) == 1 and nearest(dry) == 3
}
expect {
    far = play(init(0), "wwwwwwk..")
    far.cy == 0 and far.shots == [{ sx: 12, sy: 12, tx: 12, ty: 0, t: 2, n: 6 }] and far.ammo == [10, 9, 10]
}

# The crosshair stays in the sky.
expect {
    up = play(init(0), "wwwwwwwwww")
    down = play(init(0), "ssssssssssdddddddddddddddddddd")
    up.cy == 0 and up.path == "wwwwwwwwww" and down.cy == 11 and down.cx == 24
}

# A MIRV splits on row 5 into itself and two more warheads.
expect {
    m = { ..play(init(0), "s"), beat: 3, warheads: [{ sx: 4, sy: 0, tx: 7, k: 4, n: 13, mirv: Bool.True }] }
    split = update(m, 1, "tick")
    split.rng == Rng.step(Rng.step(1))
    and split.warheads == [
        { sx: 4, sy: 0, tx: 7, k: 5, n: 13, mirv: Bool.False },
        { sx: 5, sy: 5, tx: 5, k: 0, n: 8, mirv: Bool.False },
        { sx: 5, sy: 5, tx: 9, k: 0, n: 8, mirv: Bool.False },
    ]
}

# A cloud catches one warhead, whose own burst catches the next.
expect {
    m = { ..play(init(0), "s"), beat: 4, warheads: [falling(12, 3), falling(13, 3)], blasts: [{ x: 10, y: 3, age: 0, kind: 0 }] }
    one = update(m, 1, "tick")
    two = update(one, 1, "tick")
    three = update(two, 1, "tick")
    one.warheads == [falling(12, 3), falling(13, 3)] and one.score == 0
    and two.warheads == [falling(13, 3)] and two.score == 25 and two.blasts == [{ x: 10, y: 3, age: 2, kind: 0 }, { x: 12, y: 3, age: 0, kind: 1 }]
    and three.warheads == [] and three.score == 50
    and three.blasts == [{ x: 10, y: 3, age: 3, kind: 0 }, { x: 12, y: 3, age: 1, kind: 1 }, { x: 13, y: 3, age: 0, kind: 1 }]
}

# A landing warhead destroys its city, or its silo and the silo's stock.
expect {
    base = { ..play(init(0), "s"), beat: 3 }
    silo = update({ ..base, warheads: [{ sx: 12, sy: 0, tx: 12, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    city = update({ ..base, warheads: [{ sx: 5, sy: 0, tx: 5, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    silo.silos == [Bool.True, Bool.False, Bool.True] and silo.ammo == [10, 0, 10] and silo.warheads == [] and silo.cities == all_up
    and city.cities == [Bool.False, Bool.True, Bool.True, Bool.True, Bool.True, Bool.True]
    and update(silo, 1, "k") == silo and List.get(board_rows(silo), 13) == Ok("==A==C=C=C==x==C=C=C==A==")
}

expect {
    out = play(init(5), route_five)
    update(out, 1, "d") == out and update(out, 1, "tick") == out and update(out, 1, "reset") == init(5)
}
expect restore(snapshot(play(init(7), "dd.s..f.jk."))) == play(init(7), "dd.s..f.jk.")
expect restore("${snapshot(play(init(0), "s."))}W") == init(0)
expect restore("MC1") == init(0) and restore("MC100s.") == init(0) and restore("bad") == init(0) and restore("MC199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"won\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(records(init(0)), "\"players\":[\"p1\"]") and Str.contains(records(init(0)), "\"ammo\":[10,10,10]")
expect Str.contains(wants(play(init(0), "s")), "time.tick:200") and !Str.contains(wants(init(0)), "time.tick")
## Capitals, words and arrows canonicalise to the plain tape tokens.
expect {
    up = update(init(0), 1, "w")
    update(init(0), 1, "W") == up and update(init(0), 1, "Up") == up
    and update(init(0), 1, "up") == up and update(init(0), 1, "ArrowUp") == up and up.path == "w"
    and update(init(0), 1, "Down").path == "s" and update(init(0), 1, "ArrowLeft").path == "a"
    and update(init(0), 1, "Right").path == "d" and update(init(0), 1, "Fire") == update(init(0), 1, "f")
    and update(init(0), 1, " ").path == "f" and update(init(0), 1, "fire-left") == update(init(0), 1, "j")
    and restore(snapshot(update(init(0), 1, "ArrowUp"))) == up
}
## G tracks the lowest warhead with a one-row lead; Q E Z C leap the sky.
expect {
    m = { ..play(init(0), "s"), warheads: [falling(3, 4), falling(20, 9)] }
    tracked = update(m, 1, "g")
    tracked.cx == 20 and tracked.cy == 10 and update(init(0), 1, "g") == init(0)
    and play(init(0), "e").cx == 17 and play(init(0), "e").cy == 1
    and play(init(0), "z").cx == 7 and play(init(0), "z").cy == 11
    and Str.contains(view({ ..m, warheads: [falling(5, 11)] }), "DANGER")
}

## Playing to completion, then Next starts seed + 1 and Restart replays the seed.
expect {
    out = play(init(5), route_five)
    out.phase == "won" and update(out, 1, "next") == init(6) and update(out, 1, "Next") == init(6)
    and update(out, 1, "n") == init(6) and update(out, 1, "restart") == init(5) and update(out, 1, "R") == init(5)
    and update(play(init(89), "s"), 1, "next") == init(0)
    and Str.contains(view(out), "[Next] for a new seed")
}

## A landing warhead announces the loss; rubble hit again stays silent.
expect {
    base = { ..play(init(0), "s"), beat: 3 }
    city = update({ ..base, warheads: [{ sx: 5, sy: 0, tx: 5, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    silo = update({ ..base, warheads: [{ sx: 12, sy: 0, tx: 12, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    rubble = update({ ..base, cities: [Bool.False, Bool.True, Bool.True, Bool.True, Bool.True, Bool.True], warheads: [{ sx: 5, sy: 0, tx: 5, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    Str.contains(view(city), "A city has fallen — 5 left!")
    and Str.contains(view(silo), "Silo destroyed — its stock is lost!")
    and rubble.event == ""
}

## Empty silos and an incoming MIRV both warn; the bonus preview is live.
expect {
    dry = { ..play(init(0), "s"), ammo: [0, 0, 0] }
    mirv = { ..play(init(0), "s"), warheads: [{ sx: 4, sy: 0, tx: 7, k: 2, n: 13, mirv: Bool.True }] }
    Str.contains(view(dry), "No interceptors left in the silos")
    and Str.contains(view(mirv), "MIRV (V) in the sky")
    and Str.contains(view(play(init(0), "s")), "Bonus if the sky clears now: 750")
}

## The view states the goal and declares the on-screen button row.
expect {
    Str.contains(view(init(0)), "Goal: keep a city alive through wave 5")
    and Str.contains(view(init(0)), "[Up] [Down] [Left] [Right] [Fire] [Track] [Restart] [Next]")
}

# Oracle: pause freezes ticks/aim/fire and drops time.tick without altering path,
# round-trips via MC2 snapshot, rejects forged won MC2, and help shows cleanly.
expect {
    running = play(init(0), "s.")
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    out = play(init(5), route_five)
    forged_won = Tape.write_seed("MC2", out.seed, out.path)
    paused.paused
        and paused.path == running.path
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "f") == paused
        and update(paused, 1, "a") == paused
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(running), "time.tick:200")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(snapshot(paused)) == paused
        and restore(forged_won) == init(0)
        and restore("MC200Q") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(paused, 1, "next") == init(1)
        and update(out, 1, "pause") == out
}
