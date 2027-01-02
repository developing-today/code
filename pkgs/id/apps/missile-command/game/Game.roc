import lib.RocCap
import rng.Rng
import lib.RocList
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Missile Command: defend six cities with three silos.
#
# Warheads fall from the sky toward the cities and silos on the ground row.
# Move the crosshair with W A S D (or the arrow keys / [Up] [Down] [Left]
# [Right] buttons) and launch an interceptor from the left, middle or right
# silo with J K L, or from the nearest silo with stock with F ([Fire]).
# The view's Buttons row is state-aware and every label in it is a command
# the parser accepts verbatim in that state. Capitals and words canonicalise
# to the same tape tokens, so snapshots and replays are unchanged.
# [Restart] replays the seed; [Next] starts seed + 1 (help stays as set).
# Unknown or unavailable commands change nothing on the tape, in the score
# or on the board, but say so loudly on the notice line; that feedback is
# transient and is not saved in a snapshot. G/[Track] is not a free oracle:
# at most three tracks a wave, 10 points each, owed against future earnings
# when the score cannot cover it.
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
    difficulty : Str,
    refused_caps : List(Str),
    seed : U64, rng : U64, beat : U64, wave : U64, wave_beat : U64, spawned : U64, score : U64,
    cx : I64, cy : I64, cities : List(Bool), silos : List(Bool), ammo : List(U64),
    warheads : List(Warhead), shots : List(Shot), blasts : List(Blast), kills : U64,
    tracks : U64, owed : U64,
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

tracks_per_wave : U64
tracks_per_wave = 3

track_cost : U64
track_cost = 10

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
        difficulty: "normal",
        refused_caps: [],
        seed: s, rng: Rng.initialize(s + 1), beat: 0, wave: 1, wave_beat: 0, spawned: 0, score: 0,
        cx: 12, cy: 6, cities: List.repeat(Bool.True, 6), silos: List.repeat(Bool.True, 3), ammo: List.repeat(stock, 3),
        warheads: [], shots: [], blasts: [], kills: 0, tracks: tracks_per_wave, owed: 0,
        phase: "in_progress", path: "", event: "",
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

