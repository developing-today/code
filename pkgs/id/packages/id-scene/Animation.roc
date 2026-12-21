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
