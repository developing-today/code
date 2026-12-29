import sim.ComponentWorld
import sim.Fixed
import sim.Kinematics
import sim.MotionBatch

MotionConsumer := {}.{}

motion_vec : I32, I32 -> Kinematics.Vec2
motion_vec = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }
resting_body : I32, I32 -> Kinematics.Body
resting_body = |px, py| { position: motion_vec(px, py), velocity: motion_vec(0, 0) }
motion_world = || ComponentWorld.empty(3, 3) ?? crash "valid capacity"
fresh_body_id = |world| ComponentWorld.spawn(world) ?? crash "spare entity slot"
place_body = |world, handle, body| ComponentWorld.put(world, handle, body) ?? crash "valid body component"

position_is = |world, handle, x, y| match ComponentWorld.get(world, handle) {
    Ok(body) => Fixed.to_raw(body.position.x) == x and Fixed.to_raw(body.position.y) == y
    Err(_) => Bool.False
}

expect {
    selected = fresh_body_id(motion_world())
    untouched = fresh_body_id(selected.world)
    seeded = place_body(place_body(untouched.world, selected.handle, resting_body(0, 0)), untouched.handle, resting_body(7, -9))
    inputs = [{ handle: selected.handle, acceleration: motion_vec(131072, -65536) }]
    match MotionBatch.step(seeded, inputs, Fixed.from_raw(32768), 1) {
        Err(_) => Bool.False
        Ok(next) => position_is(next, selected.handle, 32768, -16384) and
            position_is(next, untouched.handle, 7, -9) and position_is(seeded, selected.handle, 0, 0)
    }
}

expect {
    duplicated = fresh_body_id(motion_world())
    row = { handle: duplicated.handle, acceleration: motion_vec(0, 0) }
    seeded_twice = place_body(duplicated.world, duplicated.handle, resting_body(0, 0))
    match MotionBatch.step(seeded_twice, [row, row], Fixed.from_raw(65536), 2) {
        Err(MotionBatch.Failure.Duplicate(id)) => id == duplicated.handle.id
        _ => Bool.False
    }
}

expect {
    retired_motion = fresh_body_id(motion_world())
    gone = ComponentWorld.retire(retired_motion.world, retired_motion.handle) ?? crash "live entity"
    successor = fresh_body_id(gone)
    successor_world = place_body(successor.world, successor.handle, resting_body(4, 5))
    match MotionBatch.step(successor_world, [{ handle: retired_motion.handle, acceleration: motion_vec(0, 0) }], Fixed.from_raw(1), 1) {
        Err(MotionBatch.Failure.Stale(id)) => id == successor.handle.id and
            position_is(successor_world, successor.handle, 4, 5)
        _ => Bool.False
    }
}

expect {
    missing_motion = fresh_body_id(motion_world())
    match MotionBatch.step(missing_motion.world, [{ handle: missing_motion.handle, acceleration: motion_vec(0, 0) }], Fixed.from_raw(1), 1) {
        Err(MotionBatch.Failure.MissingBody(id)) => id == missing_motion.handle.id
        _ => Bool.False
    }
}

expect {
    safe_entity = fresh_body_id(motion_world())
    edge_entity = fresh_body_id(safe_entity.world)
    original_motion = place_body(place_body(edge_entity.world, safe_entity.handle, resting_body(0, 0)), edge_entity.handle, resting_body(2147483647, 0))
    two_inputs = [
        { handle: safe_entity.handle, acceleration: motion_vec(65536, 0) },
        { handle: edge_entity.handle, acceleration: motion_vec(65536, 0) },
    ]
    match MotionBatch.step(original_motion, two_inputs, Fixed.from_raw(65536), 2) {
        Err(MotionBatch.Failure.Overflow(id)) => id == edge_entity.handle.id and
            position_is(original_motion, safe_entity.handle, 0, 0) and position_is(original_motion, edge_entity.handle, 2147483647, 0)
        _ => Bool.False
    }
}

expect {
    budget_entity = fresh_body_id(motion_world())
    budget_row = { handle: budget_entity.handle, acceleration: motion_vec(0, 0) }
    match (
        MotionBatch.step(budget_entity.world, [budget_row], Fixed.from_raw(1), 0),
        MotionBatch.step(budget_entity.world, List.repeat(budget_row, 4097), Fixed.from_raw(1), 4097),
    ) {
        (Err(MotionBatch.Failure.OverBudget), Err(MotionBatch.Failure.OverBudget)) => Bool.True
        _ => Bool.False
    }
}

expect match MotionBatch.step(motion_world(), [], Fixed.from_raw(-1), 0) {
    Err(MotionBatch.Failure.NegativeDuration) => Bool.True
    _ => Bool.False
}

row_fields = |row| {
    id: row.handle.id,
    generation: row.handle.generation,
    x: Fixed.to_raw(row.value.position.x),
    y: Fixed.to_raw(row.value.position.y),
    vx: Fixed.to_raw(row.value.velocity.x),
    vy: Fixed.to_raw(row.value.velocity.y),
}