## Earnings pay any track debt first, so a track bought on credit is never free.
earn : Model, U64 -> Model
earn = |m, pts| {
    paid = if m.owed < pts { m.owed } else { pts }
    { ..m, score: m.score + pts - paid, owed: m.owed - paid }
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
    earn({ ..m, warheads: out.alive, blasts: List.concat(aged, out.chain), kills: out.kills }, out.score - m.score)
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
        paid = earn(m, bonus)
        label = if m.wave >= last_wave {
            "Wave ${m.wave.to_str()} held! Overclock bonus ${bonus.to_str()}. Entering wave ${(m.wave + 1).to_str()}!"
        } else {
            "Wave ${m.wave.to_str()} cleared: ${bonus.to_str()} bonus. Tracks refilled to ${tracks_per_wave.to_str()}."
        }
        {
            ..paid,
            wave: m.wave + 1, wave_beat: 0, spawned: 0, tracks: tracks_per_wave,
            silos: List.repeat(Bool.True, 3), ammo: List.repeat(stock, 3),
            event: label,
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

## Loud feedback for a refused input: only the transient notice changes.
## Tape, score, board, ammo and snapshot bytes are exactly as before.
say : Model, Str -> Model
say = |m, msg| { ..m, event: msg }

move : Model, I64, I64, Str -> Model
move = |m, dx, dy, key| {
    aimed = aim({ ..m, show_help: Bool.False, event: "" }, dx, dy)
    if aimed.cx == m.cx and aimed.cy == m.cy {
        keyed(say(aimed, "Crosshair already at the edge — no move that way."), key)
    } else {
        keyed(aimed, key)
    }
}

launch : Model, U64, Str -> Model
launch = |m, i, key|
    if i >= 3 {
        say(m, "No silo can fire — every silo is destroyed or empty. Nothing fired.")
    } else if !(List.get(m.silos, i) ?? Bool.False) {
        say(m, "That silo is destroyed — nothing fired, no ammo spent.")
    } else if (List.get(m.ammo, i) ?? 0) == 0 {
        say(m, "That silo is empty — nothing fired. Try another silo (J/K/L).")
    } else {
        keyed(fire({ ..m, show_help: Bool.False, event: "" }, i), key)
    }

## Track is capped and paid for; a refused track spends no charge and no points.
do_track : Model -> Model
do_track = |m| {
    tracked = track(m)
    if List.len(m.warheads) == 0 {
        say(m, "Track: no warhead in the sky to track — no charge spent.")
    } else if m.tracks == 0 {
        say(m, "Track exhausted this wave (${tracks_per_wave.to_str()} max) — aim manually with WASD/QEZC.")
    } else if tracked.cx == m.cx and tracked.cy == m.cy {
        say(m, "Already on the lowest warhead's lead point — no charge spent. Fire!")
    } else {
        covered = if m.score >= track_cost { track_cost } else { m.score }
        left = m.tracks - 1
        keyed(
            {
                ..tracked,
                show_help: Bool.False, tracks: left,
                score: m.score - covered, owed: m.owed + track_cost - covered,
                event: "Tracked the lowest warhead: ${track_cost.to_str()} pts, ${left.to_str()} track(s) left this wave.",
            },
            "g",
        )
    }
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
    else if key == "restart" or key == "Restart" or key == "RESTART" or key == "reset" or key == "Reset" or key == "RESET" or key == "r" or key == "R" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" or key == "new" or key == "New" { "next" }
    else if key == "Tick" or key == "TICK" { "tick" }
    else if key == "P" { "p" }
    else if key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "Resume" or key == "RESUME" { "resume" }
    else if key == "Help" or key == "HELP" or key == "?" { "help" }
    else { key }

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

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
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    k = canon(key)
    if k == "reset" { { ..init(m.seed), show_help: m.show_help } }
    else if k == "next" { { ..init(m.seed + 1), show_help: m.show_help } }
    else if k == "help" { { ..m, show_help: !m.show_help } }
    else if m.phase != "in_progress" {
        say(m, "Game over — that does nothing. [Restart] replays seed ${m.seed.to_str()}, [Next] starts a new seed.")
    } else if k == "p" { { ..m, paused: !m.paused, event: if m.paused { "Resumed." } else { "Paused." } } }
    else if k == "pause" {
        if m.paused { say(m, "Already paused — [Resume] to keep playing.") } else { { ..m, paused: Bool.True, event: "Paused." } }
    } else if k == "resume" {
        if m.paused { { ..m, paused: Bool.False, event: "Resumed." } } else { say(m, "Not paused — the wave is already running.") }
    } else if m.paused {
        say(m, "Paused — that does nothing. [Resume] to keep playing, [Restart] or [Next] for a fresh sky.")
    } else if RocCap.is_beat(k) {
        if m.path == "" {
            say(m, "Not started yet — aim or fire (WASD, [Fire]) to start the first wave.")
        } else {
            capped(tick(m))
        }
    } else if k == "w" { move(m, 0, -1, k) }
    else if k == "s" { move(m, 0, 1, k) }
    else if k == "a" { move(m, -1, 0, k) }
    else if k == "d" { move(m, 1, 0, k) }
    else if k == "j" { launch(m, 0, k) }
    else if k == "k" { launch(m, 1, k) }
    else if k == "l" { launch(m, 2, k) }
    else if k == "f" { launch(m, nearest(m), k) }
    else if k == "g" { do_track(m) }
    else if k == "q" { move(m, -5, -5, k) }
    else if k == "e" { move(m, 5, -5, k) }
    else if k == "z" { move(m, -5, 5, k) }
    else if k == "c" { move(m, 5, 5, k) }
    else {
        say(m, "Unknown command — nothing changed. ? or [Help] lists the controls; the Buttons row always works.")
    }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 200)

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
    falling_here = List.keep_if(m.warheads, |w| warhead_at(w) == { x, y })
    if x == m.cx and y == m.cy { "+" }
    else if List.len(falling_here) > 0 { if List.any(List.take_first(falling_here, 1), |w| w.mirv) { "V" } else { "v" } }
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
    danger = "DANGER: ${low.to_str()} warhead(s) about to land — fire now (F) or track (G, ${track_cost.to_str()} pts)!"
    if m.phase != "in_progress" { "${m.event} [Next] for a new seed, [Restart] to replay this one." }
    else if m.paused { "PAUSED — [Resume] to keep playing, [Restart] to replay seed ${m.seed.to_str()}, [Next] for a new seed." }
    else if low > 0 and m.event != "" { "${m.event} ${danger}" }
    else if low > 0 { danger }
    else if m.event != "" { m.event }
    else if total(m.ammo) == 0 { "DANGER: No interceptors left in the silos — ride out the wave!" }
    else if mirv { "DANGER: MIRV (V) in the sky — burst it before row 5 or it splits into three!" }
    else if m.path == "" { "Aim or fire to start the first wave. Lead each warhead — burst where it will be, and clouds chain." }
    else { "Wave ${m.wave.to_str()}: ${(quota(m.wave) - m.spawned).to_str()} warheads still to launch. Bonus if the sky clears now: ${bonus.to_str()}." }
}

grade_of : U64 -> Str
grade_of = |score|
    if score >= 4500 { "S" }
    else if score >= 3500 { "A" }
    else if score >= 2500 { "B" }
    else if score >= 1500 { "C" }
    else if score >= 750 { "D" }
    else { "F" }

grade_line : Model -> Str
grade_line = |m| {
    bonus = 100 * count_true(m.cities) + 5 * total(m.ammo)
    projected = earn(m, bonus).score
    scale = "S 4500+  A 3500+  B 2500+  C 1500+  D 750+  F below"
    if m.phase != "in_progress" {
        "Final grade: ${grade_of(m.score)}  (score ${m.score.to_str()}; ${scale})"
    } else {
        "Grade: ${grade_of(projected)} if the sky clears now (projected ${projected.to_str()}; ${scale})"
    }
}

## State-aware button row: every label is accepted verbatim in that state.
buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "Buttons: [Restart] [Next] [Help]" }
    else if m.paused { "Buttons: [Resume] [Help] [Restart] [Next]" }
    else if m.path == "" {
        "Buttons: [Up] [Down] [Left] [Right] [UpLeft] [UpRight] [DownLeft] [DownRight] [FireLeft] [FireMiddle] [FireRight] [Fire] [Track] [Pause] [Help] [Restart] [Next]"
    } else {
        "Buttons: [Up] [Down] [Left] [Right] [UpLeft] [UpRight] [DownLeft] [DownRight] [FireLeft] [FireMiddle] [FireRight] [Fire] [Track] [Tick] [Pause] [Help] [Restart] [Next]"
    }

