import live.FrameBudget
import live.Interpolate

FrameBudgetInterp0110z := {}.{}

# FrameBudget: zero-target guard, exact budget boundary, overrun accounting, peak, and reset.
expect match (FrameBudget.init(0), FrameBudget.init(8_333)) {
    (Err(InvalidConfig), Ok(b0)) => {
        b1 = FrameBudget.record_frame(b0, 6_000)
        b2 = FrameBudget.record_frame(b1, 8_333)
        b3 = FrameBudget.record_frame(b2, 11_000)
        br = FrameBudget.reset_stats(b3)
        !FrameBudget.is_over_budget(b1)
            and FrameBudget.headroom_us(b1) == 2_333
            and FrameBudget.overrun_us(b1) == 0
            and !FrameBudget.is_over_budget(b2)
            and FrameBudget.headroom_us(b2) == 0
            and FrameBudget.overrun_us(b2) == 0
            and FrameBudget.is_over_budget(b3)
            and FrameBudget.overrun_us(b3) == 2_667
            and b3.peak_frame_us == 11_000
            and b3.total_frames == 3
            and b3.over_budget_frames == 1
            and br.target_us == 8_333
            and br.total_frames == 0
            and br.peak_frame_us == 0
            and br.over_budget_frames == 0
    }
    _ => Bool.False
}

# Interpolate: playhead delay clamping, phase bounds/Unordered guard, and blend.
expect Interpolate.playhead(1000, 20, 50) == 970
    and Interpolate.playhead(1000, 50, 50) == 1000
    and Interpolate.playhead(10, 0, 50) == 0
    and Interpolate.blend(100, 200, 500) == 150
    and Interpolate.blend(200, 100, 250) == 175
    and Interpolate.smoothstep(500) == 500
    and Interpolate.smoothstep(1200) == 1000

expect match (
    Interpolate.phase(100, 100, 100),
    Interpolate.phase(200, 100, 150),
    Interpolate.phase(100, 300, 150),
    Interpolate.phase(100, 300, 50),
    Interpolate.phase(100, 300, 500),
) {
    (Err(Unordered), Err(Unordered), Ok(250), Ok(0), Ok(1000)) => Bool.True
    _ => Bool.False
}

# Interpolate: circular wrapped path, shortest wrapped distance, and overflow-safe step_toward.
expect match (
    Interpolate.wrapped_distance(360, 350, 10),
    Interpolate.wrapped_distance(360, 360, 0),
    Interpolate.wrapped(360, 350, 10, 500),
) {
    (Ok(20), Err(Outside), Ok(0)) =>
        Interpolate.step_toward(10, 25, 8) == 18
            and Interpolate.step_toward(18, 25, 10) == 25
            and Interpolate.step_toward(5, 0, 10) == 0
    _ => Bool.False
}
