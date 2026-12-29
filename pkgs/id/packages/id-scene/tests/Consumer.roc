import scene.Viewport
import scene.Camera
import scene.Grid
import scene.StepClock
import scene.Animation
import scene.SpringEase

Consumer := {}.{}

# Oracle: integer fit, half-open margins and inverse projection on an odd surface.
expect match Viewport.fit({ width: 4, height: 3 }, { width: 19, height: 13 }) {
    Err(_) => Bool.False
    Ok(view) => {
        outside = match Viewport.pick(view, { x: 17, y: 0 }) {
            Err(Outside) => Bool.True
            _ => Bool.False
        }
        inverse = match Viewport.project(view, { x: 3, y: 2 }) {
            Err(_) => Bool.False
            Ok(pixel) => match Viewport.pick(view, pixel) {
                Err(_) => Bool.False
                Ok(cell) => pixel.x == 13 and pixel.y == 8 and cell.x == 3 and cell.y == 2
            }
        }
        view.scale == 4 and outside and inverse
    }
}

expect match Viewport.fit({ width: 4, height: 3 }, { width: 3, height: 8 }) {
    Err(TooSmall) => Bool.True
    _ => Bool.False
}

# Oracle: [71, 101) hits tiles 4..6. Clipping an adjacent object yields nothing.
expect match Camera.tiles(Camera.follow(101, 30, 99), 16) {
    Ok(span) => span.start == 4 and span.end == 7
    _ => Bool.False
}

expect match Camera.clip(Camera.follow(12, 25, 3), { start: 12, end: 14 }) {
    Err(Invisible) => Bool.True
    _ => Bool.False
}

expect match Camera.tiles({ start: 3, end: 3 }, 16) {
    Ok(span) => span.start == span.end
    _ => Bool.False
}

board : Grid.Board
board = { columns: 17, rows: 9 }

# Oracle: exhaustive round trip for all dense indices on a rectangular board.
round_trip : U64 -> Bool
round_trip = |offset| {
    if offset == 153 {
        match Grid.at(board, offset) {
            Err(Outside) => Bool.True
            _ => Bool.False
        }
    } else {
        match Grid.at(board, offset) {
            Err(_) => Bool.False
            Ok(cell) => match Grid.index(board, cell) {
                Err(_) => Bool.False
                Ok(value) => value == offset and round_trip(offset + 1)
            }
        }
    }
}

expect Grid.cell_count({ columns: 7, rows: 5 }, 35) == Ok(35) and
    Grid.cell_count({ columns: 7, rows: 5 }, 34) == Err(OverCellBudget) and
    Grid.cell_count({ columns: 7, rows: 5 }, 0) == Err(OverCellBudget)

expect Grid.cell_count({ columns: 0, rows: 5 }, 35) == Err(Empty) and
    Grid.cell_count({ columns: 7, rows: 0 }, 35) == Err(Empty)

expect Grid.cell_count({ columns: 18446744073709551615, rows: 1 }, 18446744073709551615) ==
    Ok(18446744073709551615) and
    Grid.cell_count({ columns: 18446744073709551615, rows: 2 }, 18446744073709551615) ==
    Err(OverCellBudget)

expect round_trip(0)

expect match Grid.step(board, { x: 0, y: 7 }, Grid.Direction.West, Grid.Edges.Wrap) {
    Ok(cell) => cell.x == 16 and cell.y == 7
    _ => Bool.False
}

expect match Grid.step(board, { x: 0, y: 7 }, Grid.Direction.West, Grid.Edges.Stop) {
    Err(Boundary) => Bool.True
    _ => Bool.False
}

expect match Grid.index({ columns: 18446744073709551615, rows: 2 }, { x: 1, y: 1 }) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

# Oracle: every elapsed unit is either simulated, explicitly dropped, or carried.
conserved : U64 -> Bool
conserved = |elapsed| match StepClock.advance(16, 3, 7, elapsed) {
    Err(_) => Bool.False
    Ok(batch) => {
        total = (batch.steps + batch.dropped) * 16 + batch.carry
        valid = total == elapsed + 7 and batch.steps <= 3 and batch.carry < 16
        if elapsed == 0 { valid } else { valid and conserved(elapsed - 1) }
    }
}

