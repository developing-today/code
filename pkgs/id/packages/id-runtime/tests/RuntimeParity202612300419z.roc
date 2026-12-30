import runtime.WarmupRamp
import runtime.Cooldown
import runtime.TimeoutBudget

RuntimeParity202612300419z := {}.{}

# WarmupRamp: invalid config rejection, clock-skew floor, linear interpolation, and completion clamp.
expect match (
    WarmupRamp.init(1_000, 0, 10, 100),
    WarmupRamp.init(1_000, 2_000, 100, 10),
) {
    (Err(InvalidConfig), Err(InvalidConfig)) => Bool.True
    _ => Bool.False
}

expect match (
    WarmupRamp.init(1_000, 4_000, 20, 100),
    WarmupRamp.init(500, 1_000, 50, 50),
) {
    (Ok(ramp), Ok(flat)) =>
        WarmupRamp.elapsed(ramp, 250) == 0
            and WarmupRamp.remaining(ramp, 250) == 4_000
            and WarmupRamp.is_complete(ramp, 250) == Bool.False
            and WarmupRamp.progress_bps(ramp, 250) == 0
            and WarmupRamp.current_limit(ramp, 250) == 20
            and WarmupRamp.elapsed(ramp, 3_000) == 2_000
            and WarmupRamp.remaining(ramp, 3_000) == 2_000
            and WarmupRamp.progress_bps(ramp, 3_000) == 5_000
            and WarmupRamp.current_limit(ramp, 3_000) == 60
            and WarmupRamp.is_complete(ramp, 5_000) == Bool.True
            and WarmupRamp.remaining(ramp, 9_000) == 0
            and WarmupRamp.progress_bps(ramp, 9_000) == 10_000
            and WarmupRamp.current_limit(ramp, 9_000) == 100
            and WarmupRamp.current_limit(flat, 750) == 50
    _ => Bool.False
}

# Cooldown: invalid interval guard, firing, remaining wait, interval adjustment, and reset.
expect Cooldown.init(0) == Err(InvalidInterval)

expect match Cooldown.init(500) {
    Ok(c0) => match Cooldown.trigger(c0, 1_000) {
        Ok(c1) => {
            early = Cooldown.trigger(c1, 1_200)
            bad_resize = Cooldown.with_interval(c1, 0)
            match (early, bad_resize, Cooldown.with_interval(c1, 250)) {
                (Err(CoolingDown(300)), Err(InvalidInterval), Ok(c2)) => {
                    reset_state = Cooldown.reset(c1)
                    Cooldown.is_ready(c0, 0) == Bool.True
                        and Cooldown.remaining_ms(c1, 1_200) == 300
                        and Cooldown.is_ready(c1, 1_200) == Bool.False
                        and Cooldown.is_ready(c2, 1_250) == Bool.True
                        and Cooldown.remaining_ms(c2, 1_250) == 0
                        and Cooldown.is_ready(reset_state, 1_050) == Bool.True
                }
                _ => Bool.False
            }
        }
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

# TimeoutBudget: deadline propagation, clock-skew guard, and child budget capping.
expect TimeoutBudget.init(0, 1_000) == Err(InvalidBudget)

expect match TimeoutBudget.init(5_000, 1_000) {
    Ok(parent) => match (
        TimeoutBudget.child_budget(parent, 2_000, 2_500),
        TimeoutBudget.child_budget(parent, 4_000, 2_500),
        TimeoutBudget.child_budget(parent, 0, 2_500),
        TimeoutBudget.child_budget(parent, 1_000, 6_000),
    ) {
        (Ok(child_capped), Ok(child_clamped), Err(InvalidBudget), Err(Expired)) =>
            TimeoutBudget.deadline_ms(parent) == 6_000
                and TimeoutBudget.elapsed_ms(parent, 500) == 0
                and TimeoutBudget.elapsed_ms(parent, 2_500) == 1_500
                and TimeoutBudget.remaining_ms(parent, 2_500) == 3_500
                and TimeoutBudget.has_at_least(parent, 3_500, 2_500) == Bool.True
                and TimeoutBudget.has_at_least(parent, 3_501, 2_500) == Bool.False
                and TimeoutBudget.is_expired(parent, 5_999) == Bool.False
                and TimeoutBudget.is_expired(parent, 6_000) == Bool.True
                and TimeoutBudget.deadline_ms(child_capped) == 4_500
                and TimeoutBudget.deadline_ms(child_clamped) == 6_000
        _ => Bool.False
    }
    Err(_) => Bool.False
}
