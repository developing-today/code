# Reef Rush scalar reference simulation. Coordinates and motion are integer,
# and `step` is manual: no host clock participates in state evolution.

Agent : { id : U64, x : I64, y : I64, vx : I64, vy : I64 }
Reef : { x : I64, y : I64, radius : I64 }
Model : { seed : U64, tick : U64, reef : Reef, agents : List(Agent) }

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        step : Model -> Model,
        replay : Model, U64 -> Model,
    }
    program = { init: |seed| init(seed, 256), step, replay }
}

neighbor_radius : I64
neighbor_radius = 120

arena_size : I64
arena_size = 1000

init : U64, U64 -> Model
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

step : Model -> Model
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

replay : Model, U64 -> Model
replay = |model, ticks|
    if ticks == 0 { model } else { replay(step(model), ticks - 1) }

# Deterministic non-cryptographic checksum for replay equality and profiling.
state_hash : Model -> U64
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