view : Model -> Str
view = |m| {
    stocks = Str.join_with(List.map(m.ammo, |a| a.to_str()), " ")
    paused_note = if m.paused { "  PAUSED" } else { "" }
    owed_note = if m.owed > 0 { "  Track debt ${m.owed.to_str()}" } else { "" }
    help_line = if m.show_help { "\nHelp: WASD/arrows aim, QEZC leap, G tracks lowest (${track_cost.to_str()} pts, ${tracks_per_wave.to_str()} per wave), JKL/F fire, P pause, ? help, R restart, N next seed." } else { "" }
    head = "MISSILE COMMAND  Seed ${m.seed.to_str()}  Wave ${m.wave.to_str()} of 5  Beat ${m.beat.to_str()}  Cities ${count_true(m.cities).to_str()}  Silos ${stocks}  Tracks ${m.tracks.to_str()}  Kills ${m.kills.to_str()}  Score ${m.score.to_str()}${owed_note}${paused_note}"
    "${head}\n${Str.join_with(board_rows(m), "\n")}\n${notice(m)}${help_line}\nGoal: keep a city alive through wave 5 — 25 per warhead, 100 per city and 5 per spare interceptor each wave; losing every city ends the run.\n${grade_line(m)}\n${buttons(m)}\nW A S D / arrows aim  Q E Z C leap  G track lowest (${track_cost.to_str()} pts, ${tracks_per_wave.to_str()}/wave)  J K L fire silo  F fire nearest  P pause  ? help  R restart  N next seed"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

flags : List(Bool) -> Str
flags = |xs| Str.join_with(List.map(xs, |b| if b { "true" } else { "false" }), ",")

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = m.score.to_str()
    paused_json = if m.paused { "true" } else { "false" }
    result = "{\"app_id\":\"missile-command\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Missile Command ${m.phase} in wave ${m.wave.to_str()} at beat ${m.beat.to_str()} with ${count_true(m.cities).to_str()} cities\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    ammo = Str.join_with(List.map(m.ammo, |a| a.to_str()), ",")
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"paused\":${paused_json},\"score\":${pts},\"p1\":${pts},\"seed\":${m.seed.to_str()},\"wave\":${m.wave.to_str()},\"beat\":${m.beat.to_str()},\"cities\":[${flags(m.cities)}],\"silos\":[${flags(m.silos)}],\"ammo\":[${ammo}],\"warheads\":${List.len(m.warheads).to_str()},\"kills\":${m.kills.to_str()},\"tracks\":${m.tracks.to_str()},\"owed\":${m.owed.to_str()},\"grade\":\"${grade_of(m.score)}\",\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot --------------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole run, track charges and debt included (they are derived
# from the g tokens on the tape). MC2 preserves paused state without
# altering path: restore re-derives the paused flag and its "Paused."
# notice from the header, so a paused game round-trips whole. Format is
# unchanged from the legacy MC1/MC2 saves, so a legacy snapshot restores
# to byte-identical snapshot text whenever its tape
# is still legal play; refused inputs never reach the tape, so a forged tape
# padded with extra fires, tracks or junk fails the replay check and falls
# back to a fresh seed 0, as does any tape over the 8,000-input budget.
# The transient notice (unknown-command and similar feedback) is not saved.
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
id_raw_snapshot = |m| Tape.write_seed(if m.paused { "MC2" } else { "MC1" }, m.seed, m.path)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.starts_with(text, "MC2") {
        match Tape.replay_seed(text, "MC2", { seeds: seed_count, budget: max_path }, start, step_key, |m| Tape.write_seed("MC2", m.seed, m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True, event: "Paused." } } else { init(0) }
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
    out.phase == "in_progress" and out.beat == 317 and out.wave == 6 and out.score == 5015
    and out.cities == all_up and out.ammo == [10, 10, 10]
    and restore(snapshot(out)) == out and Str.contains(view(out), "Overclock bonus")
    and List.get(board_rows(out), 13) == Ok("==A==C=C=C==A==C=C=C==A==")
}

# Holding fire, the last city falls on beat 207 in the second wave. Beats
# after the loss advance nothing; they only replace the transient notice
# with the loud game-over feedback, which is not saved in a snapshot.
expect {
    fallen = play(init(0), "s${dots(207)}")
    idle = play(fallen, dots(193))
    fallen.phase == "lost" and fallen.beat == 207 and fallen.wave == 2 and fallen.score == 400
    and fallen.cities == List.repeat(Bool.False, 6) and fallen.silos == [Bool.False, Bool.True, Bool.False]
    and Str.contains(view(fallen), "Every city has fallen.") and restore(snapshot(fallen)) == fallen
    and idle.beat == 207 and idle.score == 400 and idle.path == fallen.path
    and Str.contains(view(idle), "Game over") and restore(snapshot(idle)) == fallen
}

# A fresh game waits for a key; the first warhead launches on the seventh beat.
expect {
    fresh = init(0)
    fresh.rng == 1 and fresh.cx == 12 and fresh.cy == 6 and fresh.ammo == [10, 10, 10]
    and play(fresh, "....").beat == 0 and play(fresh, "....").path == ""
    and snapshot(play(fresh, "....")) == snapshot(fresh)
    and Str.contains(play(fresh, "....").event, "Not started yet")
    and init(95) == init(5)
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
    and Str.contains(update(dry, 1, "f").event, "No silo can fire")
    and Str.contains(update(dry, 1, "j").event, "That silo is empty")
    and snapshot(update(dry, 1, "f")) == snapshot(dry) and update(dry, 1, "j").ammo == dry.ammo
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
    and Str.contains(update(silo, 1, "k").event, "That silo is destroyed")
    and snapshot(update(silo, 1, "k")) == snapshot(silo)
    and List.get(board_rows(silo), 13) == Ok("==A==C=C=C==x==C=C=C==A==")
}

expect {
    out = play(init(5), route_five)
    update(out, 1, "d").cx == out.cx + 1
    and update(out, 1, "reset") == init(5)
}
expect restore(snapshot(play(init(7), "dd.s..f.jk."))) == play(init(7), "dd.s..f.jk.")
expect restore("${snapshot(play(init(0), "s."))}W") == init(0)
expect restore("MC1") == init(0) and restore("MC100s.") == init(0) and restore("bad") == init(0) and restore("MC199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"in_progress\"") and Str.contains(records(init(0)), "\"board\":[\"")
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
    tracked.cx == 20 and tracked.cy == 10
    and Str.contains(update(init(0), 1, "g").event, "no warhead in the sky")
    and update(init(0), 1, "g").tracks == 3 and snapshot(update(init(0), 1, "g")) == snapshot(init(0))
    and play(init(0), "e").cx == 17 and play(init(0), "e").cy == 1
    and play(init(0), "z").cx == 7 and play(init(0), "z").cy == 11
    and Str.contains(view({ ..m, warheads: [falling(5, 11)] }), "DANGER")
}