expect conserved(128)

expect match StepClock.advance(16, 3, 7, 101) {
    Ok(batch) => batch.steps == 3 and batch.dropped == 3 and batch.carry == 12
    _ => Bool.False
}

expect match StepClock.advance(16, 3, 16, 1) {
    Err(InvalidCarry) => Bool.True
    _ => Bool.False
}

# Oracle: endpoints occur once per reversal, and a one-shot ends at duration * count.
ping : U64, U64 -> Bool
ping = |time, wanted| match Animation.sample(3, 10, Animation.Mode.PingPong, time) {
    Ok(sample) => sample.frame == wanted and !sample.finished
    _ => Bool.False
}

expect ping(0, 0) and ping(10, 1) and ping(20, 2) and ping(30, 1) and ping(40, 0)

expect match Animation.sample(3, 10, Animation.Mode.Once, 30) {
    Ok(sample) => sample.frame == 2 and sample.finished
    _ => Bool.False
}

expect match Animation.sample(3, 10, Animation.Mode.Loop, 31) {
    Ok(sample) => sample.frame == 0 and !sample.finished
    _ => Bool.False
}

# Oracle: public fixed-point easing clamps its range and moves signed values by the documented fraction.
expect SpringEase.ease_in_out_quad(250) == 125 and
    SpringEase.lerp_i64(-100, 100, 250) == -50 and
    SpringEase.step_towards(10, 25, 8) == 18

grid_offsets : Grid.Board, List(Grid.Cell) -> List(U64)
grid_offsets = |grid_shape_for_offsets, cells| List.map(cells, |cell| cell.y * grid_shape_for_offsets.columns + cell.x)

expect {
    corner = { x: 0, y: 0 }
    rectangle = { columns: 3, rows: 2 }
    match (
        Grid.neighbors(rectangle, corner, Grid.Edges.Stop),
        Grid.neighbors(rectangle, corner, Grid.Edges.Wrap),
    ) {
        (Ok(bounded), Ok(wrapped)) =>
            grid_offsets(rectangle, bounded) == [1, 3] and grid_offsets(rectangle, wrapped) == [3, 1, 2]
        _ => Bool.False
    }
}

expect {
    corner = { x: 0, y: 0 }
    narrow = { columns: 1, rows: 2 }
    match (
        Grid.neighbors(narrow, corner, Grid.Edges.Wrap),
        Grid.neighbors({ columns: 1, rows: 1 }, corner, Grid.Edges.Wrap),
    ) {
        (Ok(cells), Ok(alone)) => grid_offsets(narrow, cells) == [1] and List.is_empty(alone)
        _ => Bool.False
    }
}

expect match Grid.neighbors({ columns: 0, rows: 3 }, { x: 0, y: 0 }, Grid.Edges.Wrap) {
    Err(Outside) => Bool.True
    Ok(_) => Bool.False
}

expect {
    edge_fit = { canvas: { width: 2, height: 2 }, scale: 1, left: 18446744073709551614, top: 18446744073709551614 }
    match Viewport.project(edge_fit, { x: 1, y: 1 }) {
        Err(_) => Bool.False
        Ok(pixel) => {
            exact = pixel.x == 18446744073709551615 and pixel.y == 18446744073709551615
            exact and match Viewport.pick(edge_fit, pixel) {
                Ok(cell) => cell.x == 1 and cell.y == 1
                Err(_) => Bool.False
            }
        }
    }
}

expect {
    large_scale = { canvas: { width: 3, height: 3 }, scale: 18446744073709551615, left: 0, top: 0 }
    large_offset = { canvas: { width: 2, height: 2 }, scale: 2, left: 18446744073709551614, top: 18446744073709551614 }
    match (
        Viewport.project(large_scale, { x: 2, y: 0 }),
        Viewport.project(large_offset, { x: 1, y: 0 }),
        Viewport.project(large_offset, { x: 0, y: 1 }),
    ) {
        (Err(Outside), Err(Outside), Err(Outside)) => Bool.True
        _ => Bool.False
    }
}

