import ComponentWorld
import Entities
import Fixed
import Kinematics

## One bounded frame over caller-selected bodies. No host clock or effects.
MotionBatch := {}.{
    max_step_controls : U64
    max_step_controls = 4096

    max_replay_frames : U64
    max_replay_frames = 256

    max_replay_controls : U64
    max_replay_controls = 16384

    ## Zero 2D acceleration vector shared by idle controls and coast steps.
    zero_vec : Kinematics.Vec2
    zero_vec = { x: Fixed.from_raw(0), y: Fixed.from_raw(0) }

    Control := { handle : Entities.Handle, acceleration : Kinematics.Vec2 }.{}

    ## Construct a zero-acceleration control for one live body handle.
    idle_control : Entities.Handle -> Control
    idle_control = |handle| { handle, acceleration: zero_vec }
    Failure := [
        OverBudget, NegativeDuration, Duplicate(U64), Stale(U64),
        MissingBody(U64), Overflow(U64), UnexpectedCapacity(U64),
    ].{}

    step_budget : U64, Fixed, U64 -> Try({}, Failure)
    step_budget = |count, duration, max_controls| {
        limit = if max_controls < max_step_controls { max_controls } else { max_step_controls }
        if count > limit { Err(Failure.OverBudget) }
        else if Fixed.to_raw(duration) < 0 { Err(Failure.NegativeDuration) }
        else { Ok({}) }
    }

    ## Apply one control per entity, in input order. Leave unselected
    ## bodies alone. On the first error do not expose a partial successor.
    ## Both the caller's limit and the SDK cap of 4,096 controls apply.
    step : ComponentWorld(Kinematics.Body), List(Control), Fixed, U64 -> Try(ComponentWorld(Kinematics.Body), Failure)
    step = |world, controls, duration, max_controls| match step_budget(List.len(controls), duration, max_controls) {
        Err(reason) => Err(reason)
        Ok(_) => {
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

    ReplayBudget := { frames : U64, controls : U64, frames_left : U64, controls_left : U64 }.{}

    ## Measure tape-wide admission only: durations, control identities and
    ## each frame's step limit are still validated during replay.
    replay_budget : List(Frame), U64, U64 -> Try(ReplayBudget, [OverBudget])
    replay_budget = |frames, max_frames, max_controls| {
        frame_limit = if max_frames < max_replay_frames { max_frames } else { max_replay_frames }
        control_limit = if max_controls < max_replay_controls { max_controls } else { max_replay_controls }
        count = List.len(frames)
        if count > frame_limit { Err(OverBudget) }
        else {
            measured = List.fold_until(frames, Ok(control_limit), |remaining, frame| match remaining {
                Err(reason) => Break(Err(reason))
                Ok(left) => {
                    length = List.len(frame.controls)
                    if length > left { Break(Err(OverBudget)) }
                    else { Continue(Ok(left - length)) }
                }
            })
            match measured {
                Err(reason) => Err(reason)
                Ok(left) => Ok({ frames: count, controls: control_limit - left,
                    frames_left: frame_limit - count, controls_left: left })
            }
        }
    }

    ## Replay ordered frames with no clock or effects. Check the entire tape's
    ## size before stepping: at most 256 frames and 16,384 controls in total,
    ## additionally bounded by the caller. A single frame still caps at 4,096.
    ## An error returns its zero-based frame, never a partial successor.
    replay : ComponentWorld(Kinematics.Body), List(Frame), U64, U64 -> Try(ComponentWorld(Kinematics.Body), ReplayFailure)
    replay = |world, frames, max_frames, max_controls| match replay_budget(frames, max_frames, max_controls) {
        Err(OverBudget) => Err(ReplayFailure.OverBudget)
        Ok(_) => {
            state = List.fold_until(frames, Ok({ world: world, index: 0 }), |progress, frame| match progress {
                Err(reason) => Break(Err(reason))
                Ok(recorded) => match step(recorded.world, frame.controls, frame.duration, max_step_controls) {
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

    ## Advance caller-selected bodies under zero acceleration.
    step_idle : ComponentWorld(Kinematics.Body), List(Entities.Handle), Fixed, U64 -> Try(ComponentWorld(Kinematics.Body), Failure)
    step_idle = |world, handles, duration, max_controls| match step_budget(List.len(handles), duration, max_controls) {
        Err(reason) => Err(reason)
        Ok(_) => {
            controls = List.map(handles, idle_control)
            step(world, controls, duration, max_controls)
        }
    }

    ## Count total control entries across all frames in a replay tape.
    total_controls : List(Frame) -> U64
    total_controls = |frames| List.fold(frames, 0, |total, frame| total + List.len(frame.controls))

    ## Return Bool.True iff a replay frame carries no per-body controls.
    is_empty_frame : Frame -> Bool
    is_empty_frame = |frame| List.is_empty(frame.controls)

    ## Return the peak control count of any single frame in a replay tape.
    max_frame_controls : List(Frame) -> U64
    max_frame_controls = |frames| List.fold(frames, 0, |peak, frame| {
        count = List.len(frame.controls)
        if count > peak { count } else { peak }
    })

    ## Return Bool.True iff every frame in a replay tape has a non-negative duration.
    has_non_negative_durations : List(Frame) -> Bool
    has_non_negative_durations = |frames| List.fold_until(frames, Bool.True, |_, frame| {
        if Fixed.to_raw(frame.duration) < 0 { Break(Bool.False) }
        else { Continue(Bool.True) }
    })

    ## Sum non-negative frame durations across a replay tape without overflow.
    total_duration : List(Frame) -> Try(Fixed, [NegativeDuration, Overflow])
    total_duration = |frames| {
        List.fold_until(frames, Ok(Fixed.from_raw(0)), |acc, frame| match acc {
            Err(reason) => Break(Err(reason))
            Ok(elapsed) =>
                if Fixed.to_raw(frame.duration) < 0 {
                    Break(Err(NegativeDuration))
                } else {
                    match Fixed.add(elapsed, frame.duration) {
                        Ok(next) => Continue(Ok(next))
                        Err(Overflow) => Break(Err(Overflow))
                    }
                }
        })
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

expect {
    seeded = replay_origin()
    f1 = { controls: [replay_control(seeded.handle)], duration: Fixed.from_raw(32768) }
    f2 = { controls: [replay_control(seeded.handle), replay_control(seeded.handle)], duration: Fixed.from_raw(16384) }
    neg = { controls: [], duration: Fixed.from_raw(-1) }
    big = { controls: [], duration: Fixed.from_raw(2147483647) }
    one = { controls: [], duration: Fixed.from_raw(1) }
    match (
        MotionBatch.total_duration([f1, f2]),
        MotionBatch.total_duration([f1, neg]),
        MotionBatch.total_duration([big, one]),
    ) {
        (Ok(sum), Err(NegativeDuration), Err(Overflow)) =>
            MotionBatch.max_step_controls == 4096
                and MotionBatch.max_replay_frames == 256
                and MotionBatch.max_replay_controls == 16384
                and MotionBatch.total_controls([f1, f2]) == 3
                and Fixed.to_raw(sum) == 49152
        _ => Bool.False
    }
}

expect {
    empty = ComponentWorld.empty(1, 1) ?? crash "valid fixture capacity"
    spawned = ComponentWorld.spawn(empty) ?? crash "one spare entity slot"
    moving = {
        position: { x: Fixed.from_raw(0), y: Fixed.from_raw(0) },
        velocity: { x: Fixed.from_raw(65536), y: Fixed.from_raw(0) },
    }
    ready = ComponentWorld.put(spawned.world, spawned.handle, moving) ?? crash "live body"
    match MotionBatch.step_idle(ready, [spawned.handle], Fixed.from_raw(32768), 1) {
        Err(_) => Bool.False
        Ok(next) => match ComponentWorld.get(next, spawned.handle) {
            Ok(body) => Fixed.to_raw(body.position.x) == 32768
                and Fixed.to_raw(body.velocity.x) == 65536
            Err(_) => Bool.False
        }
    }
}

expect {
    seeded = replay_origin()
    idle = MotionBatch.idle_control(seeded.handle)
    empty_frame = { controls: [], duration: Fixed.from_raw(0) }
    single_frame = { controls: [idle], duration: Fixed.from_raw(32768) }
    double_frame = { controls: [idle, replay_control(seeded.handle)], duration: Fixed.from_raw(16384) }
    neg_frame = { controls: [], duration: Fixed.from_raw(-1) }
    Fixed.to_raw(MotionBatch.zero_vec.x) == 0
        and Fixed.to_raw(MotionBatch.zero_vec.y) == 0
        and Fixed.to_raw(idle.acceleration.x) == 0
        and Fixed.to_raw(idle.acceleration.y) == 0
        and MotionBatch.is_empty_frame(empty_frame)
        and !MotionBatch.is_empty_frame(single_frame)
        and MotionBatch.max_frame_controls([]) == 0
        and MotionBatch.max_frame_controls([empty_frame, double_frame, single_frame]) == 2
        and MotionBatch.has_non_negative_durations([empty_frame, single_frame, double_frame])
        and !MotionBatch.has_non_negative_durations([single_frame, neg_frame])
}