expect {
    alpha = fresh_body_id(motion_world())
    beta = fresh_body_id(alpha.world)
    first = place_body(place_body(beta.world, alpha.handle, resting_body(0, 0)), beta.handle, resting_body(7, -9))
    reversed = place_body(place_body(beta.world, beta.handle, resting_body(7, -9)), alpha.handle, resting_body(0, 0))
    tick = { controls: [{ handle: alpha.handle, acceleration: motion_vec(65536, 0) }], duration: Fixed.from_raw(32768) }
    match (MotionBatch.replay(first, [tick, tick], 2, 2), MotionBatch.replay(reversed, [tick], 1, 1)) {
        (Ok(continuous), Ok(checkpoint)) => match MotionBatch.replay(checkpoint, [tick], 1, 1) {
            Err(_) => Bool.False
            Ok(resumed) => match (ComponentWorld.component_rows(continuous, 2, 2), ComponentWorld.component_rows(resumed, 2, 2)) {
                (Ok(expected), Ok(actual)) => List.map(expected, row_fields) == List.map(actual, row_fields)
                    and List.map(actual, |row| row.handle.id) == [alpha.handle.id, beta.handle.id]
                    and position_is(resumed, alpha.handle, 49152, 0)
                    and position_is(resumed, beta.handle, 7, -9)
                    and position_is(first, alpha.handle, 0, 0)
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

expect {
    entity = fresh_body_id(motion_world())
    seeded = place_body(entity.world, entity.handle, resting_body(7, -9))
    idle = { controls: [], duration: Fixed.from_raw(0) }
    match (
        MotionBatch.replay(seeded, List.repeat(idle, 256), 256, 0),
        MotionBatch.replay(seeded, List.repeat(idle, 257), 257, 0),
    ) {
        (Ok(replayed), Err(MotionBatch.ReplayFailure.OverBudget)) =>
            position_is(replayed, entity.handle, 7, -9)
        _ => Bool.False
    }
}

replay_budget_precedes_frame_validation = |controls_per_frame, exact_budget| {
    entity = fresh_body_id(motion_world())
    row = { handle: entity.handle, acceleration: motion_vec(0, 0) }
    invalid = { controls: List.repeat(row, controls_per_frame), duration: Fixed.from_raw(-1) }
    extra = { controls: [row], duration: Fixed.from_raw(0) }
    frames = [invalid, invalid, invalid, invalid]
    match (
        MotionBatch.replay(entity.world, frames, 5, exact_budget),
        MotionBatch.replay(entity.world, [invalid, invalid, invalid, invalid, extra], 5, exact_budget + 1),
    ) {
        (Err(MotionBatch.ReplayFailure.InvalidFrame(details)), Err(MotionBatch.ReplayFailure.OverBudget)) =>
            match details.reason {
                MotionBatch.Failure.NegativeDuration => details.index == 0
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect replay_budget_precedes_frame_validation(4096, 16384)

expect {
    idle_fixture = fresh_body_id(motion_world())
    idle_seeded = place_body(idle_fixture.world, idle_fixture.handle, resting_body(3, 4))
    match (
        MotionBatch.step_idle(idle_seeded, [idle_fixture.handle], Fixed.from_raw(-1), 0),
        MotionBatch.step_idle(idle_seeded, [], Fixed.from_raw(-1), 0),
        MotionBatch.step_idle(idle_seeded, List.repeat(idle_fixture.handle, MotionBatch.max_step_controls + 1),
            Fixed.from_raw(0), MotionBatch.max_step_controls + 1),
        MotionBatch.step_idle(idle_seeded, [idle_fixture.handle], Fixed.from_raw(0), 1),
    ) {
        (Err(MotionBatch.Failure.OverBudget), Err(MotionBatch.Failure.NegativeDuration),
         Err(MotionBatch.Failure.OverBudget), Ok(unchanged_idle)) =>
            position_is(unchanged_idle, idle_fixture.handle, 3, 4)
        _ => Bool.False
    }
}

expect {
    budget_fixture = fresh_body_id(motion_world())
    valid_control = { handle: budget_fixture.handle, acceleration: motion_vec(0, 0) }
    invalid_frame = { controls: [valid_control], duration: Fixed.from_raw(-1) }
    match (
        MotionBatch.replay_budget([invalid_frame, invalid_frame], 3, 2),
        MotionBatch.replay_budget([invalid_frame, invalid_frame], 3, 1),
        MotionBatch.replay_budget([invalid_frame], 0, 1),
        MotionBatch.replay_budget([], 1000, 100000),
        MotionBatch.replay(budget_fixture.world, [invalid_frame, invalid_frame], 3, 2),
    ) {
        (Ok(measured), Err(OverBudget), Err(OverBudget), Ok(empty_budget),
         Err(MotionBatch.ReplayFailure.InvalidFrame(problem))) =>
            measured.frames == 2 and measured.controls == 2 and measured.frames_left == 1
            and measured.controls_left == 0 and empty_budget.frames == 0 and empty_budget.controls == 0
            and empty_budget.frames_left == MotionBatch.max_replay_frames
            and empty_budget.controls_left == MotionBatch.max_replay_controls
            and problem.index == 0
        _ => Bool.False
    }
}