timed_matches = |durations, mode, elapsed, frame, finished| match Animation.sample_timed(durations, mode, elapsed) {
    Ok(sample) => sample.frame == frame and sample.finished == finished
    Err(_) => Bool.False
}

expect timed_matches([3, 5, 2], Animation.TimedMode.Once, 2, 0, Bool.False) and
    timed_matches([3, 5, 2], Animation.TimedMode.Once, 3, 1, Bool.False) and
    timed_matches([3, 5, 2], Animation.TimedMode.Once, 8, 2, Bool.False) and
    timed_matches([3, 5, 2], Animation.TimedMode.Once, 10, 2, Bool.True)

expect timed_matches([3, 5, 2], Animation.TimedMode.Loop, 18, 2, Bool.False) and
    timed_matches([3, 5, 2], Animation.TimedMode.Loop, 20, 0, Bool.False)

expect {
    empty = match Animation.sample_timed([], Animation.TimedMode.Once, 0) {
        Err(EmptyClip) => Bool.True
        _ => Bool.False
    }
    zero = match Animation.sample_timed([3, 0], Animation.TimedMode.Loop, 0) {
        Err(ZeroDuration) => Bool.True
        _ => Bool.False
    }
    overflow = match Animation.sample_timed([18446744073709551615, 1], Animation.TimedMode.Loop, 0) {
        Err(DurationOverflow) => Bool.True
        _ => Bool.False
    }
    empty and zero and overflow
}

expect timed_matches([18446744073709551615], Animation.TimedMode.Once, 18446744073709551615, 0, Bool.True) and
    timed_matches([18446744073709551615], Animation.TimedMode.Loop, 18446744073709551615, 0, Bool.False)

expect {
    area = { columns: 5, rows: 7 }
    left = { x: 0, y: 0 }
    right = { x: 4, y: 6 }
    Grid.cardinal_distance(area, left, right, Grid.Edges.Stop) == Ok(10) and
    Grid.cardinal_distance(area, right, left, Grid.Edges.Stop) == Ok(10) and
    Grid.cardinal_distance(area, right, right, Grid.Edges.Stop) == Ok(0)
}

expect {
    area = { columns: 5, rows: 7 }
    left = { x: 0, y: 0 }
    right = { x: 4, y: 6 }
    Grid.cardinal_distance(area, left, right, Grid.Edges.Wrap) == Ok(2) and
    Grid.cardinal_distance(area, right, left, Grid.Edges.Wrap) == Ok(2)
}

expect Grid.cardinal_distance({ columns: 0, rows: 7 }, { x: 0, y: 0 }, { x: 0, y: 0 }, Grid.Edges.Wrap) == Err(Outside) and
    Grid.cardinal_distance({ columns: 1, rows: 7 }, { x: 1, y: 0 }, { x: 0, y: 6 }, Grid.Edges.Stop) == Err(Outside) and
    Grid.cardinal_distance({ columns: 1, rows: 7 }, { x: 0, y: 0 }, { x: 0, y: 7 }, Grid.Edges.Wrap) == Err(Outside)

expect {
    area = { columns: 18446744073709551615, rows: 3 }
    left = { x: 0, y: 0 }
    Grid.cardinal_distance(area, left, { x: 18446744073709551614, y: 1 }, Grid.Edges.Stop) ==
    Ok(18446744073709551615) and
    Grid.cardinal_distance(area, left, { x: 18446744073709551614, y: 2 }, Grid.Edges.Stop) ==
    Err(Overflow) and
    Grid.cardinal_distance(area, left, { x: 18446744073709551614, y: 2 }, Grid.Edges.Wrap) ==
    Ok(2)
}

expect Grid.cardinal_distance({ columns: 1, rows: 6 }, { x: 0, y: 0 }, { x: 0, y: 3 }, Grid.Edges.Wrap) == Ok(3)

