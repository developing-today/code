import lib.RocCap
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Joust Flap: flap a mount around a lava arena and unseat enemy riders.
#
# The arena is 24 columns wide and wraps left to right. Rows 0-9 are air and
# row 10 is a stone floor over columns 5-18 with lava on both sides. Five more
# ledges hang in the air. Positions are kept in quarter cells, so a rider's
# column is x / 4 and its row is y / 4.
#
# Every beat each rider moves once. A flap pushes the climb speed up by 3
# quarters (never past 4), then gravity adds 1 (never past 4 downward). Riders
# pass up through ledges and land on them from above. Touching the ceiling
# stops the climb. Dropping into row 10 anywhere but the floor is the lava.
#
# Two riders meet when they are within 3 quarters both ways. The higher one
# by at least 2 quarters unseats the other; level riders bounce apart. An
# unseated enemy leaves an egg that falls, lands and hatches into a new rider
# after 40 beats unless the player touches it first. From wave 2, the lava
# troll reaches up for 10 beats in every 60 and grabs a player who flies low
# over the lava. Clear three waves to win; three lives. Winning offers a
# continue into endless waves: eggs hatch faster, the troll reaches longer,
# and every second endless wave pays an extra life (max five).
#
# The view declares one verbatim "Buttons:" row per phase and every label
# is a token update accepts exactly as written (deck, text box and Quake
# terminal alike), alongside single-letter and lowercase aliases. GOAL,
# DANGER, SCORE and GRADE lines are derived from the state each frame.
# Junk input is a loud ERROR and changes no game state. Hint is priced:
# each press adds 250 to a debt (cap 1000) that is subtracted from the
# score for the grade and survives Reset, Quit and restore. Quit forfeits
# the run. The next run after a win escalates (level +1, cap +3: fewer
# lives, faster riders/hatching, earlier troll); after a loss or forfeit
# it eases (level -1, floor -2). Reset mid-run keeps the level, so it
# cannot be farmed for an easier game or a clean grade.
#
# Enemy flaps and turns, and the way a hatched rider faces, come from one
# xorshift stream seeded by the run, so a seed and the keys pressed replay
# exactly.
Body : { x : I64, y : I64, vx : I64, vy : I64 }
Egg : { body : Body, t : U64 }

