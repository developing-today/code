## Pure Snake: the caller supplies each tick and optionally one steering request.
## The seeded food sequence is independent of wall time, frame rate and host RNG.
Snake := {}.{
    Position := { x : I64, y : I64 }.{}
    Direction := [North, East, South, West].{}
    Turn := [Keep, Steer(Direction)].{}
    Status := [Running, Wall, SelfCollision, Won].{}
    Food := [At(Position), None].{}
    Failure := [BoardOutOfRange, InvalidSeed, Finished].{}
    ReplayFailure := [InvalidStart(Failure), RejectedTick(U64)].{}
    State := {
        width : I64, height : I64, body : List(Position), facing : Direction,
        food : Food, rng : U64, ticks : U64, status : Status,
    }.{}
    Tick := { state : State, ate : Bool }.{}

    ## Width and height are each 4..32; seed is 1..2147483646.
    start : I64, I64, U64 -> Try(State, Failure)
    start = |width, height, seed| {
        if width < 4 or width > 32 or height < 4 or height > 32 {
            Err(Failure.BoardOutOfRange)
        } else if seed == 0 or seed >= 2147483647 {
            Err(Failure.InvalidSeed)
        } else {
            body = [{ x: 2, y: 1 }, { x: 1, y: 1 }, { x: 0, y: 1 }]
            spawned = spawn(width, height, body, seed)
            Ok({ width, height, body, facing: Direction.East, food: spawned.food, rng: spawned.rng, ticks: 0, status: Status.Running })
        }
    }

    ## Call with states from start, step or replay. Terminal ticks do not advance.
    step : State, Turn -> Try(Tick, Failure)
    step = |state, turn| match state.status {
        Status.Running => move_snake(state, turn)
        _ => Err(Failure.Finished)
    }

    replay : I64, I64, U64, List(Turn) -> Try(State, ReplayFailure)
    replay = |width, height, seed, turns| match start(width, height, seed) {
        Err(reason) => Err(ReplayFailure.InvalidStart(reason))
        Ok(state) => replay_at(state, turns, 0)
    }
}

same : Snake.Position, Snake.Position -> Bool
same = |a, b| a.x == b.x and a.y == b.y

hits : List(Snake.Position), Snake.Position -> Bool
hits = |body, target| List.any(body, |part| same(part, target))

inside : I64, I64, Snake.Position -> Bool
inside = |width, height, pos| pos.x >= 0 and pos.x < width and pos.y >= 0 and pos.y < height

heading : Snake.Direction -> I64
heading = |facing| match facing {
    Snake.Direction.North => 0
    Snake.Direction.East => 1
    Snake.Direction.South => 2
    Snake.Direction.West => 3
}

select_facing : Snake.Direction, Snake.Turn -> Snake.Direction
select_facing = |facing, turn| match turn {
    Snake.Turn.Keep => facing
    Snake.Turn.Steer(wanted) =>
        if (heading(facing) + 2) % 4 == heading(wanted) { facing } else { wanted }
}

one_cell : Snake.Position, Snake.Direction -> Snake.Position
one_cell = |pos, facing| match facing {
    Snake.Direction.North => { ..pos, y: pos.y - 1 }
    Snake.Direction.East => { ..pos, x: pos.x + 1 }
    Snake.Direction.South => { ..pos, y: pos.y + 1 }
    Snake.Direction.West => { ..pos, x: pos.x - 1 }
}

spawn : I64, I64, List(Snake.Position), U64 -> { rng : U64, food : Snake.Food }
spawn = |width, height, body, previous| {
    next_rng = (previous * 16807) % 2147483647
    total = width * height
    index = next_rng.to_u32_wrap().to_i64() % total
    { rng: next_rng, food: find_free(width, total, body, index, total) }
}

## Scan at most one bounded revolution, even when the board is full.
find_free : I64, I64, List(Snake.Position), I64, I64 -> Snake.Food
find_free = |width, total, body, index, remaining| {
    if remaining == 0 { Snake.Food.None }
    else {
        candidate = { x: index % width, y: index / width }
        if hits(body, candidate) { find_free(width, total, body, (index + 1) % total, remaining - 1) }
        else { Snake.Food.At(candidate) }
    }
}