expect {
    initial = StepClock.start_at(500)
    match StepClock.observe(10, 3, initial, 517) {
        Err(_) => Bool.False
        Ok(first) => match StepClock.observe(10, 3, first.cursor, 523) {
            Err(_) => Bool.False
            Ok(second) =>
                first.batch.steps == 1 and first.cursor.carry == 7 and
                second.batch.steps == 1 and second.batch.dropped == 0 and
                second.cursor.sampled_at == 523 and second.cursor.carry == 3
        }
    }
}

expect match StepClock.observe(10, 2, { sampled_at: 500, carry: 7 }, 499) {
    Err(TimeWentBackwards) => Bool.True
    _ => Bool.False
}

expect match StepClock.observe(10, 2, { sampled_at: 500, carry: 7 }, 500) {
    Ok(result) => result.batch.steps == 0 and result.batch.dropped == 0 and result.cursor.carry == 7
    Err(_) => Bool.False
}

expect match StepClock.observe(1, 2, StepClock.start_at(0), 18446744073709551615) {
    Ok(result) => result.batch.steps == 2 and result.batch.dropped == 18446744073709551613 and result.cursor.carry == 0
    Err(_) => Bool.False
}

toward_cell = |step_area, origin, target, edges, x, y| match Grid.step_toward(step_area, origin, target, edges) {
    Ok(next) => next.x == x and next.y == y
    Err(_) => Bool.False
}

expect toward_cell({ columns: 5, rows: 5 }, { x: 0, y: 0 }, { x: 3, y: 3 }, Grid.Edges.Stop, 1, 0) and
    toward_cell({ columns: 5, rows: 5 }, { x: 3, y: 1 }, { x: 3, y: 3 }, Grid.Edges.Stop, 3, 2)

expect toward_cell({ columns: 5, rows: 5 }, { x: 0, y: 1 }, { x: 4, y: 1 }, Grid.Edges.Wrap, 4, 1) and
    toward_cell({ columns: 5, rows: 5 }, { x: 3, y: 4 }, { x: 3, y: 0 }, Grid.Edges.Wrap, 3, 0)

expect toward_cell({ columns: 6, rows: 1 }, { x: 0, y: 0 }, { x: 3, y: 0 }, Grid.Edges.Wrap, 1, 0) and
    toward_cell({ columns: 6, rows: 1 }, { x: 3, y: 0 }, { x: 0, y: 0 }, Grid.Edges.Wrap, 2, 0) and
    toward_cell({ columns: 1, rows: 1 }, { x: 0, y: 0 }, { x: 0, y: 0 }, Grid.Edges.Wrap, 0, 0)

expect match Grid.step_toward({ columns: 5, rows: 5 }, { x: 0, y: 0 }, { x: 5, y: 0 }, Grid.Edges.Wrap) {
    Err(Outside) => Bool.True
    _ => Bool.False
}

stride_cell = |stride_area, origin, direction, edges, count, x, y| match Grid.step_by(stride_area, origin, direction, edges, count) {
    Ok(next) => next.x == x and next.y == y
    Err(_) => Bool.False
}

expect stride_cell({ columns: 6, rows: 5 }, { x: 2, y: 1 }, Grid.Direction.East, Grid.Edges.Stop, 3, 5, 1) and
    stride_cell({ columns: 6, rows: 5 }, { x: 2, y: 1 }, Grid.Direction.North, Grid.Edges.Stop, 1, 2, 0) and
    stride_cell({ columns: 1, rows: 1 }, { x: 0, y: 0 }, Grid.Direction.South, Grid.Edges.Stop, 0, 0, 0)

expect match Grid.step_by({ columns: 6, rows: 5 }, { x: 2, y: 1 }, Grid.Direction.East, Grid.Edges.Stop, 4) {
    Err(Boundary) => Bool.True
    _ => Bool.False
}

