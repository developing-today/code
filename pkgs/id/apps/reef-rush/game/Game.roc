# Reef Rush scalar reference simulation. Coordinates and motion are integer,
# and `step` is manual: no host clock participates in state evolution.
#
# The playable layer below wraps the simulation: a lure steers a school of 48
# around the shrinking reef into four kelp beds, one after another. Each X
# swims ten simulation ticks, so play advances only on input. Button labels
# and word aliases (any capitalization) normalize to the canonical tape
# letters before recording, so snapshots stay canonical.
import rng.Rng
import lib.RocList
import kit.Tape
import primitives.Cohort


Agent : { id : U64, x : I64, y : I64, vx : I64, vy : I64 }
Reef : { x : I64, y : I64, radius : I64 }
Sim : { seed : U64, tick : U64, reef : Reef, agents : List(Agent) }
Bed : { x : I64, y : I64 }
Model : {
    seed : U64, difficulty : U64, sim : Sim, order : List(U64), fed : U64,
    moves : U64, col : U64, row : U64, phase : Str, path : Str,
    note : Str, hints : U64, wave : U64, banked : U64, endless : Bool,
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
    program = { init: new_game, update, view, layout, records, wants, snapshot, restore }
}

neighbor_radius : I64
neighbor_radius = 120

arena_size : I64
arena_size = 1000

init : U64, U64 -> Sim
init = |seed, count| {
    actual_seed = if seed == 0 { 88172645463325252 } else { seed }
    agents = spawn(actual_seed, 0, count, [])
    { seed: seed, tick: 0, reef: { x: 500, y: 500, radius: 400 }, agents: agents }
}

spawn : U64, U64, U64, List(Agent) -> List(Agent)
spawn = |rng, id, count, agents|
    if id >= count {
        agents
    } else {
        next = xorshift(rng)
        next2 = xorshift(next)
        agent = {
            id: id,
            x: (next % 1000).to_i64_wrap(),
            y: (next2 % 1000).to_i64_wrap(),
            vx: 0,
            vy: 0,
        }
        spawn(xorshift(next2), id + 1, count, List.append(agents, agent))
    }

