## Sample fixed-duration sprite frames by elapsed time without storing mutable playback state.
Animation := {}.{
    Mode := [Once, Loop, PingPong].{}
    Sample := { frame : U64, finished : Bool }.{}

    ## Once holds the last frame, finished only after its full duration.
    sample : U64, U64, Mode, U64 -> Try(Sample, [EmptyClip, ZeroDuration])
    sample = |frames, duration, mode, elapsed| {
        if frames == 0 {
            Err(EmptyClip)
        } else if duration == 0 {
            Err(ZeroDuration)
        } else {
            tick = elapsed / duration
            match mode {
                Mode.Once =>
                    if tick >= frames { Ok({ frame: frames - 1, finished: Bool.True }) }
                    else { Ok({ frame: tick, finished: Bool.False }) }
                Mode.Loop => Ok({ frame: tick % frames, finished: Bool.False })
                Mode.PingPong => {
                    if frames == 1 { Ok({ frame: 0, finished: Bool.False }) }
                    else {
                        leg = frames - 1
                        offset = tick % leg
                        frame = if (tick / leg) % 2 == 0 { offset } else { leg - offset }
                        Ok({ frame, finished: Bool.False })
                    }
                }
            }
        }
    }

    TimedMode := [Once, Loop].{}

    ## Sample a positive duration per frame. Once holds the last frame.
    ## Loop wraps at the checked sum of the durations.
    sample_timed : List(U64), TimedMode, U64 -> Try(Sample, [EmptyClip, ZeroDuration, DurationOverflow])
    sample_timed = |durations, mode, elapsed| {
        frames = List.len(durations)
        if frames == 0 {
            Err(EmptyClip)
        } else {
            span = List.fold(durations, { total: 0, zero: Bool.False, overflow: Bool.False }, |state, duration| {
                if duration == 0 {
                    { ..state, zero: Bool.True }
                } else if duration > 18446744073709551615 - state.total {
                    { ..state, overflow: Bool.True }
                } else {
                    { ..state, total: state.total + duration }
                }
            })
            if span.zero {
                Err(ZeroDuration)
            } else if span.overflow {
                Err(DurationOverflow)
            } else {
                match mode {
                    TimedMode.Once =>
                        if elapsed >= span.total {
                            Ok({ frame: frames - 1, finished: Bool.True })
                        } else {
                            Ok({ frame: timed_frame(durations, elapsed), finished: Bool.False })
                        }
                    TimedMode.Loop =>
                        Ok({ frame: timed_frame(durations, elapsed % span.total), finished: Bool.False })
                }
            }
        }
    }

    ## Return the checked single-cycle duration for fixed-duration frames.
    ## PingPong spans both directions before repeating; a single frame spans one duration.
    total_duration : U64, U64, Mode -> Try(U64, [EmptyClip, ZeroDuration, DurationOverflow])
    total_duration = |frames, duration, mode| {
        if frames == 0 {
            Err(EmptyClip)
        } else if duration == 0 {
            Err(ZeroDuration)
        } else {
            max_u64 = 18446744073709551615
            match mode {
                Mode.Once =>
                    if frames > max_u64 / duration { Err(DurationOverflow) }
                    else { Ok(frames * duration) }
                Mode.Loop =>
                    if frames > max_u64 / duration { Err(DurationOverflow) }
                    else { Ok(frames * duration) }
                Mode.PingPong =>
                    if frames == 1 {
                        Ok(duration)
                    } else {
                        leg = frames - 1
                        if leg > (max_u64 / 2) / duration { Err(DurationOverflow) }
                        else { Ok(leg * 2 * duration) }
                    }
            }
        }
    }

    ## Return the checked total duration of a variable-duration frame list.
    timed_total : List(U64) -> Try(U64, [EmptyClip, ZeroDuration, DurationOverflow])
    timed_total = |durations| {
        if List.len(durations) == 0 {
            Err(EmptyClip)
        } else {
            span = List.fold(durations, { total: 0, zero: Bool.False, overflow: Bool.False }, |state, duration| {
                if duration == 0 {
                    { ..state, zero: Bool.True }
                } else if duration > 18446744073709551615 - state.total {
                    { ..state, overflow: Bool.True }
                } else {
                    { ..state, total: state.total + duration }
                }
            })
            if span.zero {
                Err(ZeroDuration)
            } else if span.overflow {
                Err(DurationOverflow)
            } else {
                Ok(span.total)
            }
        }
    }

    ## Return elapsed time remaining until the next frame boundary, or 0 once a Once clip finishes.
    frame_remaining : U64, U64, Mode, U64 -> Try(U64, [EmptyClip, ZeroDuration])
    frame_remaining = |frames, duration, mode, elapsed| {
        if frames == 0 {
            Err(EmptyClip)
        } else if duration == 0 {
            Err(ZeroDuration)
        } else {
            tick = elapsed / duration
            match mode {
                Mode.Once =>
                    if tick >= frames { Ok(0) }
                    else { Ok(duration - (elapsed % duration)) }
                Mode.Loop => Ok(duration - (elapsed % duration))
                Mode.PingPong => Ok(duration - (elapsed % duration))
            }
        }
    }

    ## Return Bool.True once a Once clip has passed its final frame; Loop and PingPong never finish.
    is_finished : U64, U64, Mode, U64 -> Try(Bool, [EmptyClip, ZeroDuration])
    is_finished = |frames, duration, mode, elapsed| {
        if frames == 0 {
            Err(EmptyClip)
        } else if duration == 0 {
            Err(ZeroDuration)
        } else {
            match mode {
                Mode.Once => Ok(elapsed / duration >= frames)
                Mode.Loop => Ok(Bool.False)
                Mode.PingPong => Ok(Bool.False)
            }
        }
    }

    ## Return the number of completed full playback cycles at elapsed.
    cycle_count : U64, U64, Mode, U64 -> Try(U64, [EmptyClip, ZeroDuration])
    cycle_count = |frames, duration, mode, elapsed| {
        if frames == 0 {
            Err(EmptyClip)
        } else if duration == 0 {
            Err(ZeroDuration)
        } else {
            tick = elapsed / duration
            match mode {
                Mode.Once => Ok(if tick >= frames { 1 } else { 0 })
                Mode.Loop => Ok(tick / frames)
                Mode.PingPong =>
                    if frames == 1 {
                        Ok(tick)
                    } else {
                        Ok(tick / ((frames - 1) * 2))
                    }
            }
        }
    }

    ## Return normalized playback progress in thousandths [0, 1000] within the active cycle.
    ## Compatible with Interpolate.blend and Interpolate.smoothstep.
    progress_thousandths : U64, U64, Mode, U64 -> Try(U64, [EmptyClip, ZeroDuration, DurationOverflow])
    progress_thousandths = |frames, duration, mode, elapsed| {
        match total_duration(frames, duration, mode) {
            Err(reason) => Err(reason)
            Ok(cycle) => match mode {
                Mode.Once =>
                    if elapsed >= cycle { Ok(1000) }
                    else { Ok(thousandths_ratio(elapsed, cycle)) }
                Mode.Loop => Ok(thousandths_ratio(elapsed % cycle, cycle))
                Mode.PingPong => Ok(thousandths_ratio(elapsed % cycle, cycle))
            }
        }
    }

    ## Return elapsed time remaining until the next frame boundary for variable-duration clips,
    ## or 0 once a TimedMode.Once clip has finished.
    timed_frame_remaining : List(U64), TimedMode, U64 -> Try(U64, [EmptyClip, ZeroDuration, DurationOverflow])
    timed_frame_remaining = |durations, mode, elapsed| {
        match timed_total(durations) {
            Err(reason) => Err(reason)
            Ok(total) => match mode {
                TimedMode.Once =>
                    if elapsed >= total { Ok(0) }
                    else { Ok(timed_remaining(durations, elapsed)) }
                TimedMode.Loop => Ok(timed_remaining(durations, elapsed % total))
            }
        }
    }
}

