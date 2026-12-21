import ComponentWorld
import Entities
import Fixed
import Kinematics

## One bounded frame over caller-selected bodies. No host clock or effects.
MotionBatch := {}.{
    Control := { handle : Entities.Handle, acceleration : Kinematics.Vec2 }.{}
    Failure := [
        OverBudget, NegativeDuration, Duplicate(U64), Stale(U64),
        MissingBody(U64), Overflow(U64), UnexpectedCapacity(U64),
    ].{}

    ## Apply one control per entity, in input order. Leave unselected
    ## bodies alone. On the first error do not expose a partial successor.
    ## Both the caller's limit and the SDK cap of 4,096 controls apply.
    step : ComponentWorld(Kinematics.Body), List(Control), Fixed, U64 -> Try(ComponentWorld(Kinematics.Body), Failure)
    step = |world, controls, duration, max_controls| {
        limit = if max_controls < 4096 { max_controls } else { 4096 }
        if List.len(controls) > limit { Err(Failure.OverBudget) }
        else if Fixed.to_raw(duration) < 0 { Err(Failure.NegativeDuration) }
        else {
            result = List.fold_until(controls, Ok({ world: world, seen: Set.empty() }), |progress, control| match progress {
                Err(reason) => Break(Err(reason))
                Ok(frame) => {
                    id = control.handle.id
                    if Set.contains(frame.seen, id) { Break(Err(Failure.Duplicate(id))) }
                    else {
                        match advance(frame.world, control, duration) {
                            Err(reason) => Break(Err(reason))
                            Ok(next) => Continue(Ok({ world: next, seen: Set.insert(frame.seen, id) }))
                        }
                    }
                }
            })
            match result {
                Err(reason) => Err(reason)
                Ok(frame) => Ok(frame.world)
            }
        }
    }

    Frame := { controls : List(Control), duration : Fixed }.{}
    FrameError := { index : U64, reason : Failure }.{}
    ReplayFailure := [OverBudget, InvalidFrame(FrameError)].{}

    ## Replay ordered frames with no clock or effects. Check the entire tape's
    ## size before stepping: at most 256 frames and 16,384 controls in total,
    ## additionally bounded by the caller. A single frame still caps at 4,096.
    ## An error returns its zero-based frame, never a partial successor.
    replay : ComponentWorld(Kinematics.Body), List(Frame), U64, U64 -> Try(ComponentWorld(Kinematics.Body), ReplayFailure)
    replay = |world, frames, max_frames, max_controls| {
        frame_limit = if max_frames < 256 { max_frames } else { 256 }
        control_limit = if max_controls < 16384 { max_controls } else { 16384 }
        if List.len(frames) > frame_limit { Err(ReplayFailure.OverBudget) }
        else {
            measured = List.fold_until(frames, Ok(control_limit), |budget, frame| match budget {
                Err(reason) => Break(Err(reason))
                Ok(left) => {
                    length = List.len(frame.controls)
                    if length > left { Break(Err(ReplayFailure.OverBudget)) }
                    else { Continue(Ok(left - length)) }
                }
            })
            match measured {
                Err(reason) => Err(reason)
                Ok(_) => {
                    state = List.fold_until(frames, Ok({ world: world, index: 0 }), |progress, frame| match progress {
                        Err(reason) => Break(Err(reason))
                        Ok(recorded) => match step(recorded.world, frame.controls, frame.duration, 4096) {
                            Err(reason) => Break(Err(ReplayFailure.InvalidFrame({ index: recorded.index, reason })))
                            Ok(next) => Continue(Ok({ world: next, index: recorded.index + 1 }))
                        }
                    })
                    match state {
                        Err(reason) => Err(reason)
                        Ok(done) => Ok(done.world)
                    }
                }
            }
        }
    }

    advance : ComponentWorld(Kinematics.Body), Control, Fixed -> Try(ComponentWorld(Kinematics.Body), Failure)
    advance = |world, control, duration| {
        id = control.handle.id
        match ComponentWorld.get(world, control.handle) {
            Err(Stale) => Err(Failure.Stale(id))
            Err(Missing) => Err(Failure.MissingBody(id))
            Ok(body) => match Kinematics.step(body, control.acceleration, duration) {
                Err(NegativeDuration) => Err(Failure.NegativeDuration)
                Err(Overflow) => Err(Failure.Overflow(id))
                Ok(next) => match ComponentWorld.put(world, control.handle, next) {
                    Err(Stale) => Err(Failure.Stale(id))
                    Err(Full) => Err(Failure.UnexpectedCapacity(id))
                    Ok(updated) => Ok(updated)
                }
            }
        }
    }
}

replay_origin = || {
    empty = ComponentWorld.empty(1, 1) ?? crash "valid fixture capacity"
    spawned = ComponentWorld.spawn(empty) ?? crash "one spare entity slot"
    zero = { x: Fixed.from_raw(0), y: Fixed.from_raw(0) }
    ready = ComponentWorld.put(spawned.world, spawned.handle, { position: zero, velocity: zero }) ?? crash "live body"
    { world: ready, handle: spawned.handle }
}

replay_control = |handle| { handle, acceleration: { x: Fixed.from_raw(65536), y: Fixed.from_raw(0) } }

expect {
    seeded = replay_origin()
    frame = { controls: [replay_control(seeded.handle)], duration: Fixed.from_raw(32768) }
    match MotionBatch.replay(seeded.world, [frame, frame], 2, 2) {
        Err(_) => Bool.False
        Ok(next) => match (ComponentWorld.get(next, seeded.handle), ComponentWorld.get(seeded.world, seeded.handle)) {
            (Ok(body), Ok(original)) => Fixed.to_raw(body.position.x) == 49152
                and Fixed.to_raw(body.velocity.x) == 65536 and Fixed.to_raw(original.position.x) == 0
            _ => Bool.False
        }
    }
}

expect {
    seeded = replay_origin()
    good = { controls: [replay_control(seeded.handle)], duration: Fixed.from_raw(32768) }
    bad = { controls: [], duration: Fixed.from_raw(-1) }
    match MotionBatch.replay(seeded.world, [good, bad], 2, 1) {
        Err(MotionBatch.ReplayFailure.InvalidFrame(details)) => match details.reason {
            MotionBatch.Failure.NegativeDuration => details.index == 1
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    seeded = replay_origin()
    frame = { controls: [replay_control(seeded.handle)], duration: Fixed.from_raw(32768) }
    idle = { controls: [], duration: Fixed.from_raw(0) }
    match (
        MotionBatch.replay(seeded.world, [frame, frame], 2, 1),
        MotionBatch.replay(seeded.world, List.repeat(idle, 257), 500, 0),
    ) {
        (Err(MotionBatch.ReplayFailure.OverBudget), Err(MotionBatch.ReplayFailure.OverBudget)) => Bool.True
        _ => Bool.False
    }
}
