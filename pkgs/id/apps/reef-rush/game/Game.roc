# Reef Rush scalar reference simulation. Coordinates and motion are integer,
# and `step` is manual: no host clock participates in state evolution.
#
# The playable layer below wraps the simulation: a lure steers a school of 48
# around the shrinking reef into four kelp beds, one after another. Each X
# swims ten simulation ticks, so play advances only on input.

Agent : { id : U64, x : I64, y : I64, vx : I64, vy : I64 }
Reef : { x : I64, y : I64, radius : I64 }
Sim : { seed : U64, tick : U64, reef : Reef, agents : List(Agent) }
Bed : { x : I64, y : I64 }
Model : {
    seed : U64, difficulty : U64, sim : Sim, order : List(U64), fed : U64,
    moves : U64, col : U64, row : U64, phase : Str, path : Str,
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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 72 } else if difficulty == 2 { 56 } else { 44 }

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

## A seeded order for the four beds.
bed_order : U64 -> List(U64)
bed_order = |s| {
    dealt = List.fold([4, 3, 2, 1], { rng: s + 1, left: [0, 1, 2, 3], picked: [] }, |acc, span| {
        pick = sample(acc.rng, span)
        chosen = List.get(acc.left, pick.index) ?? 0
        { rng: pick.rng, left: List.keep_if(acc.left, |b| b != chosen), picked: List.append(acc.picked, chosen) }
    })
    dealt.picked
}