## Playing through wave 5 escalates to wave 6; Next starts seed + 1 and Restart replays the seed.
expect {
    out = play(init(5), route_five)
    out.phase == "in_progress" and out.wave == 6 and update(out, 1, "next") == init(6) and update(out, 1, "Next") == init(6)
    and update(out, 1, "n") == init(6) and update(out, 1, "restart") == init(5) and update(out, 1, "R") == init(5)
    and update(play(init(89), "s"), 1, "next") == init(0)
}

## A landing warhead announces the loss; rubble hit again stays silent.
expect {
    base = { ..play(init(0), "s"), beat: 3 }
    city = update({ ..base, warheads: [{ sx: 5, sy: 0, tx: 5, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    silo = update({ ..base, warheads: [{ sx: 12, sy: 0, tx: 12, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    rubble = update({ ..base, cities: [Bool.False, Bool.True, Bool.True, Bool.True, Bool.True, Bool.True], warheads: [{ sx: 5, sy: 0, tx: 5, k: 12, n: 13, mirv: Bool.False }] }, 1, "tick")
    Str.contains(view(city), "A city has fallen — 5 left!")
    and Str.contains(silo.event, "Silo destroyed — its stock is lost!")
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

## The view states the goal, the grade scale and a state-aware Buttons row
## whose labels are all commands the parser accepts verbatim in that state.
expect {
    Str.contains(view(init(0)), "Goal: keep a city alive through wave 5")
    and Str.contains(view(init(0)), "Seed 0")
    and Str.contains(view(init(0)), "Grade: D if the sky clears now (projected 750")
    and Str.contains(view(init(0)), "Buttons: [Up] [Down] [Left] [Right] [UpLeft] [UpRight] [DownLeft] [DownRight] [FireLeft] [FireMiddle] [FireRight] [Fire] [Track] [Pause] [Help] [Restart] [Next]")
    and Str.contains(view(play(init(0), "s")), "[Track] [Tick] [Pause]")
    and Str.contains(view(update(play(init(0), "s"), 1, "Pause")), "Buttons: [Resume] [Help] [Restart] [Next]")
    and Str.contains(view(play(init(5), route_five)), "[Track] [Tick] [Pause]")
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
        and Str.contains(update(paused, 1, "tick").event, "Paused — that does nothing")
        and Str.contains(update(paused, 1, "{\"cap\":\"time.tick\"}").event, "Paused — that does nothing")
        and Str.contains(update(paused, 1, "f").event, "Paused — that does nothing")
        and Str.contains(update(paused, 1, "a").event, "Paused — that does nothing")
        and snapshot(update(paused, 1, "f")) == snapshot(paused)
        and update(paused, 1, "f").beat == paused.beat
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
        and restore(forged_won).wave == 6
        and restore("MC200Q") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(paused, 1, "next") == init(1)
        and update(out, 1, "pause").paused
}

## Button labels drive a whole losing game and the restart/next after it;
## every label in the fresh Buttons row is accepted verbatim.
expect {
    lost = play(update(init(0), 1, "Down"), dots(400))
    lost.phase == "lost" and lost.beat == 207 and lost.score == 400
    and Str.contains(view(lost), "Buttons: [Restart] [Next] [Help]")
    and Str.contains(view(lost), "Final grade: F")
    and update(lost, 1, "Restart") == init(0) and update(lost, 1, "Next") == init(1)
    and update(init(0), 1, "UpLeft").path == "q" and update(init(0), 1, "UpLeft").cx == 7
    and update(init(0), 1, "DownRight").path == "c"
    and update(init(0), 1, "FireLeft").ammo == [9, 10, 10]
    and update(init(0), 1, "FireMiddle").ammo == [10, 9, 10]
    and update(init(0), 1, "FireRight").ammo == [10, 10, 9]
    and update(init(0), 1, "Pause").paused and update(init(0), 1, "Help").show_help
    and update(play(init(0), "s"), 1, "Reset") == init(0)
}

## Junk is loud and changes no game state: tape, score, ammo, board and
## snapshot bytes are all exactly as before, in every phase.
expect {
    m = play(init(3), "dd..f")
    junk = update(m, 1, "jump")
    Str.contains(junk.event, "Unknown command")
    and Str.contains(update(m, 1, "5").event, "Unknown command")
    and Str.contains(update(m, 1, "").event, "Unknown command")
    and Str.contains(update(m, 1, "WASD").event, "Unknown command")
    and Str.contains(update(m, 1, "fire-leftt").event, "Unknown command")
    and junk.path == m.path and junk.score == m.score and junk.ammo == m.ammo
    and junk.warheads == m.warheads and junk.beat == m.beat
    and snapshot(junk) == snapshot(m) and board_rows(junk) == board_rows(m)
    and Str.contains(update(update(m, 1, "pause"), 1, "jump").event, "Paused")
}

## Track is capped at three a wave and costs 10 points, on credit if needed;
## earnings repay the debt before they score, and a cleared wave refills it.
expect {
    m = { ..play(init(0), "s"), warheads: [falling(3, 4), falling(20, 9)], score: 100 }
    tracked = update(m, 1, "Track")
    broke = update({ ..m, score: 4 }, 1, "g")
    exhausted = update({ ..m, tracks: 0 }, 1, "g")
    already = update({ ..m, cx: 20, cy: 10 }, 1, "g")
    cleared = wave_end({ ..play(init(0), "s"), spawned: 8, tracks: 0 })
    tracked.cx == 20 and tracked.cy == 10 and tracked.score == 90 and tracked.tracks == 2
    and tracked.path == "sg" and Str.contains(tracked.event, "10 pts, 2 track(s) left")
    and broke.score == 0 and broke.owed == 6
    and earn(broke, 25).score == 19 and earn(broke, 25).owed == 0
    and exhausted.cx == m.cx and exhausted.score == 100 and exhausted.tracks == 0
    and Str.contains(exhausted.event, "Track exhausted") and snapshot(exhausted) == snapshot({ ..m, tracks: 0 })
    and already.tracks == 3 and already.score == 100
    and Str.contains(already.event, "Already on the lowest")
    and cleared.wave == 2 and cleared.tracks == 3 and cleared.score == 750
}

## Grade thresholds, and the additive records fields.
expect {
    grade_of(4500) == "S" and grade_of(4499) == "A" and grade_of(3500) == "A"
    and grade_of(2500) == "B" and grade_of(1500) == "C" and grade_of(750) == "D"
    and grade_of(749) == "F" and grade_of(0) == "F"
    and Str.contains(records(init(0)), "\"seed\":0")
    and Str.contains(records(init(0)), "\"tracks\":3")
    and Str.contains(records(init(0)), "\"owed\":0")
    and Str.contains(records(init(0)), "\"grade\":\"F\"")
}

## Snapshot format is the legacy MC1/MC2 tape, byte for byte; forged tapes
## padded with refused inputs or over the input budget fall back to seed 0.
expect {
    snapshot(play(init(7), "dd.s..f.jk.")) == Tape.write_seed("MC1", 7, "dd.s..f.jk.")
    and snapshot(update(play(init(0), "s"), 1, "pause")) == Tape.write_seed("MC2", 0, "s")
    and restore(Tape.write_seed("MC1", 0, "jjjjjjjjjjjj")) == init(0)
    and restore(Tape.write_seed("MC1", 0, "gggg")) == init(0)
    and restore(Tape.write_seed("MC1", 0, "jump")) == init(0)
    and restore(Tape.write_seed("MC1", 0, dots(8001))) == init(0)
}

## Restart/next preserve the help setup; edge moves and redundant
## pause/resume say so instead of failing silently.
expect {
    helped = update(init(5), 1, "Help")
    edge = update(play(init(0), "wwwwww"), 1, "w")
    running = play(init(0), "s")
    paused = update(running, 1, "Pause")
    update(helped, 1, "Restart").seed == 5 and update(helped, 1, "Restart").show_help
    and update(helped, 1, "Next").seed == 6 and update(helped, 1, "Next").show_help
    and edge.cy == 0 and edge.path == "wwwwwww"
    and Str.contains(edge.event, "already at the edge")
    and restore(snapshot(edge)) == edge
    and Str.contains(update(running, 1, "Resume").event, "Not paused")
    and snapshot(update(running, 1, "Resume")) == snapshot(running)
    and Str.contains(update(paused, 1, "Pause").event, "Already paused")
}

## A city-fallen announcement does not hide a simultaneous DANGER warning.
expect {
    m = { ..play(init(0), "s"), event: "A city has fallen — 5 left!", warheads: [falling(5, 11)] }
    Str.contains(view(m), "A city has fallen — 5 left!")
    and Str.contains(view(m), "DANGER:")
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:200 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:200\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