with_head : List(Snake.Position), U64, List(Snake.Position) -> List(Snake.Position)
with_head = |rest, cursor, acc| match List.get(rest, cursor) {
    Err(_) => acc
    Ok(part) => with_head(rest, cursor + 1, List.append(acc, part))
}

move_snake : Snake.State, Snake.Turn -> Try(Snake.Tick, Snake.Failure)
move_snake = |state, turn| match List.first(state.body) {
    Err(_) => Err(Snake.Failure.Finished)
    Ok(head) => {
        facing = select_facing(state.facing, turn)
        candidate = one_cell(head, facing)
        ticks = state.ticks + 1
        if !inside(state.width, state.height, candidate) {
            Ok({ state: { ..state, facing, ticks, status: Snake.Status.Wall }, ate: Bool.False })
        } else {
            eating = match state.food {
                Snake.Food.At(point) => same(candidate, point)
                Snake.Food.None => Bool.False
            }
            # A non-eating tick vacates its old tail before the collision test.
            retained = if eating { state.body } else { List.take_first(state.body, List.len(state.body) - 1) }
            if hits(retained, candidate) {
                Ok({ state: { ..state, facing, ticks, status: Snake.Status.SelfCollision }, ate: Bool.False })
            } else {
                body = with_head(retained, 0, [candidate])
                if eating {
                    spawned = spawn(state.width, state.height, body, state.rng)
                    status = match spawned.food {
                        Snake.Food.None => Snake.Status.Won
                        Snake.Food.At(_) => Snake.Status.Running
                    }
                    Ok({ state: { ..state, body, facing, ticks, status, food: spawned.food, rng: spawned.rng }, ate: Bool.True })
                } else {
                    Ok({ state: { ..state, body, facing, ticks }, ate: Bool.False })
                }
            }
        }
    }
}

replay_at : Snake.State, List(Snake.Turn), U64 -> Try(Snake.State, Snake.ReplayFailure)
replay_at = |state, turns, cursor| match List.get(turns, cursor) {
    Err(_) => Ok(state)
    Ok(turn) => match Snake.step(state, turn) {
        Err(_) => Err(Snake.ReplayFailure.RejectedTick(cursor + 1))
        Ok(tick) => replay_at(tick.state, turns, cursor + 1)
    }
}

expect match Snake.start(4, 4, 1) {
    Err(_) => Bool.False
    Ok(state) => match state.food {
        Snake.Food.At(point) => state.rng == 16807 and same(point, { x: 3, y: 1 }) and !hits(state.body, point)
        _ => Bool.False
    }
}

expect match Snake.start(3, 4, 1) {
    Err(Snake.Failure.BoardOutOfRange) => Bool.True
    _ => Bool.False
}

expect match Snake.start(4, 4, 2147483647) {
    Err(Snake.Failure.InvalidSeed) => Bool.True
    _ => Bool.False
}

expect match Snake.start(4, 4, 1) {
    Err(_) => Bool.False
    Ok(state) => match Snake.step(state, Snake.Turn.Steer(Snake.Direction.West)) {
        Err(_) => Bool.False
        Ok(tick) => match tick.state.food {
            Snake.Food.At(point) => tick.ate and List.len(tick.state.body) == 4 and same(point, { x: 1, y: 0 }) and !hits(tick.state.body, point)
            _ => Bool.False
        }
    }
}

expect match Snake.replay(4, 4, 1, [Snake.Turn.Keep, Snake.Turn.Keep]) {
    Err(_) => Bool.False
    Ok(state) => match state.status {
        Snake.Status.Wall => state.ticks == 2 and List.len(state.body) == 4
        _ => Bool.False
    }
}

expect match Snake.replay(4, 4, 1, [Snake.Turn.Keep, Snake.Turn.Keep, Snake.Turn.Keep]) {
    Err(Snake.ReplayFailure.RejectedTick(ordinal)) => ordinal == 3
    _ => Bool.False
}

tail_fixture : Snake.State
tail_fixture = {
    width: 4, height: 4, facing: Snake.Direction.North, food: Snake.Food.At({ x: 3, y: 3 }),
    body: [{ x: 1, y: 1 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 2, y: 1 }],
    rng: 16807, ticks: 4, status: Snake.Status.Running,
}