expect match Grid.step_by({ columns: 0, rows: 5 }, { x: 0, y: 0 }, Grid.Direction.West, Grid.Edges.Wrap, 0) {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect stride_cell({ columns: 5, rows: 5 }, { x: 0, y: 4 }, Grid.Direction.West, Grid.Edges.Wrap, 12, 3, 4) and
    stride_cell({ columns: 5, rows: 5 }, { x: 0, y: 4 }, Grid.Direction.South, Grid.Edges.Wrap, 12, 0, 1) and
    stride_cell({ columns: 18446744073709551615, rows: 1 }, { x: 18446744073709551614, y: 0 }, Grid.Direction.East, Grid.Edges.Wrap, 18446744073709551614, 18446744073709551613, 0)


expect Grid.obstacle_distance({ columns: 5, rows: 3 }, { x: 0, y: 1 }, { x: 4, y: 1 }, Grid.Edges.Stop, [{ x: 2, y: 0 }, { x: 2, y: 1 }, { x: 2, y: 1 }], 15) == Ok(6)

expect Grid.obstacle_distance({ columns: 5, rows: 3 }, { x: 0, y: 1 }, { x: 4, y: 1 }, Grid.Edges.Stop, [{ x: 2, y: 0 }, { x: 2, y: 1 }, { x: 2, y: 2 }], 15) == Err(NoPath)

expect Grid.obstacle_distance({ columns: 5, rows: 1 }, { x: 0, y: 0 }, { x: 4, y: 0 }, Grid.Edges.Wrap, [{ x: 1, y: 0 }], 5) == Ok(1) and
    Grid.obstacle_distance({ columns: 1, rows: 1 }, { x: 0, y: 0 }, { x: 0, y: 0 }, Grid.Edges.Wrap, [], 1) == Ok(0)

expect Grid.obstacle_distance({ columns: 2, rows: 1 }, { x: 0, y: 0 }, { x: 1, y: 0 }, Grid.Edges.Stop, [{ x: 0, y: 0 }], 2) == Err(Blocked) and
    Grid.obstacle_distance({ columns: 2, rows: 1 }, { x: 0, y: 0 }, { x: 1, y: 0 }, Grid.Edges.Stop, [{ x: 2, y: 0 }], 2) == Err(Outside)

expect Grid.obstacle_distance({ columns: 2, rows: 1 }, { x: 0, y: 0 }, { x: 2, y: 0 }, Grid.Edges.Stop, [], 2) == Err(Outside) and
    Grid.obstacle_distance({ columns: 2, rows: 1 }, { x: 0, y: 0 }, { x: 1, y: 0 }, Grid.Edges.Stop, [], 1) == Err(OverCellBudget)

expect Grid.obstacle_distance({ columns: 256, rows: 1 }, { x: 0, y: 0 }, { x: 255, y: 0 }, Grid.Edges.Stop, [], 257) == Ok(255) and
    Grid.obstacle_distance({ columns: 257, rows: 1 }, { x: 0, y: 0 }, { x: 255, y: 0 }, Grid.Edges.Stop, [], 257) == Err(OverCellBudget)


route_result = |route, distance, x, y| match route {
    Ok(found) => found.distance == distance and found.next.x == x and found.next.y == y
    Err(_) => Bool.False
}

expect route_result(Grid.obstacle_route({ columns: 3, rows: 3 }, { x: 0, y: 1 }, { x: 2, y: 1 }, Grid.Edges.Stop, [{ x: 1, y: 1 }], 9), 4, 0, 0)

expect route_result(Grid.obstacle_route({ columns: 3, rows: 3 }, { x: 0, y: 1 }, { x: 2, y: 1 }, Grid.Edges.Stop, [{ x: 1, y: 1 }, { x: 0, y: 0 }], 9), 4, 0, 2)

expect route_result(Grid.obstacle_route({ columns: 6, rows: 1 }, { x: 0, y: 0 }, { x: 3, y: 0 }, Grid.Edges.Wrap, [], 6), 3, 1, 0) and
    route_result(Grid.obstacle_route({ columns: 6, rows: 1 }, { x: 0, y: 0 }, { x: 5, y: 0 }, Grid.Edges.Wrap, [], 6), 1, 5, 0)

expect route_result(Grid.obstacle_route({ columns: 3, rows: 1 }, { x: 1, y: 0 }, { x: 1, y: 0 }, Grid.Edges.Stop, [], 3), 0, 1, 0)

expect {
    no_route = match Grid.obstacle_route({ columns: 3, rows: 1 }, { x: 0, y: 0 }, { x: 2, y: 0 }, Grid.Edges.Stop, [{ x: 1, y: 0 }], 3) {
        Err(NoPath) => Bool.True
        _ => Bool.False
    }
    budget_refused = match Grid.obstacle_route({ columns: 3, rows: 1 }, { x: 0, y: 0 }, { x: 2, y: 0 }, Grid.Edges.Stop, [], 2) {
        Err(OverCellBudget) => Bool.True
        _ => Bool.False
    }
    no_route and budget_refused
}

# Oracle: StepClock enforces paused-only next_tick, suspended-time-free resume, and total JSON round-trip.
expect match StepClock.create(100, 40, 5) {
    Err(_) => Bool.False
    Ok(c0) => {
        refuse_unpaused_step = match StepClock.step_next_tick(c0) {
            Err(NotPaused) => Bool.True
            Ok(_) => Bool.False
        }
        match StepClock.advance_play(c0, 185) {
            Err(_) => Bool.False
            Ok(played) => {
                c1 = StepClock.pause(played.state)
                refuse_play_while_paused = match StepClock.advance_play(c1, 240) {
                    Err(Paused) => Bool.True
                    _ => Bool.False
                }
                match StepClock.step_next_tick(c1) {
                    Err(_) => Bool.False
                    Ok(stepped) => {
                        round_trip_ok = stepclock_snapshot_round_trip(stepped)
                        bad_rejected = match StepClock.decode_json("{bad}") {
                            Err(InvalidStepClock) => Bool.True
                            Ok(_) => Bool.False
                        }
                        match StepClock.resume(stepped, 1000) {
                            Err(_) => Bool.False
                            Ok(resumed) =>
                                refuse_unpaused_step and
                                refuse_play_while_paused and
                                played.batch.steps == 2 and
                                stepped.paused and
                                stepped.ticks == 3 and
                                stepped.next_tick_count == 1 and
                                stepped.last_mode == NextTick and
                                !resumed.paused and
                                resumed.cursor.sampled_at == 1000 and
                                resumed.cursor.carry == 0 and
                                round_trip_ok and
                                bad_rejected
                        }
                    }
                }
            }
        }
    }
}

prng_next : U64 -> U64
prng_next = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

ClockOracle : {
    sampled_at : U64,
    carry : U64,
    period : U64,
    budget : U64,
    paused : Bool,
    ticks : U64,
    next_tick_count : U64,
    play_steps : U64,
}

stepclock_snapshot_round_trip = |state| {
    encoded = StepClock.encode_json(state)
    match StepClock.decode_json(encoded) {
        Ok(decoded) => StepClock.encode_json(decoded) == encoded
        Err(_) => Bool.False
    }
}

clock_matches_oracle : StepClock.ClockState, ClockOracle -> Bool
clock_matches_oracle = |actual, model| {
    actual.cursor.sampled_at == model.sampled_at and
        actual.cursor.carry == model.carry and
        actual.period == model.period and
        actual.budget == model.budget and
        actual.paused == model.paused and
        actual.ticks == model.ticks and
        actual.next_tick_count == model.next_tick_count and
        actual.ticks == model.play_steps + model.next_tick_count and
        actual.cursor.carry < model.period and
        stepclock_snapshot_round_trip(actual)
}

# Oracle (MBT): 120 pseudo-random transitions verify StepClock tick conservation,
# pause/resume suspended-time exclusion, next_tick gating, and JSON round-trip.
stepclock_mbt_loop : StepClock.ClockState, ClockOracle, U64, U64 -> Bool
stepclock_mbt_loop = |state, model, rng, remaining| {
    if remaining == 0 {
        clock_matches_oracle(state, model)
    } else {
        next_rng = prng_next(rng)
        op = next_rng % 5
        dt = (next_rng / 5) % 250
        step_res : Try({ state : StepClock.ClockState, model : ClockOracle }, [Mismatch])
        step_res = match op {
            0 => {
                ns = StepClock.pause(state)
                Ok({ state: ns, model: { ..model, paused: Bool.True } })
            }
            1 => {
                new_now = model.sampled_at + dt
                match StepClock.resume(state, new_now) {
                    Ok(ns) => Ok({ state: ns, model: { ..model, paused: Bool.False, sampled_at: new_now, carry: 0 } })
                    Err(_) => Err(Mismatch)
                }
            }
            2 => match (StepClock.step_next_tick(state), model.paused) {
                (Ok(ns), Bool.True) => Ok({ state: ns, model: { ..model, ticks: model.ticks + 1, next_tick_count: model.next_tick_count + 1 } })
                (Err(NotPaused), Bool.False) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            3 => {
                new_now = model.sampled_at + dt
                match (StepClock.advance_play(state, new_now), model.paused) {
                    (Err(Paused), Bool.True) => Ok({ state, model })
                    (Ok(res), Bool.False) => {
                        whole = dt / model.period
                        part = dt % model.period
                        gap = model.period - model.carry
                        due = if part >= gap { whole + 1 } else { whole }
                        rest = if part >= gap { part - gap } else { model.carry + part }
                        steps = if due > model.budget { model.budget } else { due }
                        if res.batch.steps == steps and res.batch.dropped == due - steps and res.batch.carry == rest {
                            Ok({
                                state: res.state,
                                model: {
                                    ..model,
                                    sampled_at: new_now,
                                    carry: rest,
                                    ticks: model.ticks + steps,
                                    play_steps: model.play_steps + steps,
                                },
                            })
                        } else {
                            Err(Mismatch)
                        }
                    }
                    _ => Err(Mismatch)
                }
            }
            _ => {
                if model.sampled_at > 0 {
                    match StepClock.resume(state, model.sampled_at - 1) {
                        Err(TimeWentBackwards) => Ok({ state, model })
                        Ok(_) => Err(Mismatch)
                    }
                } else {
                    Ok({ state, model })
                }
            }
        }
        match step_res {
            Err(_) => Bool.False
            Ok(next) =>
                if clock_matches_oracle(next.state, next.model) {
                    stepclock_mbt_loop(next.state, next.model, next_rng, remaining - 1)
                } else {
                    Bool.False
                }
        }
    }
}

expect match StepClock.create(100, 40, 3) {
    Err(_) => Bool.False
    Ok(c0) => {
        oracle0 : ClockOracle
        oracle0 = {
            sampled_at: 100,
            carry: 0,
            period: 40,
            budget: 3,
            paused: Bool.False,
            ticks: 0,
            next_tick_count: 0,
            play_steps: 0,
        }
        stepclock_mbt_loop(c0, oracle0, 24681357, 120)
    }
}

# Oracle: Viewport.bounds, contains_pixel, and cell_rect agree with fit/pick/project and guard U64 overflow.
expect match Viewport.fit({ width: 4, height: 3 }, { width: 19, height: 13 }) {
    Err(_) => Bool.False
    Ok(view) => {
        bounds_ok = match Viewport.bounds(view) {
            Ok(rect) => rect.left == 1 and rect.top == 0 and rect.width == 16 and rect.height == 12
            Err(_) => Bool.False
        }
        cell_ok = match Viewport.cell_rect(view, { x: 3, y: 2 }) {
            Ok(rect) => rect.left == 13 and rect.top == 8 and rect.width == 4 and rect.height == 4
            Err(_) => Bool.False
        }
        bounds_ok and cell_ok and
            Viewport.contains_pixel(view, { x: 1, y: 0 }) and
            Viewport.contains_pixel(view, { x: 16, y: 11 }) and
            !Viewport.contains_pixel(view, { x: 0, y: 0 }) and
            !Viewport.contains_pixel(view, { x: 17, y: 0 })
    }
}

expect {
    overflow_fit = { canvas: { width: 2, height: 2 }, scale: 2, left: 18446744073709551614, top: 0 }
    edge_fit = { canvas: { width: 2, height: 2 }, scale: 1, left: 18446744073709551614, top: 18446744073709551614 }
    match (Viewport.bounds(overflow_fit), Viewport.cell_rect(edge_fit, { x: 1, y: 1 })) {
        (Err(Overflow), Err(Outside)) => Bool.True
        _ => Bool.False
    }
}