begin : U64, U64 -> Model
begin = |seed, difficulty| {
    s = seed % seed_count
    { seed: s, difficulty, sim: init(s + 1, school_size), order: bed_order(s), fed: 0, moves: 0, col: 10, row: 5, phase: "in_progress", path: "" }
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
swim_tick : Sim, I64, I64 -> Sim
swim_tick = |sim, target_x, target_y| {
    next_agents = List.map(sim.agents, |agent| {
        (core_vx, core_vy) = steering(sim.reef, sim.agents, agent)
        vx = clamp(core_vx + clamp(target_x - agent.x, -1, 1), 0 - top_speed, top_speed)
        vy = clamp(core_vy + clamp(target_y - agent.y, -1, 1), 0 - top_speed, top_speed)
        { ..agent, vx, vy, x: wrap(agent.x + vx, arena_size), y: wrap(agent.y + vy, arena_size) }
    })
    next_radius = if sim.reef.radius > 1 { sim.reef.radius - 1 } else { 1 }
    { ..sim, tick: sim.tick + 1, reef: { ..sim.reef, radius: next_radius }, agents: next_agents }
}

swim : Model -> Model
swim = |m| {
    sim = List.fold(indices(ticks_per_swim), m.sim, |acc, _i| swim_tick(acc, lure_x(m), lure_y(m)))
    moves = m.moves + 1
    fed = if in_bed(sim, current_bed(m)) * 2 >= school_size { m.fed + 1 } else { m.fed }
    phase = if fed == 4 { "won" } else if moves >= budget(m.difficulty) { "lost" } else { "in_progress" }
    { ..m, sim, moves, fed, phase, path: "${m.path}x" }
}

steer : Model, Str -> Model
steer = |m, key| {
    room = if key == "w" { m.row > 0 } else if key == "s" { m.row < grid_rows - 1 } else if key == "a" { m.col > 0 } else { m.col < grid_columns - 1 }
    if !room {
        m
    } else {
        col = if key == "a" { m.col - 1 } else if key == "d" { m.col + 1 } else { m.col }
        row = if key == "w" { m.row - 1 } else if key == "s" { m.row + 1 } else { m.row }
        { ..m, col, row, path: "${m.path}${key}" }
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { new_game(m.seed) }
    else if m.phase != "in_progress" { if key == "r" { begin(m.seed, m.difficulty) } else { m } }
    else if key == "v" and m.path == "" { begin(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(steer(m, key)) }
    else if key == "x" { capped(swim(m)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

points : Model -> U64
points = |m| {
    spare = if m.phase == "won" { 10 * (budget(m.difficulty) - m.moves) } else { 0 }
    100 * m.fed + spare
}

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
board = |m| Str.join_with(List.map(indices(grid_rows), |row| Str.join_with(List.map(indices(grid_columns), |col| square(m, col, row)), "")), "\n")

notice : Model -> Str
notice = |m|
    if m.phase == "won" { "WIN! All four beds are fed." }
    else if m.phase == "lost" { "Out of swims with ${m.fed.to_str()} of 4 beds fed." }
    else if m.fed > 0 { "Bed ${m.fed.to_str()} fed. Lure the school to the next bed." }
    else { "Move the lure, then swim until half the school is in the bed (:)." }

view : Model -> Str
view = |m| {
    count = if m.phase == "in_progress" { in_bed(m.sim, current_bed(m)) } else { 0 }
    status = "Swim ${m.moves.to_str()} of ${budget(m.difficulty).to_str()}  Beds fed ${m.fed.to_str()} of 4  In bed ${count.to_str()} of 48  Reef ${m.sim.reef.radius.to_str()}"
    hint = if m.phase != "in_progress" { "R retry same level" }
    else if m.path == "" { "WASD lure  X swim  V level before play" }
    else { "WASD lure  X swim" }
    "REEF RUSH  ${level_name(m)}  ${points(m).to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    total = points(m).to_str()
    result = "{\"app_id\":\"reef-rush\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${total},\"outcome\":\"${m.phase}\",\"summary\":\"Reef Rush ${m.phase} on ${level_name(m)}, ${total} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${total},\"p1\":${total},\"beds\":${m.fed.to_str()},\"swims\":${m.moves.to_str()},\"ticks\":${m.sim.tick.to_str()},\"hash\":${state_hash(m.sim).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore re-swims the school from the seed.
snapshot : Model -> Str
snapshot = |m| "RR1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("RR1") {
        new_game(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            new_game(0)
        } else {
            replayed_game = play(begin(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replayed_game) == text { replayed_game } else { new_game(0) }
        }
    }
}

## ---- playable-layer tests ------------------------------------------------------

## Seed 0 on Normal: hold the lure on each bed in turn.
route_zero : Str
route_zero = "ddddddsssxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxxxdddddddddddddwwwwwwwxxxxxxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxx"

expect {
    out = play(new_game(0), route_zero)
    out.phase == "won" and out.fed == 4 and out.moves == 48 and points(out) == 480 and out.sim.tick == 480 and out.sim.reef.radius == 1 and restore(snapshot(out)) == out
}
expect bed_order(0) == [2, 3, 1, 0] and bed_order(5) == [1, 3, 0, 2] and new_game(95) == new_game(5)
expect List.take_first(new_game(0).sim.agents, 2) == [{ id: 0, x: 761, y: 505, vx: 0, vy: 0 }, { id: 1, x: 445, y: 733, vx: 0, vy: 0 }]
expect step(new_game(0).sim) != swim_tick(new_game(0).sim, 525, 550) and swim_tick(new_game(0).sim, 525, 550).tick == 1
expect play(new_game(0), "aaaaaaaaaaaaaaaaaaaaaaa").col == 0 and play(new_game(0), "wwwwwwww").row == 0 and play(new_game(0), "aaaaaaaaaaaaaaaaaaaaaaa").path == "aaaaaaaaaa"
expect {
    harder = play(new_game(0), "v")
    harder.difficulty == 3 and budget(3) == 44 and play(harder, "xv").difficulty == 3 and play(new_game(0), "vvv") == new_game(0)
}
expect update(play(new_game(0), route_zero), 1, "reset") == new_game(0) and update(play(new_game(0), route_zero), 1, "x") == play(new_game(0), route_zero)
expect restore(snapshot(play(new_game(5), "vdx"))) == play(new_game(5), "vdx") and restore("${snapshot(play(new_game(0), "x"))}q") == new_game(0)
expect restore("RR1104") == new_game(0) and restore("RR1002") == new_game(0) and restore("RR1") == new_game(0) and restore("bad") == new_game(0)
expect Str.contains(records(play(new_game(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(new_game(0)), "Swim 0 of 56  Beds fed 0 of 4  In bed ")

expect {
    initial = begin(5, 3)
    lost = List.fold(indices(44), initial, |m, _i| update(m, 1, "x"))
    retry = update(lost, 1, "r")
    lost.phase == "lost" and lost.moves == 44 and
        Str.contains(view(lost), "R retry same level") and
        retry == initial and
        snapshot(retry) == "RR1153" and
        restore(snapshot(retry)) == initial and
        update(update(initial, 1, "x"), 1, "r") == update(initial, 1, "x") and
        update(lost, 1, "reset") == new_game(5)
}
expect {
    won = play(new_game(0), route_zero)
    won.phase == "won" and
        update(restore(snapshot(won)), 1, "r") == new_game(0) and
        restore("RR1153r") == new_game(0)
}