expect match Snake.step(tail_fixture, Snake.Turn.Steer(Snake.Direction.East)) {
    Err(_) => Bool.False
    Ok(tick) => match tick.state.status {
        Snake.Status.Running => !tick.ate and List.len(tick.state.body) == 4 and tick.state.rng == 16807
        _ => Bool.False
    }
}

expect match Snake.step(
    { ..tail_fixture, body: List.append(tail_fixture.body, { x: 2, y: 0 }) },
    Snake.Turn.Steer(Snake.Direction.East),
) {
    Err(_) => Bool.False
    Ok(tick) => match tick.state.status {
        Snake.Status.SelfCollision => !tick.ate and List.len(tick.state.body) == 5
        _ => Bool.False
    }
}

# One empty cell remains east of the head in this valid adjacent trail.
winning_fixture : Snake.State
winning_fixture = {
    width: 4, height: 4, facing: Snake.Direction.East, food: Snake.Food.At({ x: 3, y: 3 }),
    body: [
        { x: 2, y: 3 }, { x: 1, y: 3 }, { x: 0, y: 3 },
        { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 3, y: 2 },
        { x: 3, y: 1 }, { x: 2, y: 1 }, { x: 1, y: 1 }, { x: 0, y: 1 },
        { x: 0, y: 0 }, { x: 1, y: 0 }, { x: 2, y: 0 }, { x: 3, y: 0 },
    ],
    rng: 16807, ticks: 14, status: Snake.Status.Running,
}

expect match Snake.step(winning_fixture, Snake.Turn.Keep) {
    Err(_) => Bool.False
    Ok(tick) => match tick.state.status {
        Snake.Status.Won => match tick.state.food {
            Snake.Food.None => tick.ate and List.len(tick.state.body) == 16
            _ => Bool.False
        }
        _ => Bool.False
    }
}

# Seed 3 begins searching at occupied index 5, skips index 6, then uses 7.
expect match Snake.start(4, 4, 3) {
    Err(_) => Bool.False
    Ok(state) => match state.food {
        Snake.Food.At(point) => state.rng == 50421 and same(point, { x: 3, y: 1 })
        _ => Bool.False
    }
}

boards_equal : List(Snake.Position), List(Snake.Position), U64 -> Bool
boards_equal = |a, b, cursor| match (List.get(a, cursor), List.get(b, cursor)) {
    (Err(_), Err(_)) => Bool.True
    (Ok(left), Ok(right)) => same(left, right) and boards_equal(a, b, cursor + 1)
    _ => Bool.False
}

food_equal : Snake.Food, Snake.Food -> Bool
food_equal = |a, b| match (a, b) {
    (Snake.Food.None, Snake.Food.None) => Bool.True
    (Snake.Food.At(left), Snake.Food.At(right)) => same(left, right)
    _ => Bool.False
}

status_code : Snake.Status -> U64
status_code = |status| match status {
    Snake.Status.Running => 0
    Snake.Status.Wall => 1
    Snake.Status.SelfCollision => 2
    Snake.Status.Won => 3
}

same_state : Snake.State, Snake.State -> Bool
same_state = |a, b| {
    a.width == b.width and a.height == b.height and a.rng == b.rng and a.ticks == b.ticks and
    heading(a.facing) == heading(b.facing) and status_code(a.status) == status_code(b.status) and
    boards_equal(a.body, b.body, 0) and food_equal(a.food, b.food)
}

history : List(Snake.Turn)
history = [Snake.Turn.Keep, Snake.Turn.Steer(Snake.Direction.South), Snake.Turn.Steer(Snake.Direction.West)]

expect match Snake.replay(4, 4, 1, history) {
    Err(_) => Bool.False
    Ok(played) => match Snake.replay(4, 4, 1, history) {
        Err(_) => Bool.False
        Ok(repeated) => match List.first(played.body) {
            Ok(head) => same_state(played, repeated) and same(head, { x: 2, y: 2 }) and played.ticks == 3
            _ => Bool.False
        }
    }
}