xorshift : U64 -> U64
xorshift = |state| {
    a = U64.bitwise_xor(state, U64.shl_wrap(state, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# Scalar oracle: all agents, in stable order, with exact squared-distance cutoff.
all_pairs_neighborhood : List(Agent), Agent, I64 -> List(Agent)
all_pairs_neighborhood = |agents, focal, radius| {
    radius_squared = radius * radius
    List.keep_if(agents, |candidate| {
        dx = candidate.x - focal.x
        dy = candidate.y - focal.y
        candidate.id != focal.id and dx * dx + dy * dy <= radius_squared
    })
}

# Candidate cell-range query; radius-sized cells guarantee that a neighbor can
# only be in the focal cell or one of its eight adjacent cells.
sampled_neighborhood : List(Agent), Agent, I64 -> List(Agent)
sampled_neighborhood = |agents, focal, radius| {
    focal_cell_x = focal.x / radius
    focal_cell_y = focal.y / radius
    radius_squared = radius * radius
    List.keep_if(agents, |candidate| {
        dx = candidate.x - focal.x
        dy = candidate.y - focal.y
        cell_dx = candidate.x / radius - focal_cell_x
        cell_dy = candidate.y / radius - focal_cell_y
        candidate.id != focal.id
            and cell_dx >= -1 and cell_dx <= 1
            and cell_dy >= -1 and cell_dy <= 1
            and dx * dx + dy * dy <= radius_squared
    })
}

steering : Reef, List(Agent), Agent -> (I64, I64)
steering = |reef, agents, focal| {
    neighbors = sampled_neighborhood(agents, focal, neighbor_radius)
    count = List.len(neighbors).to_i64_wrap()
    (school_x, school_y) =
        if count == 0 {
            (0, 0)
        } else {
            sum_x = List.fold(neighbors, 0, |sum, item| sum + item.x)
            sum_y = List.fold(neighbors, 0, |sum, item| sum + item.y)
            (clamp(sum_x / count - focal.x, -1, 1), clamp(sum_y / count - focal.y, -1, 1))
        }
    (reef_x, reef_y) = reef_avoidance(reef, focal)
    (focal.vx + school_x + reef_x, focal.vy + school_y + reef_y)
}

reef_avoidance : Reef, Agent -> (I64, I64)
reef_avoidance = |reef, agent| {
    dx = agent.x - reef.x
    dy = agent.y - reef.y
    if dx * dx + dy * dy >= reef.radius * reef.radius {
        (0, 0)
    } else if dx == 0 and dy == 0 {
        match agent.id % 4 {
            0 => (0, -2)
            1 => (2, 0)
            2 => (0, 2)
            _ => (-2, 0)
        }
    } else {
        (clamp(dx, -2, 2), clamp(dy, -2, 2))
    }
}

clamp : I64, I64, I64 -> I64
clamp = |value, low, high| if value < low { low } else if value > high { high } else { value }

step : Sim -> Sim
step = |model| {
    next_agents = List.map(model.agents, |agent| {
        (next_vx, next_vy) = steering(model.reef, model.agents, agent)
        {
            ..agent,
            vx: next_vx,
            vy: next_vy,
            x: wrap(agent.x + next_vx, arena_size),
            y: wrap(agent.y + next_vy, arena_size),
        }
    })
    next_radius = if model.reef.radius > 1 { model.reef.radius - 1 } else { 1 }
    { ..model, tick: model.tick + 1, reef: { ..model.reef, radius: next_radius }, agents: next_agents }
}

wrap : I64, I64 -> I64
wrap = |value, limit| {
    # Velocities accumulate over time and can cross several arena widths.
    # Normalize the whole displacement, including negative steps.
    remainder = value % limit
    if remainder < 0 { remainder + limit } else { remainder }
}

replay : Sim, U64 -> Sim
replay = |model, ticks|
    if ticks == 0 { model } else { replay(step(model), ticks - 1) }

# Deterministic non-cryptographic checksum for replay equality and profiling.
state_hash : Sim -> U64
state_hash = |model| {
    initial_hash = hash_words([model.seed, model.tick, model.reef.x.to_u64_wrap(), model.reef.y.to_u64_wrap(), model.reef.radius.to_u64_wrap()], 2166136261)
    List.fold(model.agents, initial_hash, |hash, agent| {
        hash_words([agent.id, agent.x.to_u64_wrap(), agent.y.to_u64_wrap(), agent.vx.to_u64_wrap(), agent.vy.to_u64_wrap()], hash)
    })
}

hash_words : List(U64), U64 -> U64
hash_words = |words, initial|
    List.fold(words, initial, |hash, word| {
        mixed = U64.bitwise_xor(U64.bitwise_and(hash, 0xFFFFFFFF), U64.bitwise_and(word, 0xFFFFFFFF))
        U64.bitwise_and(mixed * 16777619, 0xFFFFFFFF)
    })

all_pairs_steering : Reef, List(Agent), Agent -> (I64, I64)
all_pairs_steering = |reef, agents, focal| {
    neighbors = all_pairs_neighborhood(agents, focal, neighbor_radius)
    count = List.len(neighbors).to_i64_wrap()
    (school_x, school_y) =
        if count == 0 {
            (0, 0)
        } else {
            sum_x = List.fold(neighbors, 0, |sum, item| sum + item.x)
            sum_y = List.fold(neighbors, 0, |sum, item| sum + item.y)
            (clamp(sum_x / count - focal.x, -1, 1), clamp(sum_y / count - focal.y, -1, 1))
        }
    (reef_x, reef_y) = reef_avoidance(reef, focal)
    (focal.vx + school_x + reef_x, focal.vy + school_y + reef_y)
}

sampled_oracle_matches = |model| {
    sample_ids = [0, 1, 17, 127, 511, 1023, 2047, 4095]
    List.all(sample_ids, |id|
        match List.get(model.agents, id) {
            Ok(focal) => steering(model.reef, model.agents, focal) == all_pairs_steering(model.reef, model.agents, focal)
            Err(_) => True
        }
    )
}

# Seeded 4096-agent oracle and deterministic manual-step replay checks.
seeded = init(0x5eed, 4096)
expect List.len(seeded.agents) == 4096
expect state_hash(seeded) == state_hash(init(0x5eed, 4096))
expect sampled_oracle_matches(seeded)
expect reef_avoidance(seeded.reef, { id: 0, x: 500, y: 500, vx: 0, vy: 0 }) == (0, -2)
replay_seeded = init(0x5eed, 64)
replayed = replay(replay_seeded, 8)
replayed_again = replay(init(0x5eed, 64), 8)
expect state_hash(replayed) == state_hash(replayed_again)
expect state_hash(replayed) != state_hash(replay_seeded)
expect replayed.tick == 8
expect step(replay_seeded).reef.radius == replay_seeded.reef.radius - 1

# Both axes can cross multiple boundaries while keeping the same velocity.
expect {
    original = init(7, 0)
    fast = { ..original, agents: [{ id: 0, x: 50, y: 80, vx: 5001, vy: -4003 }] }
    first = step(fast)
    fifth = replay(fast, 5)
    first.agents == [{ id: 0, x: 51, y: 77, vx: 5001, vy: -4003 }]
        and fifth.agents == [{ id: 0, x: 55, y: 65, vx: 5001, vy: -4003 }]
        and fifth.tick == 5
}

expect wrap(-2000, 1000) == 0 and wrap(3000, 1000) == 0

## ---- playable layer ------------------------------------------------------------

school_size : U64
school_size = 48

ticks_per_swim : U64
ticks_per_swim = 10

top_speed : I64
top_speed = 6

bed_radius : I64
bed_radius = 150

grid_columns : U64
grid_columns = 20

grid_rows : U64
grid_rows = 10

## Accepted inputs before the run times out.
max_path : U64
max_path = 400

seed_count : U64
seed_count = 90

beds : List(Bed)
beds = [{ x: 175, y: 150 }, { x: 825, y: 150 }, { x: 825, y: 850 }, { x: 175, y: 850 }]

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 72 } else if difficulty == 2 { 56 } else { 44 }

wave_budget : Model -> U64
wave_budget = |m| {
    base = budget(m.difficulty)
    drop = if m.wave <= 1 { 0 } else { (m.wave - 1) * 4 }
    if base > 28 + drop { base - drop } else { 28 }
}

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

## A seeded order for the four beds.
bed_order : U64 -> List(U64)
bed_order = |s| {
    dealt = List.fold([4, 3, 2, 1], { rng: s + 1, left: [0, 1, 2, 3], picked: [] }, |acc, span| {
        pick = Rng.park_miller_sample(acc.rng, span)
        chosen = List.get(acc.left, pick.index) ?? 0
        { rng: pick.rng, left: List.keep_if(acc.left, |b| b != chosen), picked: List.append(acc.picked, chosen) }
    })
    dealt.picked
}

begin : U64, U64 -> Model
begin = |seed, difficulty| {
    s = seed % seed_count
    { seed: s, difficulty, sim: init(s + 1, school_size), order: bed_order(s), fed: 0, moves: 0, col: 10, row: 5, phase: "in_progress", path: "", note: "", hints: 0, wave: 1, banked: 0, endless: Bool.False }
}

new_game : U64 -> Model
new_game = |seed| begin(seed, 2)

current_bed : Model -> Bed
current_bed = |m| List.get(beds, List.get(m.order, m.fed) ?? 0) ?? { x: 175, y: 150 }

in_bed : Sim, Bed -> U64
in_bed = |sim, bed| List.count_if(sim.agents, |a| {
    dx = a.x - bed.x
    dy = a.y - bed.y
    dx * dx + dy * dy <= bed_radius * bed_radius
})

lure_x : Model -> I64
lure_x = |m| (m.col * 50 + 25).to_i64_wrap()

lure_y : Model -> I64
lure_y = |m| (m.row * 100 + 50).to_i64_wrap()

## One simulation tick with the school also pulled one unit toward the lure
## and speed capped, so the school can be steered. `step` stays the
## unsteered reference.
swim_tick : Sim, I64, I64, I64 -> Sim
swim_tick = |sim, target_x, target_y, pull| {
    next_agents = List.map(sim.agents, |agent| {
        (core_vx, core_vy) = steering(sim.reef, sim.agents, agent)
        vx = clamp(core_vx + clamp(target_x - agent.x, 0 - pull, pull), 0 - top_speed, top_speed)
        vy = clamp(core_vy + clamp(target_y - agent.y, 0 - pull, pull), 0 - top_speed, top_speed)
        { ..agent, vx, vy, x: wrap(agent.x + vx, arena_size), y: wrap(agent.y + vy, arena_size) }
    })
    next_radius = if sim.reef.radius > 1 { sim.reef.radius - 1 } else { 1 }
    { ..sim, tick: sim.tick + 1, reef: { ..sim.reef, radius: next_radius }, agents: next_agents }
}

# X is a normal swim. C is a surge: twice the ticks at double lure
# pull for two swims of budget - the tool for dragging a scattered
# school across the arena, and a real gamble near the budget's end.
swim_with : Model, U64, I64, U64, Str -> Model
swim_with = |m, ticks, pull, cost, mark| {
    sim = List.fold(RocList.indices(ticks), m.sim, |acc, _i| swim_tick(acc, lure_x(m), lure_y(m), pull))
    moves = m.moves + cost
    in_count = in_bed(sim, current_bed(m))
    fed = if in_count * 2 >= school_size { m.fed + 1 } else { m.fed }
    limit = wave_budget(m)
    phase = if fed == 4 { "won" } else if moves >= limit { "lost" } else { "in_progress" }
    beds_left = 4 - fed
    if fed == 4 and m.endless {
        earned = points({ ..m, sim, moves, fed, phase: "won" })
        next_w = m.wave + 1
        fresh = begin(m.seed + m.wave, m.difficulty)
        { ..fresh, seed: m.seed, difficulty: m.difficulty, wave: next_w, banked: earned, endless: Bool.True, path: "${m.path}${mark}", note: "NOTICE: Wave ${m.wave.to_str()} cleared! Endless wave ${next_w.to_str()} - score ${earned.to_str()} banked, tighter swim budget." }
    } else {
        note =
            if fed == 4 { "NOTICE: WIN! All four beds are fed." }
            else if fed > m.fed { "NOTICE: Bed ${fed.to_str()} fed! ${beds_left.to_str()} to go; the next bed is marked :." }
            else if phase == "lost" { "NOTICE: Out of swims with ${fed.to_str()} of 4 beds fed." }
            else if mark == "c" { "NOTICE: Surged: ${in_count.to_str()} of 48 fish in the bed; need 24." }
            else { "NOTICE: Swam: ${in_count.to_str()} of 48 fish in the bed; need 24." }
        { ..m, sim, moves, fed, phase, note, path: "${m.path}${mark}" }
    }
}

swim : Model -> Model
swim = |m| swim_with(m, ticks_per_swim, 1, 1, "x")

surge : Model -> Model
surge = |m| swim_with(m, 2 * ticks_per_swim, 2, 2, "c")

steer : Model, Str -> Model
steer = |m, key| {
    room = if key == "w" { m.row > 0 } else if key == "s" { m.row < grid_rows - 1 } else if key == "a" { m.col > 0 } else { m.col < grid_columns - 1 }
    if !room {
        { ..m, note: "ERROR: Lure is at the edge; it cannot move further that way." }
    } else {
        col = if key == "a" { m.col - 1 } else if key == "d" { m.col + 1 } else { m.col }
        row = if key == "w" { m.row - 1 } else if key == "s" { m.row + 1 } else { m.row }
        { ..m, col, row, note: "NOTICE: Lure at column ${col.to_str()}, row ${row.to_str()}.", path: "${m.path}${key}" }
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Button labels, word aliases and single keys, in any capitalization,
## normalize to one canonical tape letter (or "reset") before anything is
## recorded, so the text box, the terminal and the button deck all drive
## the same commands and snapshots never store a word. Anything else is
## "" and gets feedback instead of being silently ignored or decomposed
## into per-letter keys.
normalize : Str -> Str
normalize = |raw|
    if raw == "w" or raw == "W" or raw == "up" or raw == "Up" or raw == "UP" or raw == "north" or raw == "North" or raw == "NORTH" { "w" }
    else if raw == "a" or raw == "A" or raw == "left" or raw == "Left" or raw == "LEFT" or raw == "west" or raw == "West" or raw == "WEST" { "a" }
    else if raw == "s" or raw == "S" or raw == "down" or raw == "Down" or raw == "DOWN" or raw == "south" or raw == "South" or raw == "SOUTH" { "s" }
    else if raw == "d" or raw == "D" or raw == "right" or raw == "Right" or raw == "RIGHT" or raw == "east" or raw == "East" or raw == "EAST" { "d" }
    else if raw == "x" or raw == "X" or raw == "swim" or raw == "Swim" or raw == "SWIM" { "x" }
    else if raw == "c" or raw == "C" or raw == "surge" or raw == "Surge" or raw == "SURGE" { "c" }
    else if raw == "h" or raw == "H" or raw == "hint" or raw == "Hint" or raw == "HINT" or raw == "help" or raw == "Help" or raw == "HELP" { "h" }
    else if raw == "v" or raw == "V" or raw == "level" or raw == "Level" or raw == "LEVEL" or raw == "difficulty" or raw == "Difficulty" or raw == "DIFFICULTY" { "v" }
    else if raw == "r" or raw == "R" or raw == "retry" or raw == "Retry" or raw == "RETRY" or raw == "rematch" or raw == "Rematch" or raw == "REMATCH" or raw == "again" or raw == "Again" or raw == "AGAIN" or raw == "restart" or raw == "Restart" or raw == "RESTART" { "r" }
    else if raw == "n" or raw == "N" or raw == "next" or raw == "Next" or raw == "NEXT" { "n" }
    else if raw == "reset" or raw == "Reset" or raw == "RESET" { "reset" }
    else if raw == "e" or raw == "E" or raw == "endless" or raw == "Endless" or raw == "ENDLESS" { "e" }
    else { "" }

## A hint names the next bed's centre square. It is not free: at most
## three per run, and each costs swims, rising with every bed fed, so
## hinting late in a tight run can lose it. Recorded as "h" (additive;
## legacy tapes never contain it) so restore replays it exactly.
use_hint : Model -> Model
use_hint = |m|
    if m.hints >= 3 {
        { ..m, note: "ERROR: No hints left (3 per run). Follow the : bed and keep the lure on it while you Swim." }
    } else {
        target = current_bed(m)
        target_col = target.x.to_u64_wrap() / 50
        target_row = target.y.to_u64_wrap() / 100
        in_count = in_bed(m.sim, target)
        cost = 1 + m.fed
        moves = m.moves + cost
        hints_left = 2 - m.hints
        phase = if moves >= budget(m.difficulty) { "lost" } else { "in_progress" }
        advice = if in_count >= 18 { "Swim now to top the bed up; Surge risks overshooting past it." } else if in_count >= 8 { "Keep the lure on the bed and Swim; the school is gathering." } else { "Park the lure on the bed centre, then Surge to drag the scattered school in." }
        note = "NOTICE: Hint: next bed centre is column ${target_col.to_str()}, row ${target_row.to_str()}; lure is column ${m.col.to_str()}, row ${m.row.to_str()}. Move the lure there, then Swim until 24 fish are in the bed (now ${in_count.to_str()}). ${advice} Cost ${cost.to_str()} swim(s); ${hints_left.to_str()} hint(s) left."
        { ..m, hints: m.hints + 1, moves, phase, note, path: "${m.path}h" }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = normalize(raw)
    if key == "reset" { begin(m.seed, m.difficulty) }
    else if key == "e" {
        if m.phase == "won" {
            earned = points(m)
            next_w = m.wave + 1
            fresh = begin(m.seed + m.wave, m.difficulty)
            capped({ ..fresh, seed: m.seed, difficulty: m.difficulty, wave: next_w, banked: earned, endless: Bool.True, path: "${m.path}e", note: "NOTICE: Endless wave ${next_w.to_str()} - score ${earned.to_str()} banked." })
        } else if m.phase == "in_progress" {
            capped({ ..m, endless: !m.endless, path: "${m.path}e", note: if !m.endless { "NOTICE: Endless mode ON: feeding all 4 beds launches the next tighter reef." } else { "NOTICE: Endless mode OFF." } })
        } else {
            { ..m, note: "ERROR: Run over. Retry the same reef, Next for a new reef, Level to change difficulty, or Reset." }
        }
    }
    else if m.phase != "in_progress" {
        if key == "r" { begin(m.seed, m.difficulty) }
        else if key == "n" { begin(m.seed + 1, m.difficulty) }
        else if key == "v" { begin(m.seed, 1 + m.difficulty % 3) }
        else { { ..m, note: "ERROR: Run over. Retry the same reef, Next for a new reef, Level to change difficulty, or Reset." } }
    }
    else if key == "v" {
        if m.path == "" { begin(m.seed, 1 + m.difficulty % 3) }
        else { { ..m, note: "ERROR: Level is locked once play starts. Reset restarts this reef; Level works before play and after a win or loss." } }
    }
    else if key == "r" { { ..m, note: "ERROR: Retry is for after a win or loss. Reset restarts this reef now, keeping seed and difficulty." } }
    else if key == "n" { { ..m, note: "ERROR: Next reef unlocks after a win or loss. Feed the : bed first." } }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(steer(m, key)) }
    else if key == "x" { capped(swim(m)) }
    else if key == "c" { capped(surge(m)) }
    else if key == "h" { capped(use_hint(m)) }
    else { { ..m, note: "ERROR: Unknown command. Use only the Buttons row below for this state; WASD/Up/Down/Left/Right, Swim, Surge and Hint work while playing." } }
}

wants : Model -> Str
wants = |_m| "{}"

## Later beds are worth more (100, 150, 200, 250), so pushing a run
## deeper always beats stopping early; a win adds 10 per swim left.
## Nothing repeatable scores, so the total cannot be farmed.
bed_points : U64 -> U64
bed_points = |fed|
    if fed == 0 { 0 } else if fed == 1 { 100 } else if fed == 2 { 250 } else if fed == 3 { 450 } else { 700 }

points : Model -> U64
points = |m| {
    limit = wave_budget(m)
    spare = if m.phase == "won" and m.moves < limit { 10 * (limit - m.moves) } else { 0 }
    m.banked + bed_points(m.fed) + spare
}

## S-F grade, awarded only when the run ends (no mid-run grade to farm
## by resetting): a win grades on the share of the swim budget spared,
## a loss on beds fed. Points never carry between runs, so Retry/Next/
## Reset cannot accumulate score.
grade : Model -> Str
grade = |m|
    if m.phase == "won" {
        spare = if m.moves < budget(m.difficulty) { budget(m.difficulty) - m.moves } else { 0 }
        if spare * 4 >= budget(m.difficulty) { "S" }
        else if spare * 8 >= budget(m.difficulty) { "A" }
        else if spare > 0 { "B" }
        else { "C" }
    } else if m.phase == "lost" {
        if m.fed >= 3 { "C" } else if m.fed == 2 { "D" } else if m.fed == 1 { "E" } else { "F" }
    } else { "-" }

## ---- view ----------------------------------------------------------------------

near_center : U64, U64, I64, I64, I64 -> Bool
near_center = |col, row, x, y, radius| {
    dx = (col * 50 + 25).to_i64_wrap() - x
    dy = (row * 100 + 50).to_i64_wrap() - y
    dx * dx + dy * dy <= radius * radius
}

fed_bed : Model, U64, U64 -> Bool
fed_bed = |m, col, row| List.any(List.take_first(m.order, m.fed), |b| {
    bed = List.get(beds, b) ?? { x: 0, y: 0 }
    near_center(col, row, bed.x, bed.y, bed_radius)
})

## + is the lure, a digit the fish in a square (* for ten or more), : the bed
## to fill, = a fed bed and # the reef.
square : Model, U64, U64 -> Str
square = |m, col, row| {
    fish = List.count_if(m.sim.agents, |a| a.x.to_u64_wrap() / 50 == col and a.y.to_u64_wrap() / 100 == row)
    bed = current_bed(m)
    reef = m.sim.reef
    if col == m.col and row == m.row { "+" }
    else if fish >= 10 { "*" }
    else if fish > 0 { fish.to_str() }
    else if m.phase == "in_progress" and near_center(col, row, bed.x, bed.y, bed_radius) { ":" }
    else if near_center(col, row, reef.x, reef.y, reef.radius) and reef.radius > 25 { "#" }
    else if fed_bed(m, col, row) { "=" }
    else { "." }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(grid_rows), |row| Str.join_with(List.map(RocList.indices(grid_columns), |col| square(m, col, row)), "")), "\n")

notice : Model -> Str
notice = |m|
    if m.phase == "won" { "WIN! All four beds are fed. Retry the same reef, Next for a new one, or Level up." }
    else if m.phase == "lost" { "Out of swims with ${m.fed.to_str()} of 4 beds fed. Retry the same reef, Next for a new one, or Level down." }
    else if m.note != "" { m.note }
    else if m.fed > 0 { "Bed ${m.fed.to_str()} fed. Lure the school to the next bed." }
    else { "Move the lure onto the bed (:), then Swim until half the school is inside it." }

view : Model -> Str
view = |m| {
    count = if m.phase == "in_progress" { in_bed(m.sim, current_bed(m)) } else { 0 }
    left = if m.moves >= budget(m.difficulty) { 0 } else { budget(m.difficulty) - m.moves }
    beds_left = 4 - m.fed
    status = "Swim ${m.moves.to_str()} of ${budget(m.difficulty).to_str()}  Beds fed ${m.fed.to_str()} of 4  In bed ${count.to_str()} of 48  Reef ${m.sim.reef.radius.to_str()}  Left ${left.to_str()}"
    danger =
        if m.phase == "in_progress" and left <= 5 { "\nDANGER: CRITICAL - only ${left.to_str()} swim(s) left with ${beds_left.to_str()} bed(s) to feed! Surge only if it can finish a bed." }
        else if m.phase == "in_progress" and left <= 10 { "\nDANGER: only ${left.to_str()} swim(s) left with ${beds_left.to_str()} bed(s) to feed!" }
        else { "" }
    controls = if m.phase != "in_progress" { "Retry same reef  Next new reef  Level change difficulty  Reset" }
    else if m.path == "" { "WASD/Up/Down/Left/Right lure  X/Swim  C/Surge (2 swims)  H/Hint  V/Level" }
    else { "WASD lure  X/Swim  C/Surge (2 swims, double pull)  H/Hint" }
    buttons =
        if m.phase != "in_progress" { "Buttons: [Retry] [Next] [Level] [Reset]" }
        else if m.path == "" { "Buttons: [Up] [Down] [Left] [Right] [Swim] [Surge] [Hint] [Level] [Reset]" }
        else { "Buttons: [Up] [Down] [Left] [Right] [Swim] [Surge] [Hint] [Reset]" }
    "REEF RUSH  ${level_name(m)}  ${points(m).to_str()} pts  Grade ${grade(m)}\nGOAL: Feed all 4 kelp beds (24+ of 48 fish inside the : bed) before your swims run out. Later beds score more and hints cost more; a win grades S-F on swims spared.\n${board(m)}\n${status}\n${notice(m)}${danger}\n${controls}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level_name(m)
    ar_pts = points(m).to_str()
    ar_elig_json = if m.hints == 0 { "true" } else { "false" }
    ar_summary = "Reef Rush ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"reef-rush\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.moves.to_str()},\"ticks\":${m.sim.tick.to_str()},\"hints\":${m.hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"beds\":${m.fed.to_str()},\"swims\":${m.moves.to_str()},\"ticks\":${m.sim.tick.to_str()},\"hash\":${state_hash(m.sim).to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

step_key : Model, Str -> Model
step_key = |m, key| update(m, 1, key)

# The header holds the seed and the level; the tape holds every accepted
# input as one canonical letter (legacy w/a/s/d/x/c unchanged, h for hint
# is additive), so restore re-swims the school from the seed. Transient
# feedback notes for rejected input are not recorded.
snapshot : Model -> Str
snapshot = |m| Tape.write("RR1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "RR1", { seeds: seed_count, levels: 3, budget: max_path }, begin, step_key, snapshot) ?? new_game(0)

## ---- playable-layer tests ------------------------------------------------------

## Seed 0 on Normal: hold the lure on each bed in turn.
route_zero : Str
route_zero = "ddddddsssxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxxxdddddddddddddwwwwwwwxxxxxxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxx"

expect {
    out = play(new_game(0), route_zero)
    out.phase == "won" and out.fed == 4 and out.moves == 48 and points(out) == 780 and out.sim.tick == 480 and out.sim.reef.radius == 1 and restore(snapshot(out)) == out
}
expect bed_order(0) == [2, 3, 1, 0] and bed_order(5) == [1, 3, 0, 2] and new_game(95) == new_game(5)
expect List.take_first(new_game(0).sim.agents, 2) == [{ id: 0, x: 761, y: 505, vx: 0, vy: 0 }, { id: 1, x: 445, y: 733, vx: 0, vy: 0 }]
expect step(new_game(0).sim) != swim_tick(new_game(0).sim, 525, 550, 1) and swim_tick(new_game(0).sim, 525, 550, 1).tick == 1
expect {
    surged = play(new_game(0), "dc")
    surged.moves == 2 and surged.sim.tick == 20 and restore(snapshot(surged)) == surged
}
expect play(new_game(0), "aaaaaaaaaaaaaaaaaaaaaaa").col == 0 and play(new_game(0), "wwwwwwww").row == 0 and play(new_game(0), "aaaaaaaaaaaaaaaaaaaaaaa").path == "aaaaaaaaaa"
expect {
    harder = play(new_game(0), "v")
    harder.difficulty == 3 and budget(3) == 44 and play(harder, "xv").difficulty == 3 and play(new_game(0), "vvv") == new_game(0)
}
expect {
    won = play(new_game(0), route_zero)
    after = update(won, 1, "Swim")
    update(won, 1, "reset") == new_game(0) and
        after.phase == "won" and after.moves == won.moves and after.path == won.path and
        Str.contains(after.note, "Run over")
}
expect restore(snapshot(play(new_game(5), "vdx"))) == play(new_game(5), "vdx") and restore("${snapshot(play(new_game(0), "x"))}q") == new_game(0)
expect restore("RR1104") == new_game(0) and restore("RR1002") == new_game(0) and restore("RR1") == new_game(0) and restore("bad") == new_game(0)
expect Str.contains(records(play(new_game(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(new_game(0)), "Swim 0 of 56  Beds fed 0 of 4  In bed ")

expect {
    initial = begin(5, 3)
    lost = List.fold(RocList.indices(44), initial, |m, _i| update(m, 1, "x"))
    retry = update(lost, 1, "r")
    mid = update(initial, 1, "x")
    mid_retry = update(mid, 1, "Retry")
    lost.phase == "lost" and lost.moves == 44 and
        Str.contains(view(lost), "Retry same reef") and
        retry == initial and
        snapshot(retry) == "RR1153" and
        restore(snapshot(retry)) == initial and
        mid_retry.moves == mid.moves and mid_retry.path == mid.path and
        Str.contains(mid_retry.note, "Retry is for after") and
        update(lost, 1, "Reset") == initial and
        update(lost, 1, "Next") == begin(6, 3) and
        update(lost, 1, "Level") == begin(5, 1)
}
expect {
    won = play(new_game(0), route_zero)
    won.phase == "won" and
        update(restore(snapshot(won)), 1, "Retry") == new_game(0) and
        update(won, 1, "Next") == begin(1, 2) and
        update(won, 1, "Level") == begin(0, 3) and
        restore("RR1153r") == new_game(0)
}

## ---- arcade-quarter coverage ---------------------------------------------------

repeat_word : Model, Str, U64 -> Model
repeat_word = |m, word, times| List.fold(RocList.indices(times), m, |acc, _i| update(acc, 1, word))

## Win to completion driving only button labels / word aliases: the tape
## must come out identical to the canonical letter route.
expect {
    s1 = repeat_word(new_game(0), "Right", 6)
    s2 = repeat_word(s1, "Down", 3)
    s3 = repeat_word(s2, "Swim", 13)
    s4 = repeat_word(s3, "Left", 13)
    s5 = repeat_word(s4, "SWIM", 9)
    s6 = repeat_word(s5, "east", 13)
    s7 = repeat_word(s6, "Up", 7)
    s8 = repeat_word(s7, "swim", 18)
    s9 = repeat_word(s8, "LEFT", 13)
    s10 = repeat_word(s9, "X", 8)
    s10.phase == "won" and s10.fed == 4 and s10.moves == 48 and
        points(s10) == 780 and s10.path == route_zero and
        s10 == play(new_game(0), route_zero) and
        restore(snapshot(s10)) == s10 and
        Str.contains(view(s10), "WIN!")
}

## Lose to completion on words, then every ending button works.
expect {
    word_lost = repeat_word(begin(5, 3), "SWIM", 44)
    word_lost.phase == "lost" and word_lost.moves == 44 and
        Str.contains(view(word_lost), "Out of swims") and
        update(word_lost, 1, "Retry") == begin(5, 3) and
        update(word_lost, 1, "Next") == begin(6, 3) and
        update(word_lost, 1, "Reset") == begin(5, 3)
}

## Every declared button label works verbatim, and capitalization of
## keys and words does not matter.
expect {
    steered = update(update(update(update(new_game(0), 1, "Up"), 1, "Down"), 1, "Left"), 1, "Right")
    swam = update(update(update(update(new_game(0), 1, "Swim"), 1, "SWIM"), 1, "swim"), 1, "X")
    surged = update(new_game(0), 1, "Surge")
    steered == play(new_game(0), "wsad") and
        swam == play(new_game(0), "xxxx") and
        surged == play(new_game(0), "c") and
        update(new_game(0), 1, "W") == update(new_game(0), 1, "w") and
        update(new_game(0), 1, "Hint").hints == 1 and
        update(new_game(0), 1, "Level").difficulty == 3
}

## Invalid input and wall bumps give feedback, change no game state, and
## never reach the tape; a word with punctuation does not decompose.
expect {
    start = play(new_game(0), "dx")
    invalid = update(start, 1, "bogus")
    punctuated = update(start, 1, "Swim!")
    walled = play(new_game(0), "aaaaaaaaaaaaaaaaaaaaaaa")
    invalid.moves == start.moves and invalid.path == start.path and
        invalid.phase == start.phase and Str.contains(invalid.note, "Unknown command") and
        snapshot(invalid) == snapshot(start) and
        punctuated.path == start.path and Str.contains(punctuated.note, "Unknown command") and
        walled.col == 0 and walled.path == "aaaaaaaaaa" and
        Str.contains(walled.note, "edge")
}

## Hints cost swims, are capped at three, replay from the snapshot, and
## a hint on the last swim can lose the run.
expect {
    hinted = update(new_game(0), 1, "Hint")
    hinted3 = repeat_word(new_game(0), "hint", 3)
    hinted4 = update(hinted3, 1, "HINT")
    almost = repeat_word(begin(5, 3), "x", 43)
    hint_lost = update(almost, 1, "Hint")
    hinted.hints == 1 and hinted.moves == 1 and hinted.path == "h" and
        Str.contains(hinted.note, "Hint: next bed centre") and
        restore(snapshot(hinted)) == hinted and
        hinted3.hints == 3 and hinted3.moves == 3 and
        hinted4.hints == 3 and hinted4.moves == 3 and
        Str.contains(hinted4.note, "No hints left") and
        almost.phase == "in_progress" and hint_lost.phase == "lost"
}

## Reset preserves seed and difficulty mid-run; Level/Next mid-run are
## explained, not silent.
expect {
    mid = play(begin(5, 3), "dx")
    locked = update(mid, 1, "Level")
    early_next = update(mid, 1, "Next")
    update(mid, 1, "Reset") == begin(5, 3) and
        locked.difficulty == 3 and locked.path == mid.path and
        Str.contains(locked.note, "Level is locked") and
        early_next.path == mid.path and Str.contains(early_next.note, "Next reef unlocks")
}

## The view declares the goal and the button row, and warns near the end.
expect {
    near_end = repeat_word(begin(5, 3), "x", 40)
    Str.contains(view(new_game(0)), "GOAL: Feed all 4 kelp beds") and
        Str.contains(view(new_game(0)), "Buttons: [Up] [Down] [Left] [Right] [Swim] [Surge] [Hint] [Level] [Reset]") and
        Str.contains(view(near_end), "DANGER: CRITICAL - only 4 swim(s) left")
}

## Grade is end-only S-F; score never carries across Retry/Next/Reset,
## so restarting cannot farm points or a grade.
expect {
    won = play(new_game(0), route_zero)
    lost0 = repeat_word(begin(5, 3), "x", 44)
    grade(new_game(0)) == "-" and grade(won) == "A" and
        Str.contains(view(won), "Grade A") and
        grade({ ..lost0, fed: 0 }) == "F" and grade({ ..lost0, fed: 1 }) == "E" and
        grade({ ..lost0, fed: 2 }) == "D" and grade({ ..lost0, fed: 3 }) == "C" and
        points(update(won, 1, "Retry")) == 0 and
        points(update(won, 1, "Next")) == 0 and
        grade(update(won, 1, "Reset")) == "-"
}

## Buttons row is state-aware and verbatim: no dead Retry/Next while
## playing, no Level once play starts, no Swim/Surge/Hint after the end.
expect {
    mid = play(new_game(0), "dx")
    won = play(new_game(0), route_zero)
    Str.contains(view(mid), "Buttons: [Up] [Down] [Left] [Right] [Swim] [Surge] [Hint] [Reset]") and
        !Str.contains(view(mid), "[Retry]") and !Str.contains(view(mid), "[Level]") and
        Str.contains(view(won), "Buttons: [Retry] [Next] [Level] [Reset]") and
        !Str.contains(view(won), "[Swim]") and !Str.contains(view(won), "[Hint]")
}

## Refusals are ERROR-prefixed and change no game state (moves, path,
## phase, snapshot identical); successes are NOTICE-prefixed.
expect {
    start = play(new_game(0), "dx")
    bad = update(start, 1, "bogus")
    early = update(start, 1, "Next")
    good = update(start, 1, "Swim")
    Str.starts_with(bad.note, "ERROR:") and bad.moves == start.moves and
        bad.path == start.path and bad.phase == start.phase and
        snapshot(bad) == snapshot(start) and
        Str.starts_with(early.note, "ERROR:") and snapshot(early) == snapshot(start) and
        Str.starts_with(good.note, "NOTICE:")
}

## Danger escalates to CRITICAL in the last five swims, and the hint
## gives visible-state advice (not a hidden answer) at its swim cost.
expect {
    critical = repeat_word(begin(5, 3), "x", 40)
    hinted = update(new_game(0), 1, "Hint")
    Str.contains(view(critical), "DANGER: CRITICAL") and
        Str.contains(hinted.note, "NOTICE: Hint:") and
        hinted.moves == 1 and restore(snapshot(hinted)) == hinted
}

## A Surge that feeds the last bed past the budget still wins, but the
## spare-swim bonus/grade clamp at zero instead of underflowing.
expect {
    won = play(new_game(0), route_zero)
    over = { ..won, moves: 99 }
    points(over) == 700 and grade(over) == "C"
}

## Endless mode auto-advances past 4 fed beds without stopping on "won", banking score and tightening swim budget.
expect {
    e0 = update(new_game(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.wave == 2
        and points(e2) == 780
        and wave_budget(e2) < wave_budget(new_game(0))
        and restore(snapshot(e2)) == e2
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = new_game(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(new_game(0))
    ar_won_rec = records(play(new_game(0), route_zero))
    ar_hint_rec = records(play(new_game(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"reef-rush\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
