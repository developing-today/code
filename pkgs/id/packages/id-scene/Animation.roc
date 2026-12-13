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
}