Model : {
    difficulty : Str,
    refused_caps : List(Str),
    seed : U64, rng : U64, tick : U64, wave : U64, lives : U64, score : U64,
    p : Body, flap : Bool, guard : U64, enemies : List(Body), eggs : List(Egg),
    phase : Str, path : Str, event : Str, paused : Bool, show_help : Bool, hint : Str,
    hint_t : U64, error : Str, debt : U64, base_debt : U64, level : I64,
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

## Quarter cells across the whole arena.
span : I64
span = 96

cols : U64
cols = 24

rows : U64
rows = 11

lava_row : I64
lava_row = 10

max_path : U64
max_path = 2400

seed_count : U64
seed_count = 90

hatch_beats : U64
hatch_beats = 40

## Eggs hatch sooner the deeper the endless run goes (floor 16 beats).
hatch_for_wave : U64 -> U64
hatch_for_wave = |wave|
    if wave <= last_wave { hatch_beats }
    else if hatch_beats > 8 * (wave - last_wave) + 16 { hatch_beats - 8 * (wave - last_wave) }
    else { 16 }

hint_price : U64
hint_price = 250

debt_cap : U64
debt_cap = 1000

hint_beats : U64
hint_beats = 40

## Level shifts the effective wave for speed/hatching/troll (see header).
eff_wave : U64, I64 -> I64
eff_wave = |wave, level| U64.to_i64_wrap(wave) + level

hatch_at : U64, I64 -> U64
hatch_at = |wave, level|
    if level > 0 {
        cut = if level >= 3 { 12 } else if level == 2 { 8 } else { 4 }
        if hatch_for_wave(wave) > cut + 12 { hatch_for_wave(wave) - cut } else { 12 }
    } else if level < 0 {
        grown = hatch_for_wave(wave) + (if level <= -2 { 8 } else { 4 })
        if grown > 56 { 56 } else { grown }
    } else { hatch_for_wave(wave) }

guard_beats : U64
guard_beats = 8

last_wave : U64
last_wave = 3

Ledge : { row : I64, from : I64, to : I64 }

ledges : List(Ledge)
ledges = [
    { row: 4, from: 0, to: 4 }, { row: 4, from: 19, to: 23 }, { row: 5, from: 9, to: 14 },
    { row: 8, from: 0, to: 5 }, { row: 8, from: 18, to: 23 }, { row: 10, from: 5, to: 18 },
]

spawns : List(Body)
spawns = [
    { x: 8, y: 12, vx: 1, vy: 0 }, { x: 88, y: 12, vx: -1, vy: 0 },
    { x: 8, y: 28, vx: 1, vy: 0 }, { x: 88, y: 28, vx: -1, vy: 0 },
]

home : Body
home = { x: 44, y: 36, vx: 0, vy: 0 }

low : I64, I64 -> I64
low = |a, b| if a < b { a } else { b }

high : I64, I64 -> I64
high = |a, b| if a > b { a } else { b }

on_ledge : I64, I64 -> Bool
on_ledge = |row, col| List.any(ledges, |l| l.row == row and l.from <= col and col <= l.to)

over_floor : I64 -> Bool
over_floor = |col| col >= 5 and col <= 18

wrap : I64 -> I64
wrap = |v| ((v % span) + span) % span

speed_at : U64, I64 -> I64
speed_at = |wave, level| if eff_wave(wave, level) >= 3 { 2 } else { 1 }

spawn : U64, I64 -> List(Body)
spawn = |wave, level| List.map(List.take_first(spawns, wave + 1), |b| { ..b, vx: b.vx * speed_at(wave, level) })

## A fresh run carrying hint debt in (base_debt, the snapshot header) at a
## difficulty level. Level 0 is the original game exactly: 3 lives.
start_at : U64, U64, I64 -> Model
start_at = |seed, base_debt, level| {
    s = seed % seed_count
    lives = if level <= -2 { 5 } else if level == -1 { 4 } else if level == 0 { 3 } else { 2 }
    {
        difficulty: "normal",
        refused_caps: [],
        seed: s, rng: Rng.initialize(s + 1), tick: 0, wave: 1, lives, score: 0,
        p: home, flap: Bool.False, guard: 0, enemies: spawn(1, level), eggs: [],
        phase: "in_progress", path: "", event: "", paused: Bool.False, show_help: Bool.False, hint: "",
        hint_t: 0, error: "", debt: base_debt, base_debt, level,
    }
}

start : U64 -> Model
start = |seed| start_at(seed, 0, 0)

init : U64 -> Model
init = |seed| start(seed)

## ---- motion ------------------------------------------------------------------

Moved : { body : Body, lava : Bool }

move : Body, Bool -> Moved
move = |b, flap| {
    lifted = if flap { high(b.vy - 3, -4) } else { b.vy }
    vy = low(lifted + 1, 4)
    x = wrap(b.x + b.vx)
    y = b.y + vy
    if y < 0 {
        { body: { ..b, x, y: 0, vy: 0 }, lava: Bool.False }
    } else if vy > 0 and y / 4 > b.y / 4 and on_ledge(y / 4, x / 4) {
        { body: { ..b, x, y: (y / 4 - 1) * 4, vy: 0 }, lava: Bool.False }
    } else {
        { body: { ..b, x, y, vy }, lava: y / 4 >= lava_row }
    }
}

near : Body, Body -> Bool
near = |a, b| {
    dx = I64.abs(a.x - b.x)
    low(dx, span - dx) <= 3 and I64.abs(a.y - b.y) <= 3
}

troll_reach : U64 -> U64
troll_reach = |wave| if wave >= 6 { 40 } else if wave >= 4 { 45 } else { 50 }

troll_up : U64, U64 -> Bool
troll_up = |wave, beat| wave >= 2 and beat % 60 >= troll_reach(wave)

## At level +1 the troll already reaches in wave 1; at -1 wave 2 is safe.
troll_up_at : I64, U64, U64 -> Bool
troll_up_at = |level, wave, beat| {
    eff = eff_wave(wave, level)
    eff >= 2 and beat % 60 >= (if eff >= 6 { 40 } else if eff >= 4 { 45 } else { 50 })
}

## ---- play ----------------------------------------------------------------------

die : Model, Str -> Model
die = |m, why|
    if m.lives <= 1 {
        { ..m, lives: 0, phase: "lost", event: why }
    } else {
        { ..m, lives: m.lives - 1, p: home, flap: Bool.False, guard: guard_beats, event: why }
    }

Herd : { rng : U64, score : U64, riders : List(Body) }

## Enemies move in order, each drawing once from the stream.
ride : Model -> Herd
ride = |m| List.fold(m.enemies, { rng: m.rng, score: m.score, riders: [] }, |acc, e| {
    rng = Rng.step(acc.rng)
    r = rng / 256
    flap = (e.y > 20 and r % 3 == 0) or r % 7 == 0
    turned = if r % 31 == 0 { { ..e, vx: 0 - e.vx } } else { e }
    went = move(turned, flap)
    if went.lava {
        { rng, score: acc.score + 250, riders: acc.riders }
    } else {
        { rng, score: acc.score, riders: List.append(acc.riders, went.body) }
    }
})

Clutch : { rng : U64, riders : List(Body), eggs : List(Egg) }

## Eggs fall and count down; one at its last beat hatches facing a drawn way.
brood : Model, Herd -> Clutch
brood = |m, herd| List.fold(m.eggs, { rng: herd.rng, riders: herd.riders, eggs: [] }, |acc, g| {
    went = move(g.body, Bool.False)
    if went.lava {
        acc
    } else if g.t <= 1 {
        rng = Rng.step(acc.rng)
        way = if (rng / 256) % 2 == 0 { speed_at(m.wave, m.level) } else { 0 - speed_at(m.wave, m.level) }
        { ..acc, rng, riders: List.append(acc.riders, { ..went.body, vx: way, vy: 0 }) }
    } else {
        { ..acc, eggs: List.append(acc.eggs, { body: went.body, t: g.t - 1 }) }
    }
})

Joust : { p : Body, riders : List(Body), eggs : List(Egg), score : U64, event : Str, dead : Str }

## The player first picks up eggs it touches, then meets each rider in order.
## Eggs laid this beat are not picked up until the next.
joust : Model -> Joust
joust = |m| {
    picked = List.fold(m.eggs, { eggs: [], score: m.score, event: m.event }, |acc, g|
        if near(m.p, g.body) {
            { ..acc, score: acc.score + 250, event: "Egg collected." }
        } else {
            { ..acc, eggs: List.append(acc.eggs, g) }
        })
    start_meet = { p: m.p, riders: [], eggs: picked.eggs, laid: [], score: picked.score, event: picked.event, dead: "" }
    met = List.fold(m.enemies, start_meet, |acc, e|
        if acc.dead != "" or !near(acc.p, e) {
            { ..acc, riders: List.append(acc.riders, e) }
        } else if acc.p.y + 2 <= e.y {
            { ..acc, laid: List.append(acc.laid, { body: { ..e, vx: 0, vy: 0 }, t: hatch_at(m.wave, m.level) }), score: acc.score + 500, event: "Rider unseated!" }
        } else if e.y + 2 <= acc.p.y {
            { ..acc, riders: List.append(acc.riders, e), dead: "A rider unseated you." }
        } else {
            { ..acc, p: { ..acc.p, vx: 0 - acc.p.vx }, riders: List.append(acc.riders, { ..e, vx: 0 - e.vx }), event: "Lances clashed." }
        })
    { p: met.p, riders: met.riders, eggs: List.concat(met.eggs, met.laid), score: met.score, event: met.event, dead: met.dead }
}

tick : Model -> Model
tick = |m| {
    beat = m.tick + 1
    flown = move(m.p, m.flap)
    p = flown.body
    fell = if flown.lava {
        "You fell into the lava."
    } else if troll_up_at(m.level, m.wave, beat) and p.y / 4 >= 9 and !over_floor(p.x / 4) {
        "The lava troll grabbed you."
    } else {
        ""
    }
    herd = ride(m)
    clutch = brood(m, herd)
    moved = {
        ..m,
        tick: beat, path: "${m.path}.", event: "", error: "", p, flap: Bool.False,
        hint_t: if m.hint_t > 0 { m.hint_t - 1 } else { 0 },
        hint: if m.hint_t <= 1 { "" } else { m.hint },
        rng: clutch.rng, score: herd.score, enemies: clutch.riders, eggs: clutch.eggs,
    }
    met = if fell == "" and m.guard == 0 {
        joust(moved)
    } else {
        { p: moved.p, riders: moved.enemies, eggs: moved.eggs, score: moved.score, event: moved.event, dead: fell }
    }
    after = {
        ..moved,
        p: met.p, enemies: met.riders, eggs: met.eggs, score: met.score, event: met.event,
        guard: if m.guard > 0 { m.guard - 1 } else { 0 },
    }
    if met.dead != "" {
        die(after, met.dead)
    } else if List.len(after.enemies) == 0 and List.len(after.eggs) == 0 {
        if after.wave == last_wave {
            { ..after, score: after.score + 1000, phase: "won", event: "All three waves cleared!" }
        } else {
            wave = after.wave + 1
            bonus_life = if wave > last_wave and wave % 2 == 0 and after.lives < 5 { 1 } else { 0 }
            {
                ..after,
                wave,
                lives: after.lives + bonus_life,
                score: after.score + 1000,
                enemies: spawn(wave, m.level),
                event: if bonus_life == 1 { "Wave ${wave.to_str()}! Extra life!" } else { "Wave ${wave.to_str()}!" },
            }
        }
    } else {
        after
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

steer : Model, I64, Str -> Model
steer = |m, dv, key| {
    vx = high(low(m.p.vx + dv, 2), -2)
    capped({ ..m, p: { ..m.p, vx }, error: "", path: "${m.path}${key}" })
}

## Winning is not the end of the quarter: continue banks an extra life
## (max five) and deals wave 4, and endless waves keep escalating.
continue_run : Model -> Model
continue_run = |m| capped({
    ..m,
    wave: last_wave + 1,
    lives: if m.lives < 5 { m.lives + 1 } else { m.lives },
    p: home,
    flap: Bool.False,
    guard: guard_beats,
    enemies: spawn(last_wave + 1, m.level),
    eggs: [],
    phase: "in_progress",
    error: "",
    path: "${m.path}c",
    event: "Endless wave ${(last_wave + 1).to_str()}! Extra life banked.",
})

## Rejected input is loud and free of side effects: it sets only the
## transient ERROR line (not on the tape, so snapshot bytes are unchanged)
## and moves no path, tick, score, debt or phase.
reject : Model, Str -> Model
reject = |m, msg| { ..m, error: msg }

## Net score and grade: hint debt is subtracted before grading.
net_score : Model -> U64
net_score = |m| if m.score > m.debt { m.score - m.debt } else { 0 }

grade : Model -> Str
grade = |m| {
    net = net_score(m)
    if net >= 9000 { "S" } else if net >= 7000 { "A" } else if net >= 5000 { "B" }
    else if net >= 3000 { "C" } else if net >= 1000 { "D" } else { "F" }
}

## The next run's level: a win escalates, a loss/forfeit eases, and a
## mid-run Reset keeps the level. Debt always carries over in full.
next_level : Model -> I64
next_level = |m|
    if m.phase == "won" { if m.level >= 3 { 3 } else { m.level + 1 } }
    else if m.phase == "lost" { if m.level <= -2 { -2 } else { m.level - 1 } }
    else { m.level }

new_run : Model, U64 -> Model
new_run = |m, seed| start_at(seed, m.debt, next_level(m))

## Retry/Reset replay this seed; Rematch deals the next seed (wrapping).
retry_run : Model -> Model
retry_run = |m| new_run(m, m.seed)

rematch_run : Model -> Model
rematch_run = |m| new_run(m, m.seed + 1)

## Quit is a forfeit, taped as q so a restore reproduces the loss (and the
## debt) exactly. It is refused once already lost, or on a full tape.
quit_run : Model -> Model
quit_run = |m|
    if m.phase == "lost" { reject(m, "Already lost - Retry, Rematch or Reset.") }
    else if Str.count_utf8_bytes(m.path) >= max_path { reject(m, "Tape full - Retry, Rematch or Reset.") }
    else { ..m, phase: "lost", lives: 0, paused: Bool.False, error: "", path: "${m.path}q", event: "You forfeited." }

## Priced hint: 250 debt (cap 1000), taped as h, advice for 40 beats.
## At the cap it is an ERROR with zero change, never a free re-roll.
advice : Model -> Str
advice = |m| {
    soonest = List.fold(m.eggs, 999, |acc, g| if g.t < acc { g.t } else { acc })
    nearest = List.fold(m.enemies, { b: m.p, d: 9999 }, |acc, e| {
        dx = I64.abs(e.x - m.p.x)
        d = low(dx, span - dx) + I64.abs(e.y - m.p.y)
        if d < acc.d { { b: e, d } } else { acc }
    })
    if m.p.y / 4 >= 9 and !over_floor(m.p.x / 4) { "low over the lava - Flap now or steer onto the stone floor (cols 5-18)." }
    else if List.len(m.eggs) > 0 { "grab the egg before it hatches in ${soonest.to_str()} beat(s); it pays 250 and stops a new rider." }
    else if List.len(m.enemies) > 0 and nearest.b.y + 2 <= m.p.y { "a rider near col ${(nearest.b.x / 4).to_str()} row ${(nearest.b.y / 4).to_str()} is above you - Flap above it or steer away; level meetings only bounce." }
    else if List.len(m.enemies) > 0 { "get above the rider near col ${(nearest.b.x / 4).to_str()} row ${(nearest.b.y / 4).to_str()} (you: col ${(m.p.x / 4).to_str()} row ${(m.p.y / 4).to_str()}), then meet it from above; Brake dives, Flap climbs." }
    else { "no riders or eggs left - the wave is about to clear." }
}

hint_run : Model -> Model
hint_run = |m|
    if m.phase != "in_progress" { reject(m, "No hint now - the run is over.") }
    else if m.debt >= debt_cap { reject(m, "Hint debt is capped at ${debt_cap.to_str()} - no more hints this run.") }
    else capped({ ..m, debt: m.debt + hint_price, hint: advice(m), hint_t: hint_beats, error: "", path: "${m.path}h" })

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
id_raw_update = |m, _pid, key|
    if key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "Restart" { retry_run(m) }
    else if key == "help" or key == "Help" or key == "HELP" or key == "?" { { ..m, show_help: !m.show_help, error: "" } }
    else if key == "q" or key == "Q" or key == "quit" or key == "Quit" or key == "QUIT" or key == "forfeit" or key == "Forfeit" or key == "FORFEIT" { quit_run(m) }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" { hint_run(m) }
    else if m.phase == "won" and (key == "c" or key == "C" or key == "continue" or key == "Continue" or key == "CONTINUE" or key == "next" or key == "Next" or key == "NEXT" or key == "endless" or key == "Endless" or key == "ENDLESS") { continue_run(m) }
    else if m.phase != "in_progress" and (key == "retry" or key == "Retry" or key == "RETRY") { retry_run(m) }
    else if m.phase != "in_progress" and (key == "rematch" or key == "Rematch" or key == "REMATCH" or key == "again" or key == "Again" or key == "AGAIN") { rematch_run(m) }
    else if m.phase == "lost" and (key == "next" or key == "Next" or key == "NEXT") { rematch_run(m) }
    else if m.phase != "in_progress" {
        # Beats are the clock, not the player: they stay silent after the end.
        if RocCap.is_beat(key) { m } else if m.phase == "won" {
            reject(m, "Not available now - Continue, Rematch, Retry, Reset, Quit or Help.")
        } else {
            reject(m, "Not available now - Retry, Rematch, Reset or Help.")
        }
    }
    else if key == "p" or key == "P" { { ..m, paused: !m.paused, error: "" } }
    else if key == "pause" or key == "Pause" or key == "PAUSE" { { ..m, paused: Bool.True, error: "" } }
    else if key == "resume" or key == "Resume" or key == "RESUME" { { ..m, paused: Bool.False, error: "" } }
    else if m.paused {
        if RocCap.is_beat(key) { m } else { reject(m, "Paused - Resume first, or use Hint, Help, Quit or Reset.") }
    }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" { steer({ ..m, show_help: Bool.False }, -1, "a") }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" { steer({ ..m, show_help: Bool.False }, 1, "d") }
    else if key == "f" or key == "F" or key == "w" or key == "W" or key == " " or key == "up" or key == "Up" or key == "UP" or key == "flap" or key == "Flap" or key == "FLAP" {
        capped({ ..m, flap: Bool.True, show_help: Bool.False, error: "", path: "${m.path}f" })
    }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "brake" or key == "Brake" or key == "BRAKE" {
        # Brake: kill sideways drift and dive, so stopping is one key,
        # not an exact count of opposite taps.
        capped({ ..m, p: { ..m.p, vx: 0, vy: high(m.p.vy, 2) }, flap: Bool.False, show_help: Bool.False, error: "", path: "${m.path}s" })
    }
    else if key == "continue" or key == "Continue" or key == "CONTINUE" or key == "next" or key == "Next" or key == "NEXT" or key == "rematch" or key == "Rematch" or key == "REMATCH" or key == "retry" or key == "Retry" or key == "RETRY" or key == "again" or key == "Again" or key == "AGAIN" {
        reject(m, "That is for after the run - Reset restarts this seed now (debt and level carry).")
    }
    else { reject(m, "Unknown command - use a Buttons label exactly: Left, Flap, Right, Brake, Hint, Pause, Help, Quit or Reset.") }

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

wave_tick_ms : U64 -> U64
wave_tick_ms = |wave|
    if wave <= last_wave {
        150
    } else {
        drop = (wave - last_wave) * 15
        if drop >= 60 { 90 } else { 150 - drop }
    }

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, wave_tick_ms(m.wave))

## ---- view ----------------------------------------------------------------------

cell_of : Body -> { row : I64, col : I64 }
cell_of = |b| { row: low(b.y / 4, lava_row), col: b.x / 4 }

at : Body, I64, I64 -> Bool
at = |b, row, col| {
    c = cell_of(b)
    c.row == row and c.col == col
}

square : Model, I64, I64 -> Str
square = |m, row, col|
    if at(m.p, row, col) {
        if m.phase == "lost" { "X" } else { "P" }
    } else if List.any(m.enemies, |e| at(e, row, col)) {
        "E"
    } else if List.any(m.eggs, |g| at(g.body, row, col)) {
        "o"
    } else if on_ledge(row, col) {
        "="
    } else if row == lava_row {
        if troll_up_at(m.level, m.wave, m.tick) and (col == 2 or col == 21) { "^" } else { "~" }
    } else {
        " "
    }

board_rows : Model -> List(Str)
board_rows = |m| List.map(RocList.indices(rows), |r| Str.join_with(List.map(RocList.indices(cols), |c| square(m, U64.to_i64_wrap(r), U64.to_i64_wrap(c))), ""))

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "All three waves cleared! C continues into endless waves, reset to play again, Rematch for the next seed." }
    else if m.phase == "lost" and m.event == "You forfeited." { "You forfeited. Retry replays this seed eased a level; Rematch deals the next seed eased." }
    else if m.phase == "lost" and m.event == "Out of moves." { "Out of moves. Retry this seed or Rematch for the next seed." }
    else if m.phase == "lost" { "${m.event} No lives left. Retry this seed or Rematch for the next seed." }
    else if m.paused { "PAUSED - Resume to keep flying." }
    else if m.path == "" { "F flaps, A and D steer. Hit riders from above, then grab their eggs." }
    else if m.event != "" { m.event }
    else { if m.wave > last_wave { "Endless wave ${m.wave.to_str()}: eggs hatch in ${hatch_at(m.wave, m.level).to_str()} beats. How deep can you go?" } else { "Wave ${m.wave.to_str()}: unseat every rider and collect the eggs." } }

## The goal is always on screen, not only before the first key.
goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" { "GOAL: reached - all 3 waves cleared. Continue deals endless wave 4 (faster hatching, longer troll reach, +1 life); Retry/Rematch/Reset escalate to level ${next_level(m).to_str()}." }
    else if m.phase == "lost" { "GOAL: run over at wave ${m.wave.to_str()} with ${net_score(m).to_str()} net points. Retry replays seed ${m.seed.to_str()} eased to level ${next_level(m).to_str()}; Rematch deals the next seed eased. Hint debt ${m.debt.to_str()} carries." }
    else if m.wave > last_wave { "GOAL: clear endless wave ${m.wave.to_str()} - unseat ${List.len(m.enemies).to_str()} rider(s), collect ${List.len(m.eggs).to_str()} egg(s) before they hatch in ${hatch_at(m.wave, m.level).to_str()} beats; even endless waves pay a life (max 5)." }
    else { "GOAL: clear wave ${m.wave.to_str()} of ${last_wave.to_str()} - unseat ${List.len(m.enemies).to_str()} rider(s) and collect ${List.len(m.eggs).to_str()} egg(s); clearing wave 3 wins. Level ${m.level.to_str()}." }

soonest_egg : Model -> U64
soonest_egg = |m| List.fold(m.eggs, 999, |acc, g| if g.t < acc { g.t } else { acc })

rider_above : Model -> Bool
rider_above = |m| List.any(m.enemies, |e| {
    dx = I64.abs(e.x - m.p.x)
    low(dx, span - dx) <= 8 and e.y + 2 <= m.p.y and m.p.y - e.y <= 10
})

## One danger at a time, worst first, derived from the state each frame.
danger_line : Model -> Str
danger_line = |m| {
    row = m.p.y / 4
    low_over_lava = row >= 9 and !over_floor(m.p.x / 4)
    next_beat = m.tick + 1
    reach = if eff_wave(m.wave, m.level) >= 6 { 40 } else if eff_wave(m.wave, m.level) >= 4 { 45 } else { 50 }
    until_troll = if next_beat % 60 < reach { reach - next_beat % 60 } else { 0 }
    if m.phase == "won" { "DANGER: none - run won. Quit forfeits it; Continue goes endless." }
    else if m.phase == "lost" { "DANGER: none - run over." }
    else if troll_up_at(m.level, m.wave, next_beat) and low_over_lava { "DANGER: the lava troll is reaching and you are low over the lava - flap now!" }
    else if low_over_lava { "DANGER: low over the lava - flap or steer onto the stone floor!" }
    else if eff_wave(m.wave, m.level) >= 2 and until_troll >= 1 and until_troll <= 5 and row >= 6 { "DANGER: the lava troll reaches in ${until_troll.to_str()} beat(s) - stay high or over the stone floor." }
    else if soonest_egg(m) <= 5 { "DANGER: an egg hatches in ${soonest_egg(m).to_str()} beat(s) - grab it for 250 or be ready for a new rider." }
    else if rider_above(m) { "DANGER: a rider is above you - flap above it or steer away." }
    else if m.lives == 1 { "DANGER: last life." }
    else { "DANGER: none right now." }
}

## The one declared button row. Every label is a token update accepts
## exactly as written, so the deck, the text box and the terminal agree.
button_row : Model -> Str
button_row = |m|
    if m.phase == "won" { "[Continue] [Rematch] [Retry] [Help] [Quit] [Reset]" }
    else if m.phase == "lost" { "[Retry] [Rematch] [Help] [Reset]" }
    else if m.paused { "[Resume] [Hint] [Help] [Quit] [Reset]" }
    else { "[Left] [Flap] [Right] [Brake] [Hint] [Pause] [Help] [Quit] [Reset]" }

view : Model -> Str
view = |m| {
    wave_label = if m.wave > last_wave { "Wave ${m.wave.to_str()} (endless)" } else { "Wave ${m.wave.to_str()} of ${last_wave.to_str()}" }
    paused_note = if m.paused { "  PAUSED" } else { "" }
    head = "JOUST FLAP  ${wave_label}  Score ${m.score.to_str()}  Lives ${m.lives.to_str()}${paused_note}"
    status = "Riders ${List.len(m.enemies).to_str()}  Eggs ${List.len(m.eggs).to_str()}  Beat ${m.tick.to_str()}  Seed ${m.seed.to_str()}"
    error_line = if m.error == "" { "" } else { "\nERROR: ${m.error}" }
    hint_line = if m.hint == "" { "" } else { "\nHINT: ${m.hint} (${m.hint_t.to_str()} beats left; hint debt ${m.debt.to_str()})" }
    help_line = if m.show_help { "\nHelp: A/D or Left/Right steer, F/W/space or Flap/Up flaps, S or Brake/Down brakes and dives. Unseat E from above, grab eggs o before they hatch, avoid lava ~ and the troll ^. Hint costs 250 debt (cap 1000, carried over Reset/Quit/restore, subtracted for GRADE); Quit forfeits. P/Pause pauses, Resume resumes; ? toggles help; Reset/Retry replay this seed, Rematch deals the next, Continue/Next after a win goes endless. Winning escalates the next run a level, losing eases it." } else { "" }
    grade_note = if m.phase == "in_progress" { " (provisional)" } else { " (final)" }
    "${head}\n${Str.join_with(board_rows(m), "\n")}\n${status}${error_line}\n${notice(m)}\n${goal_line(m)}\n${danger_line(m)}\nSCORE: ${m.score.to_str()} (net ${net_score(m).to_str()} after ${m.debt.to_str()} hint debt)\nGRADE: ${grade(m)}${grade_note} at level ${m.level.to_str()}${hint_line}${help_line}\nButtons: ${button_row(m)}\nKeys: A/D steer, F/W/space flap, S brake, H hint, P pause, ? help, Q quit, reset"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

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
    result = "{\"app_id\":\"joust-flap\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Joust Flap ${m.phase} at wave ${m.wave.to_str()}, ${pts} points\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"paused\":${paused_json},\"score\":${pts},\"p1\":${pts},\"net\":${net_score(m).to_str()},\"debt\":${m.debt.to_str()},\"grade\":\"${grade(m)}\",\"level\":${m.level.to_str()},\"wave\":${m.wave.to_str()},\"lives\":${m.lives.to_str()},\"riders\":${List.len(m.enemies).to_str()},\"eggs\":${List.len(m.eggs).to_str()},\"beat\":${m.tick.to_str()},\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input (h hint,
# q forfeit included), so restore rebuilds the whole fight. JF1/JF2 are
# the legacy formats and a fresh/default run still snapshots byte-identical
# to before. JF3 is additive, used only when carry-in debt or a non-zero
# level must survive: JF3<debt/250 digit 0-4><level+2 digit 0-5><paused
# 0/1><seed><tape>. Forged JF3 headers outside those bounds, a JF3 that
# should have been JF1/JF2, or a paused JF2/JF3 of a finished run restore
# to init(0), as do over-budget or non-canonical tapes (Tape.replay_seed).
jf3_header : Model -> Str
jf3_header = |m| "JF3${(m.base_debt / hint_price).to_str()}${(m.level + 2).to_str()}${if m.paused { "1" } else { "0" }}"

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
id_raw_snapshot = |m|
    if m.base_debt == 0 and m.level == 0 {
        Tape.write_seed(if m.paused { "JF2" } else { "JF1" }, m.seed, m.path)
    } else {
        Tape.write_seed(jf3_header(m), m.seed, m.path)
    }

digit_at : Str, U64 -> U64
digit_at = |text, idx| {
    b = List.get(Str.to_utf8(text), idx) ?? 0
    if b == 48 { 0 } else if b == 49 { 1 } else if b == 50 { 2 } else if b == 51 { 3 }
    else if b == 52 { 4 } else if b == 53 { 5 } else if b == 54 { 6 } else if b == 55 { 7 }
    else if b == 56 { 8 } else if b == 57 { 9 } else { 99 }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.starts_with(text, "JF3") {
        d = digit_at(text, 3)
        l = digit_at(text, 4)
        p = digit_at(text, 5)
        if d > 4 or l > 5 or p > 1 or (d == 0 and l == 2) {
            init(0)
        } else {
            header = "JF3${d.to_str()}${l.to_str()}${p.to_str()}"
            match Tape.replay_seed(text, header, { seeds: seed_count, budget: max_path }, |seed| start_at(seed, d * hint_price, U64.to_i64_wrap(l) - 2), step_key, |m| Tape.write_seed(header, m.seed, m.path)) {
                Ok(m) => if p == 1 { if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) } } else { m }
                Err(_) => init(0)
            }
        }
    } else if Str.starts_with(text, "JF2") {
        match Tape.replay_seed(text, "JF2", { seeds: seed_count, budget: max_path }, start, step_key, |m| Tape.write_seed("JF2", m.seed, m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        Tape.replay_seed(text, "JF1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) ?? init(0)
    }

## ---- tests -------------------------------------------------------------------

## Seed 2: a full game, all three waves cleared with one life lost.
route_two : Str
route_two = "af.a.f...f...f...f.....f.f...f..f.f.f.f..............f.f.f..f...f...af.d.f...df.d.a.af.d.d..af.d.af.a.....f...f.f..f.......f.f.f.......d.df.df.df..f............f.f.......f.f.f...a.a....af.af.f..f......d.d.d.d...f.f.f...af.a.d.d.f.f.....a.af.a.a...f.f..f...f..d.df.d.d.f...f.....f.f..df.df.df.d....a.a.df.df.f.d.d.d.a...af.af.f..f...f......d.d.d.d...f.f..f.........a.a.a.a...f.f............f.af.a.af.a..f...f..........f.f.f...d.d."

body : I64, I64, I64, I64 -> Body
body = |x, y, vx, vy| { x, y, vx, vy }

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(2), route_two)
    out.phase == "won" and out.wave == 3 and out.lives == 2 and out.score == 9750 and out.tick == 280
    and restore(snapshot(out)) == out and Str.contains(view(out), "C continues into endless waves")
}
expect board_rows(init(0)) == [
    "                        ", "                        ", "                        ", "  E                   E ",
    "=====              =====", "         ======         ", "                        ", "                        ",
    "======            ======", "           P            ", "~~~~~==============~~~~~",
]
expect List.len(init(0).enemies) == 2 and init(0).rng == 1 and init(92) == init(2)

# Beats wait for the first key. A flap climbs 2 quarters, the next 3, then
# gravity takes over; a lone flap peaks and falls back.
expect play(init(0), "....") == init(0)
expect play(init(0), "f.").p == body(44, 34, 0, -2) and play(init(0), "f.f.").p == body(44, 31, 0, -3)
expect play(init(0), "f...").p == body(44, 33, 0, 0)
expect play(init(0), "d....").p == body(48, 37, 1, 1) and play(init(0), "d....").tick == 4
expect play(init(0), "aaa").p.vx == -2 and play(init(0), "ddd").p.vx == 2 and play(init(0), "aaa").path == "aaa"

# Running left off the floor ends in the lava and costs a life.
expect {
    hot = play(init(0), "aa${dots(15)}")
    hot.lives == 2 and hot.event == "You fell into the lava." and hot.p == home and hot.guard == 8
    and play(init(0), "aa${dots(14)}").lives == 3
}

# The first rider of the seed 2 game goes down on beat 30.
expect {
    hit = play(init(2), RocText.text_of(List.take_first(Str.to_utf8(route_two), 44)))
    hit.event == "Rider unseated!" and hit.score == 500 and List.len(hit.enemies) == 1 and List.len(hit.eggs) == 1 and hit.tick == 30
}

# Jousts: higher by 2 unseats, lower by 2 is unseated, level bounces apart.
expect {
    above = tick({ ..init(0), p: body(44, 18, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    above.score == 500 and above.enemies == [] and above.eggs == [{ body: body(47, 21, 0, 0), t: 40 }]
}
expect {
    below = tick({ ..init(0), p: body(44, 22, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    below.lives == 2 and below.event == "A rider unseated you." and below.enemies == [body(47, 21, -1, 1)]
}
expect {
    level = tick({ ..init(0), p: body(44, 20, 1, 0), enemies: [body(48, 20, -1, 0)], eggs: [] })
    level.event == "Lances clashed." and level.p == body(45, 21, -1, 1) and level.enemies == [body(47, 21, 1, 1)]
}

# Eggs: touched ones score 250, a last-beat egg hatches, lava swallows one.
expect {
    grab = tick({ ..init(0), p: body(44, 20, 0, 0), eggs: [{ body: body(45, 21, 0, 0), t: 30 }] })
    grab.score == 250 and grab.eggs == [] and grab.event == "Egg collected."
}
expect tick({ ..init(0), enemies: [], eggs: [{ body: body(8, 12, 0, 0), t: 1 }] }).enemies == [body(8, 13, 1, 0)]
expect tick({ ..init(0), enemies: [], eggs: [{ body: body(8, 12, 0, 0), t: 2 }] }).eggs == [{ body: body(8, 13, 0, 1), t: 1 }]
expect {
    sunk = tick({ ..init(0), enemies: [body(8, 12, 1, 0)], eggs: [{ body: body(4, 39, 0, 3), t: 9 }] })
    sunk.eggs == [] and sunk.enemies == [body(9, 13, 1, 1)]
}

# The lava troll reaches up for beats 50-59 of every 60 from wave 2.
expect {
    grabbed = tick({ ..init(0), wave: 2, tick: 49, p: body(4, 36, 0, 0), enemies: [], eggs: [] })
    grabbed.lives == 2 and grabbed.event == "The lava troll grabbed you."
}
expect {
    clear = tick({ ..init(0), wave: 2, tick: 39, p: body(4, 36, 0, 0), enemies: [], eggs: [] })
    clear.lives == 3 and clear.wave == 3 and clear.score == 1000 and List.len(clear.enemies) == 4
    and List.all(clear.enemies, |e| I64.abs(e.vx) == 2)
}
expect troll_up(1, 55) == Bool.False and troll_up(2, 110) and !troll_up(3, 49)

# The last life ends the game; nothing moves afterwards but reset.
expect {
    over = die({ ..init(0), lives: 1 }, "You fell into the lava.")
    over.phase == "lost" and over.lives == 0 and Str.contains(view(over), "No lives left.")
    and update(over, 1, "f").error != "" and update(over, 1, "f").path == over.path
    and update(over, 1, "reset") == start_at(0, 0, -1) and update(over, 1, "Reset") == start_at(0, 0, -1)
}
expect {
    out = play(init(2), route_two)
    update(out, 1, "f").error != "" and update(out, 1, "f").phase == "won" and update(out, 1, "tick") == out
}

expect restore(snapshot(play(init(7), "fd.f..a."))) == play(init(7), "fd.f..a.")
expect restore("${snapshot(play(init(0), "f."))}z") == init(0) and restore("${snapshot(play(init(0), "f."))}q").phase == "lost"
expect restore("JF1") == init(0) and restore("JF100f.") == init(0) and restore("bad") == init(0) and restore("JF199") == init(89)
expect Str.contains(records(play(init(2), route_two)), "\"outcome\":\"won\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(wants(play(init(0), "f")), "time.tick:150") and !Str.contains(wants(init(0)), "time.tick")

# Aliases: flap/steer, S brakes to a stop and dives in one key.
expect update(init(0), 1, "W").flap and update(init(0), 1, " ").flap and update(init(0), 1, "A").p.vx == -1
expect {
    braked = play(init(0), "ddds")
    braked.p.vx == 0 and braked.p.vy == 2 and braked.path == "ddds"
    and restore(snapshot(braked)) == braked
}

# Endless: winning offers a continue; wave 4 deals four fast riders and
# banks a life, clearing it deals wave 5 instead of ending, and the
# whole run still replays from its snapshot tape.
expect {
    out = play(init(2), route_two)
    cont = update(out, 1, "c")
    cleared = tick({ ..cont, enemies: [], eggs: [] })
    cont.phase == "in_progress" and cont.wave == 4 and cont.lives == 3
    and List.len(cont.enemies) == 4 and List.all(cont.enemies, |e| I64.abs(e.vx) == 2)
    and cleared.wave == 5 and cleared.phase == "in_progress" and cleared.score == cont.score + 1000
    and restore(snapshot(cont)) == cont
    and hatch_for_wave(3) == 40 and hatch_for_wave(4) == 32 and hatch_for_wave(9) == 16
    and troll_up(4, 45) and !troll_up(3, 45) and troll_up(6, 40)
}

# Oracle: pause freezes simulation and drops time.tick without consuming path,
# round-trips via JF2 snapshot, rejects forged won JF2, and help shows cleanly.
expect {
    running = play(init(0), "fd.")
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    out = play(init(2), route_two)
    forged_won = Tape.write_seed("JF2", out.seed, out.path)
    paused.paused
        and paused.path == running.path
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "f").error != "" and update(paused, 1, "f").path == paused.path
        and update(paused, 1, "a").error != "" and update(paused, 1, "Left").paused
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(running), "time.tick:150")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and Str.contains(view(paused), "Buttons: [Resume] [Hint] [Help] [Quit] [Reset]")
        and Str.contains(records(paused), "\"paused\":true")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(snapshot(paused)) == paused
        and restore(forged_won) == init(0)
        and restore("JF200z") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(out, 1, "pause").error != "" and update(out, 1, "pause").phase == "won"
        and update(init(0), 1, "p").paused
        and update(init(0), 1, "p").path == ""
        and !Str.contains(wants(update(init(0), 1, "p")), "time.tick")
}

# Buttons: the declared row's labels are accepted exactly as written in
# every phase (the old paused row offered a dead [Reset]), and the text
# aliases canonicalise onto the same tape keys as the single letters.
expect {
    start_view = view(init(0))
    Str.contains(start_view, "Buttons: [Left] [Flap] [Right] [Brake] [Hint] [Pause] [Help] [Quit] [Reset]")
        and Str.contains(start_view, "GOAL: clear wave 1 of 3") and Str.contains(start_view, "DANGER: none") and Str.contains(start_view, "SCORE: 0") and Str.contains(start_view, "GRADE: F (provisional) at level 0")
        and update(init(0), 1, "Left").p.vx == -1 and update(init(0), 1, "Left").path == "a"
        and update(init(0), 1, "Right").p.vx == 1 and update(init(0), 1, "RIGHT").path == "d"
        and update(init(0), 1, "Flap").flap and update(init(0), 1, "UP").path == "f"
        and update(play(init(0), "dd"), 1, "Brake").p.vx == 0
        and update(play(init(0), "dd"), 1, "Down").path == "dds"
        and update(init(0), 1, "Pause").paused
        and update(update(init(0), 1, "Pause"), 1, "Resume").paused == Bool.False
        and update(init(0), 1, "Help").show_help
        and update(play(init(7), "fd."), 1, "Reset") == init(7)
        and Str.contains(view(update(init(0), 1, "Pause")), "Buttons: [Resume] [Hint] [Help] [Quit] [Reset]") and update(init(0), 1, "Hint").debt == 250 and update(init(0), 1, "Quit").phase == "lost"
}

# Junk input is a loud ERROR, changes no game state (snapshot bytes are
# identical), and the next accepted command clears it.
expect {
    running = play(init(0), "fd.")
    bad = update(running, 1, "xyzzy")
    bad.error != "" and Str.contains(view(bad), "ERROR: Unknown command") and snapshot(bad) == snapshot(running) and bad.debt == running.debt
        and bad.path == running.path and bad.tick == running.tick and bad.score == running.score
        and update(bad, 1, "Left").error == ""
        and restore(snapshot(bad)) == running and bad.score == running.score and bad.phase == running.phase
        and update(running, 1, "Continue").error != "" and update(running, 1, "Rematch").phase == "in_progress"
        and update(running, 1, "").error != ""
}

# Goal and DANGER feedback track the state: troll reaching, low over lava,
# an egg about to hatch, a rider overhead, and the last life.
expect {
    troll = { ..init(0), wave: 2, tick: 49, p: body(4, 36, 0, 0) }
    soon = { ..init(0), wave: 2, tick: 44, p: body(44, 28, 0, 0) }
    egg = { ..init(0), eggs: [{ body: body(8, 12, 0, 0), t: 3 }] }
    above = { ..init(0), p: body(44, 24, 0, 0), enemies: [body(46, 18, 1, 0)] }
    Str.contains(danger_line(troll), "lava troll is reaching")
        and Str.contains(danger_line(soon), "reaches in 5 beat(s)")
        and Str.contains(danger_line({ ..init(0), p: body(4, 36, 0, 0) }), "low over the lava")
        and Str.contains(danger_line(egg), "hatches in 3 beat(s)")
        and Str.contains(danger_line(above), "rider is above you")
        and danger_line({ ..init(0), lives: 1 }) == "DANGER: last life."
        and danger_line(init(0)) == "DANGER: none right now."
        and Str.contains(view(troll), "DANGER:")
}

# Win to completion through the buttons: Continue (or C/Next) deals the
# escalating endless wave, play continues on the same tape, and clearing
# it deals the next wave instead of ending.
expect {
    out = play(init(2), route_two)
    cont = update(out, 1, "Continue")
    flown = play(cont, "f.f.")
    cleared = tick({ ..cont, enemies: [], eggs: [] })
    Str.contains(view(out), "Buttons: [Continue] [Rematch] [Retry] [Help] [Quit] [Reset]") and Str.contains(view(out), "GRADE: S (final)")
        and Str.contains(view(out), "GOAL: reached")
        and update(out, 1, "C") == cont and update(out, 1, "Next") == cont
        and cont.wave == 4 and cont.phase == "in_progress"
        and flown.tick == cont.tick + 2 and flown.phase == "in_progress"
        and restore(snapshot(flown)) == flown
        and cleared.wave == 5 and Str.contains(goal_line(cleared), "endless wave 5")
        and update(out, 1, "Retry") == start_at(2, 0, 1) and update(out, 1, "Rematch") == start_at(3, 0, 1) and update(out, 1, "Reset") == start_at(2, 0, 1)
}

# Lose to completion, then out of the dead end: Retry replays the seed,
# Rematch/Next/again deal the next seed (wrapping at the seed count),
# and the new run plays and snapshots from its own empty tape.
expect {
    sunk = tick({ ..init(5), lives: 1, p: body(4, 39, 0, 3), enemies: [body(88, 12, -1, 0)] })
    rematch = update(sunk, 1, "Rematch")
    flown = update(rematch, 1, "Flap")
    sunk.phase == "lost" and sunk.lives == 0
        and Str.contains(view(sunk), "Buttons: [Retry] [Rematch] [Help] [Reset]")
        and Str.contains(view(sunk), "Retry replays seed 5")
        and update(sunk, 1, "Retry") == start_at(5, 0, -1)
        and rematch == start_at(6, 0, -1) and update(sunk, 1, "Next") == start_at(6, 0, -1)
        and update(sunk, 1, "again") == start_at(6, 0, -1)
        and update(die({ ..init(89), lives: 1 }, "x"), 1, "Rematch") == start_at(0, 0, -1)
        and flown.path == "f" and restore(snapshot(play(rematch, "f."))) == play(rematch, "f.")
        and update(sunk, 1, "tick") == sunk
}

# Hint debt: priced, capped, taped, and carried through Reset, Quit and
# restore. A mid-run Reset keeps level and debt, so neither can be farmed
# away; the grade is taken on the net score.
expect {
    hinted = update(play(init(0), "fd."), 1, "Hint")
    capped_debt = play(init(0), "hhhh")
    fifth = update(capped_debt, 1, "Hint")
    reset = update(hinted, 1, "Reset")
    quit = update(hinted, 1, "Quit")
    eased = update(quit, 1, "Retry")
    hinted.debt == 250 and hinted.hint != "" and hinted.hint_t == 40 and hinted.path == "fd.h"
        and Str.contains(view(hinted), "HINT:") and Str.contains(view(hinted), "SCORE: 0 (net 0 after 250 hint debt)")
        and restore(snapshot(hinted)) == hinted
        and capped_debt.debt == 1000 and fifth.error != "" and fifth.debt == 1000 and fifth.path == capped_debt.path
        and Str.contains(view(fifth), "ERROR:")
        and reset == start_at(0, 250, 0) and restore(snapshot(reset)) == reset
        and Str.starts_with(snapshot(reset), "JF3")
        and quit.phase == "lost" and quit.lives == 0 and quit.debt == 250
        and Str.contains(view(quit), "You forfeited.") and restore(snapshot(quit)) == quit
        and eased == start_at(0, 250, -1) and eased.lives == 4 and restore(snapshot(eased)) == eased
        and update(quit, 1, "Quit").error != "" and update(quit, 1, "Hint").error != ""
        and play(hinted, dots(5)).hint_t == 35
}

# Win escalates, loss eases, both bounded; level changes lives, rider
# speed, hatching and the troll, while level 0 stays the original game.
expect {
    out = play(init(2), route_two)
    harder = update(out, 1, "Rematch")
    sunk = update(init(0), 1, "Quit")
    easier = update(sunk, 1, "Rematch")
    harder.level == 1 and harder.lives == 2 and easier.level == -1 and easier.lives == 4
        and next_level({ ..out, level: 3 }) == 3 and next_level({ ..sunk, level: -2 }) == -2
        and speed_at(2, 1) == 2 and speed_at(3, -1) == 1 and speed_at(3, 0) == 2
        and hatch_at(1, 1) == 36 and hatch_at(1, -2) == 48 and hatch_at(9, 3) == 12
        and troll_up_at(1, 1, 55) and !troll_up_at(-1, 2, 55) and troll_up_at(0, 2, 55)
        and restore(snapshot(harder)) == harder and restore(snapshot(easier)) == easier
        and grade(out) == "S" and grade({ ..out, debt: 2000 }) == "A" and net_score({ ..out, debt: 99999 }) == 0
}

# Legacy snapshots are preserved byte-for-byte at the default level/debt,
# JF3 is additive for carried state, and forged headers are bounded.
expect {
    carried = start_at(7, 500, 2)
    paused_carried = update(carried, 1, "Pause")
    snapshot(init(0)) == "JF110" and snapshot(init(2)) == "JF112"
        and snapshot(update(init(0), 1, "Pause")) == "JF210"
        and restore("JF110f.") == play(init(0), "f.")
        and restore("JF199") == init(89)
        and restore(snapshot(carried)) == carried
        and restore(snapshot(paused_carried)) == paused_carried
        and restore("JF392010") == init(0)
        and restore("JF320910") == init(0)
        and restore("JF320210") == init(0)
        and restore("JF302010") == init(0)
        and restore("JF3") == init(0)
}

# Endless waves 4+ preserve score & lives, accelerate tick/hatch/speed, and round-trip through snapshot/restore.
expect {
    out = play(init(2), route_two)
    w4 = update(out, 1, "endless")
    w4.phase == "in_progress"
        and w4.wave == 4
        and w4.score == out.score
        and w4.lives == out.lives + 1
        and wave_tick_ms(w4.wave) < wave_tick_ms(1)
        and hatch_at(w4.wave, w4.level) < hatch_at(1, w4.level)
        and Str.contains(wants(w4), "time.tick:135")
        and restore(snapshot(w4)) == w4
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:150 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:150\",\"ok\":false,\"error\":\"cap_denied\"}")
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