timed_frame : List(U64), U64 -> U64
timed_frame = |durations, elapsed| {
    selected = List.fold(durations, { frame: 0, remaining: elapsed, found: Bool.False }, |state, duration| {
        if state.found {
            state
        } else if state.remaining < duration {
            { ..state, found: Bool.True }
        } else {
            { ..state, frame: state.frame + 1, remaining: state.remaining - duration }
        }
    })
    selected.frame
}

thousandths_ratio : U64, U64 -> U64
thousandths_ratio = |part, whole| {
    if part <= 18446744073709551 {
        (part * 1000) / whole
    } else {
        q = part / (whole / 1000)
        if q > 1000 { 1000 } else { q }
    }
}

timed_remaining : List(U64), U64 -> U64
timed_remaining = |durations, elapsed| {
    selected = List.fold(durations, { left: 0, remaining: elapsed, found: Bool.False }, |state, duration| {
        if state.found {
            state
        } else if state.remaining < duration {
            { left: duration - state.remaining, remaining: 0, found: Bool.True }
        } else {
            { left: 0, remaining: state.remaining - duration, found: Bool.False }
        }
    })
    selected.left
}

expect match (
    Animation.is_finished(4, 10, Animation.Mode.Once, 39),
    Animation.is_finished(4, 10, Animation.Mode.Once, 40),
    Animation.is_finished(4, 10, Animation.Mode.Loop, 100),
    Animation.is_finished(0, 10, Animation.Mode.Once, 0),
) {
    (Ok(Bool.False), Ok(Bool.True), Ok(Bool.False), Err(EmptyClip)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.cycle_count(4, 10, Animation.Mode.Once, 39),
    Animation.cycle_count(4, 10, Animation.Mode.Once, 40),
    Animation.cycle_count(4, 10, Animation.Mode.Loop, 95),
    Animation.cycle_count(4, 10, Animation.Mode.PingPong, 120),
    Animation.cycle_count(1, 10, Animation.Mode.PingPong, 35),
) {
    (Ok(0), Ok(1), Ok(2), Ok(2), Ok(3)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.progress_thousandths(4, 10, Animation.Mode.Once, 20),
    Animation.progress_thousandths(4, 10, Animation.Mode.Once, 50),
    Animation.progress_thousandths(4, 10, Animation.Mode.Loop, 50),
    Animation.progress_thousandths(4, 10, Animation.Mode.PingPong, 30),
) {
    (Ok(500), Ok(1000), Ok(250), Ok(500)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.timed_frame_remaining([10, 20, 30], Animation.TimedMode.Once, 7),
    Animation.timed_frame_remaining([10, 20, 30], Animation.TimedMode.Once, 10),
    Animation.timed_frame_remaining([10, 20, 30], Animation.TimedMode.Once, 60),
    Animation.timed_frame_remaining([10, 20, 30], Animation.TimedMode.Loop, 67),
    Animation.timed_frame_remaining([], Animation.TimedMode.Once, 0),
) {
    (Ok(3), Ok(20), Ok(0), Ok(3), Err(EmptyClip)) => Bool.True
    _ => Bool.False
}
