## Coalesce bursts into a single trailing-edge action using a host-supplied monotonic clock.
Debounce := {}.{
    State := [Idle, Armed(U64, U64)].{}
    Poll := { state : State, fire : Bool }.{}

    ## Initial disarmed debounce state.
    idle : State
    idle = State.Idle

    ## Replace any earlier schedule. The caller keeps the latest input in its model.
    arm : U64, U64 -> State
    arm = |now, delay| State.Armed(now, delay)

    ## Cancel any pending debounce schedule without firing.
    cancel : State -> State
    cancel = |_| State.Idle

    ## True when a trailing-edge timer is currently armed.
    is_armed : State -> Bool
    is_armed = |state| match state {
        State.Idle => Bool.False
        State.Armed(_, _) => Bool.True
    }

    ## Non-mutating check matching `poll`: true when armed and the delay has elapsed.
    is_due : State, U64 -> Bool
    is_due = |state, now| match state {
        State.Idle => Bool.False
        State.Armed(started, delay) => now >= started and now - started >= delay
    }

    ## An early or old callback cannot release a newer action prematurely.
    poll : State, U64 -> Poll
    poll = |state, now| match state {
        State.Idle => { state, fire: Bool.False }
        State.Armed(started, delay) => {
            if now < started { { state, fire: Bool.False } }
            else if now - started < delay { { state, fire: Bool.False } }
            else { { state: State.Idle, fire: Bool.True } }
        }
    }

    ## Remaining time for hosts that use one-shot timers instead of polling.
    remaining : State, U64 -> [Idle, In(U64)]
    remaining = |state, now| match state {
        State.Idle => Idle
        State.Armed(started, delay) => {
            elapsed = if now < started { 0 } else { now - started }
            if elapsed >= delay { In(0) } else { In(delay - elapsed) }
        }
    }

    ## Saturating monotonic timestamp at which an armed debounce becomes due.
    deadline : State -> Try(U64, [Idle])
    deadline = |state| match state {
        State.Idle => Err(Idle)
        State.Armed(started, delay) => {
            if started > 18446744073709551615 - delay { Ok(18446744073709551615) }
            else { Ok(started + delay) }
        }
    }

    ## Immediately fire and disarm if armed, or stay idle without firing.
    flush : State -> Poll
    flush = |state| match state {
        State.Idle => { state: State.Idle, fire: Bool.False }
        State.Armed(_, _) => { state: State.Idle, fire: Bool.True }
    }

    ## Arm with `(now, delay)` only when currently idle, preserving an existing
    ## schedule so continuous input bursts still fire at a bounded cadence.
    arm_unless_armed : State, U64, U64 -> State
    arm_unless_armed = |state, now, delay| match state {
        State.Idle => State.Armed(now, delay)
        State.Armed(_, _) => state
    }

    ## Update the delay of an armed schedule while keeping its original start time,
    ## or arm at `(now, delay)` when currently idle.
    reschedule : State, U64, U64 -> State
    reschedule = |state, now, delay| match state {
        State.Idle => State.Armed(now, delay)
        State.Armed(started, _) => State.Armed(started, delay)
    }

    ## Monotonic time elapsed since an armed debounce started, clamped to 0 if `now < started`.
    elapsed : State, U64 -> [Idle, Elapsed(U64)]
    elapsed = |state, now| match state {
        State.Idle => Idle
        State.Armed(started, _) => if now < started { Elapsed(0) } else { Elapsed(now - started) }
    }

    ## Extend an armed debounce delay by `extra`, saturating at U64 max; Idle stays Idle.
    extend : State, U64 -> State
    extend = |state, extra| match state {
        State.Idle => State.Idle
        State.Armed(started, delay) => {
            next_delay = if delay > 18446744073709551615 - extra { 18446744073709551615 } else { delay + extra }
            State.Armed(started, next_delay)
        }
    }

    ## Return the monotonic start timestamp of an armed debounce, or `Err(Idle)`.
    started_at : State -> Try(U64, [Idle])
    started_at = |state| match state {
        State.Idle => Err(Idle)
        State.Armed(started, _) => Ok(started)
    }

    ## Return the configured delay of an armed debounce, or `Err(Idle)`.
    delay_of : State -> Try(U64, [Idle])
    delay_of = |state| match state {
        State.Idle => Err(Idle)
        State.Armed(_, delay) => Ok(delay)
    }

    ## Shorten an armed debounce delay by `reduction`, saturating at 0; Idle stays Idle.
    shorten : State, U64 -> State
    shorten = |state, reduction| match state {
        State.Idle => State.Idle
        State.Armed(started, delay) => {
            next_delay = if reduction >= delay { 0 } else { delay - reduction }
            State.Armed(started, next_delay)
        }
    }

    ## Arm with `delay` clamped to `[min_delay, max_delay]`. If `max_delay < min_delay`,
    ## clamps to `min_delay` so callers with dynamic bounds cannot invert the range.
    arm_clamped : U64, U64, U64, U64 -> State
    arm_clamped = |now, delay, min_delay, max_delay| {
        upper = if max_delay < min_delay { min_delay } else { max_delay }
        clamped = if delay < min_delay { min_delay } else if delay > upper { upper } else { delay }
        State.Armed(now, clamped)
    }

    ## Poll an armed schedule at `now` (firing and disarming if due), or arm at `(now, delay)`
    ## when currently idle. Never re-arms on the same tick it fires.
    poll_or_arm : State, U64, U64 -> Poll
    poll_or_arm = |state, now, delay| match state {
        State.Idle => { state: State.Armed(now, delay), fire: Bool.False }
        State.Armed(_, _) => poll(state, now)
    }

    ## Overflow-safe `0..=1000` permille progress toward the debounce deadline.
    progress_permille : State, U64 -> [Idle, Progress(U64)]
    progress_permille = |state, now| match state {
        State.Idle => Idle
        State.Armed(started, delay) => {
            if delay == 0 {
                Progress(1000)
            } else if now <= started {
                Progress(0)
            } else {
                done = now - started
                if done >= delay {
                    Progress(1000)
                } else if done <= 18446744073709551 {
                    Progress((done * 1000) / delay)
                } else {
                    raw = done / (delay / 1000)
                    ## The rounded denominator can produce 1000 before the deadline.
                    Progress(if raw >= 1000 { 999 } else { raw })
                }
            }
        }
    }

    ## Cap an armed debounce so it becomes due no later than `max_deadline`.
    ## Idle stays Idle; if `max_deadline <= started`, delay clamps to 0.
    cap_deadline : State, U64 -> State
    cap_deadline = |state, max_deadline| match state {
        State.Idle => State.Idle
        State.Armed(started, delay) => {
            if max_deadline <= started {
                State.Armed(started, 0)
            } else {
                limit = max_deadline - started
                next_delay = if delay > limit { limit } else { delay }
                State.Armed(started, next_delay)
            }
        }
    }

    ## Fire and immediately re-arm at `(now, delay)` when armed and due; otherwise
    ## keep the current state without firing.
    rearm_if_due : State, U64, U64 -> Poll
    rearm_if_due = |state, now, delay| match state {
        State.Idle => { state: State.Idle, fire: Bool.False }
        State.Armed(_, _) => {
            if is_due(state, now) {
                { state: State.Armed(now, delay), fire: Bool.True }
            } else {
                { state, fire: Bool.False }
            }
        }
    }

    ## True when no trailing-edge timer is currently armed.
    is_idle : State -> Bool
    is_idle = |state| !is_armed(state)

    ## Monotonic time elapsed past the debounce deadline at `now`, or `Overdue(0)` when not yet due.
    overdue_by : State, U64 -> [Idle, Overdue(U64)]
    overdue_by = |state, now| match state {
        State.Idle => Idle
        State.Armed(started, delay) => {
            if now <= started {
                Overdue(0)
            } else {
                done = now - started
                if done > delay { Overdue(done - delay) } else { Overdue(0) }
            }
        }
    }

    ## Arm at `now` targeting an absolute `target_deadline` (delay clamps to 0 if `target_deadline <= now`).
    arm_at_deadline : U64, U64 -> State
    arm_at_deadline = |now, target_deadline| {
        delay = if target_deadline > now { target_deadline - now } else { 0 }
        State.Armed(now, delay)
    }

    ## Update the delay of an already-armed schedule while preserving its start time; Idle stays Idle.
    reschedule_if_armed : State, U64 -> State
    reschedule_if_armed = |state, delay| match state {
        State.Idle => State.Idle
        State.Armed(started, _) => State.Armed(started, delay)
    }

    ## Arm at `(now, delay)` when idle, or keep whichever schedule has the earlier saturating deadline.
    arm_earliest : State, U64, U64 -> State
    arm_earliest = |state, now, delay| match state {
        State.Idle => State.Armed(now, delay)
        State.Armed(started, current_delay) => {
            cur_dl = if started > 18446744073709551615 - current_delay { 18446744073709551615 } else { started + current_delay }
            new_dl = if now > 18446744073709551615 - delay { 18446744073709551615 } else { now + delay }
            if new_dl < cur_dl { State.Armed(now, delay) } else { state }
        }
    }

    ## Arm at `(now, delay)` when idle, or keep whichever schedule has the later saturating deadline.
    arm_latest : State, U64, U64 -> State
    arm_latest = |state, now, delay| match state {
        State.Idle => State.Armed(now, delay)
        State.Armed(started, current_delay) => {
            cur_dl = if started > 18446744073709551615 - current_delay { 18446744073709551615 } else { started + current_delay }
            new_dl = if now > 18446744073709551615 - delay { 18446744073709551615 } else { now + delay }
            if new_dl > cur_dl { State.Armed(now, delay) } else { state }
        }
    }

    ## True when armed and at least `threshold` monotonic ticks have elapsed since `started`.
    has_elapsed : State, U64, U64 -> Bool
    has_elapsed = |state, now, threshold| match state {
        State.Idle => Bool.False
        State.Armed(started, _) => now >= started and now - started >= threshold
    }

    ## Remaining monotonic ticks until due, or `0` when idle or already due.
    remaining_or_zero : State, U64 -> U64
    remaining_or_zero = |state, now| match remaining(state, now) {
        Idle => 0
        In(ticks) => ticks
    }

    ## True when armed and `now` is strictly past the debounce deadline.
    is_overdue : State, U64 -> Bool
    is_overdue = |state, now| match overdue_by(state, now) {
        Idle => Bool.False
        Overdue(ticks) => ticks > 0
    }

    ## Restart an armed debounce at `now` while preserving its configured delay; Idle stays Idle.
    reset_clock : State, U64 -> State
    reset_clock = |state, now| match state {
        State.Idle => State.Idle
        State.Armed(_, delay) => State.Armed(now, delay)
    }

    ## Advance an armed debounce's start timestamp by `delta`, saturating at U64 max; Idle stays Idle.
    shift_start : State, U64 -> State
    shift_start = |state, delta| match state {
        State.Idle => State.Idle
        State.Armed(started, delay) => {
            next_started = if started > 18446744073709551615 - delta { 18446744073709551615 } else { started + delta }
            State.Armed(next_started, delay)
        }
    }

    ## Ensure an armed debounce becomes due no earlier than `min_deadline`.
    ## Idle stays Idle; if `min_deadline <= started`, the current delay is preserved.
    floor_deadline : State, U64 -> State
    floor_deadline = |state, min_deadline| match state {
        State.Idle => State.Idle
        State.Armed(started, delay) => {
            if min_deadline <= started {
                state
            } else {
                needed = min_deadline - started
                next_delay = if delay < needed { needed } else { delay }
                State.Armed(started, next_delay)
            }
        }
    }

    ## Monotonic ticks elapsed since an armed debounce started, or `0` when idle or `now < started`.
    elapsed_or_zero : State, U64 -> U64
    elapsed_or_zero = |state, now| match elapsed(state, now) {
        Idle => 0
        Elapsed(ticks) => ticks
    }

    ## Monotonic ticks elapsed past the deadline at `now`, or `0` when idle or not yet overdue.
    overdue_or_zero : State, U64 -> U64
    overdue_or_zero = |state, now| match overdue_by(state, now) {
        Idle => 0
        Overdue(ticks) => ticks
    }

    ## Disarm without firing when armed and already due at `now`; otherwise keep the current state.
    cancel_if_due : State, U64 -> State
    cancel_if_due = |state, now| {
        if is_due(state, now) { State.Idle } else { state }
    }
}

expect !Debounce.is_armed(Debounce.idle) and !Debounce.is_due(Debounce.idle, 100)

expect {
    armed = Debounce.arm(50, 25)
    cancelled = Debounce.cancel(armed)
    Debounce.is_armed(armed)
        and !Debounce.is_due(armed, 40)
        and !Debounce.is_due(armed, 74)
        and Debounce.is_due(armed, 75)
        and !Debounce.is_armed(cancelled)
        and !Debounce.is_due(cancelled, 100)
}

expect {
    armed = Debounce.arm(50, 25)
    before = Debounce.poll(armed, 74)
    at = Debounce.poll(before.state, 75)
    after = Debounce.poll(at.state, 90)
    !before.fire and at.fire and !after.fire and !Debounce.is_armed(at.state)
}

expect Debounce.deadline(Debounce.idle) == Err(Idle)
expect Debounce.deadline(Debounce.arm(50, 25)) == Ok(75)
expect Debounce.deadline(Debounce.arm(18446744073709551610, 25)) == Ok(18446744073709551615)

expect {
    idle_flush = Debounce.flush(Debounce.idle)
    armed_flush = Debounce.flush(Debounce.arm(50, 25))
    !idle_flush.fire and !Debounce.is_armed(idle_flush.state)
        and armed_flush.fire and !Debounce.is_armed(armed_flush.state)
}

expect {
    first = Debounce.arm_unless_armed(Debounce.idle, 10, 30)
    second = Debounce.arm_unless_armed(first, 25, 30)
    Debounce.deadline(second) == Ok(40)
}

expect {
    armed = Debounce.arm(50, 25)
    updated = Debounce.reschedule(armed, 60, 40)
    from_idle = Debounce.reschedule(Debounce.idle, 60, 40)
    Debounce.deadline(updated) == Ok(90) and Debounce.deadline(from_idle) == Ok(100)
}

expect Debounce.elapsed(Debounce.idle, 100) == Idle
expect Debounce.elapsed(Debounce.arm(50, 25), 40) == Elapsed(0)
expect Debounce.elapsed(Debounce.arm(50, 25), 65) == Elapsed(15)

expect {
    extended = Debounce.extend(Debounce.arm(50, 25), 10)
    saturated = Debounce.extend(Debounce.arm(0, 18446744073709551610), 20)
    Debounce.deadline(extended) == Ok(85)
        and !Debounce.is_armed(Debounce.extend(Debounce.idle, 10))
        and Debounce.deadline(saturated) == Ok(18446744073709551615)
}

expect Debounce.started_at(Debounce.idle) == Err(Idle)
expect Debounce.started_at(Debounce.arm(50, 25)) == Ok(50)
expect Debounce.delay_of(Debounce.idle) == Err(Idle)
expect Debounce.delay_of(Debounce.arm(50, 25)) == Ok(25)

expect {
    shortened = Debounce.shorten(Debounce.arm(50, 25), 10)
    floored = Debounce.shorten(Debounce.arm(50, 25), 100)
    Debounce.delay_of(shortened) == Ok(15)
        and Debounce.delay_of(floored) == Ok(0)
        and !Debounce.is_armed(Debounce.shorten(Debounce.idle, 10))
}

expect {
    low = Debounce.arm_clamped(10, 5, 20, 100)
    mid = Debounce.arm_clamped(10, 45, 20, 100)
    high = Debounce.arm_clamped(10, 250, 20, 100)
    inverted = Debounce.arm_clamped(10, 50, 80, 20)
    Debounce.delay_of(low) == Ok(20)
        and Debounce.delay_of(mid) == Ok(45)
        and Debounce.delay_of(high) == Ok(100)
        and Debounce.delay_of(inverted) == Ok(80)
}

expect {
    step1 = Debounce.poll_or_arm(Debounce.idle, 100, 30)
    step2 = Debounce.poll_or_arm(step1.state, 120, 30)
    step3 = Debounce.poll_or_arm(step2.state, 130, 30)
    !step1.fire and Debounce.deadline(step1.state) == Ok(130)
        and !step2.fire and Debounce.is_armed(step2.state)
        and step3.fire and !Debounce.is_armed(step3.state)
}
expect Debounce.progress_permille(Debounce.idle, 50) == Idle
expect Debounce.progress_permille(Debounce.arm(50, 0), 50) == Progress(1000)
expect Debounce.progress_permille(Debounce.arm(50, 100), 40) == Progress(0)
expect Debounce.progress_permille(Debounce.arm(50, 100), 75) == Progress(250)
expect Debounce.progress_permille(Debounce.arm(50, 100), 200) == Progress(1000)
## Oracle: one tick before a nonzero deadline is still incomplete.
expect Debounce.progress_permille(
    Debounce.arm(0, 18446744073709551615),
    18446744073709551614,
) == Progress(999)

expect {
    capped = Debounce.cap_deadline(Debounce.arm(50, 100), 90)
    unchanged = Debounce.cap_deadline(Debounce.arm(50, 20), 90)
    floored = Debounce.cap_deadline(Debounce.arm(50, 20), 40)
    Debounce.deadline(capped) == Ok(90)
        and Debounce.deadline(unchanged) == Ok(70)
        and Debounce.delay_of(floored) == Ok(0)
        and !Debounce.is_armed(Debounce.cap_deadline(Debounce.idle, 90))
}

expect {
    idle_step = Debounce.rearm_if_due(Debounce.idle, 100, 30)
    armed = Debounce.arm(50, 25)
    early = Debounce.rearm_if_due(armed, 70, 30)
    due = Debounce.rearm_if_due(early.state, 75, 30)
    !idle_step.fire and !Debounce.is_armed(idle_step.state)
        and !early.fire and Debounce.deadline(early.state) == Ok(75)
        and due.fire and Debounce.deadline(due.state) == Ok(105)
}

expect Debounce.is_idle(Debounce.idle)
expect !Debounce.is_idle(Debounce.arm(10, 5))
expect Debounce.overdue_by(Debounce.idle, 100) == Idle
expect Debounce.overdue_by(Debounce.arm(50, 25), 40) == Overdue(0)
expect Debounce.overdue_by(Debounce.arm(50, 25), 75) == Overdue(0)
expect Debounce.overdue_by(Debounce.arm(50, 25), 90) == Overdue(15)
expect {
    future = Debounce.arm_at_deadline(50, 85)
    past = Debounce.arm_at_deadline(50, 30)
    Debounce.deadline(future) == Ok(85) and Debounce.delay_of(past) == Ok(0)
}
expect {
    updated = Debounce.reschedule_if_armed(Debounce.arm(50, 25), 40)
    Debounce.deadline(updated) == Ok(90)
        and Debounce.is_idle(Debounce.reschedule_if_armed(Debounce.idle, 40))
}

expect {
    from_idle = Debounce.arm_earliest(Debounce.idle, 50, 30)
    sooner = Debounce.arm_earliest(from_idle, 55, 10)
    later_ignored = Debounce.arm_earliest(sooner, 60, 40)
    Debounce.deadline(from_idle) == Ok(80)
        and Debounce.deadline(sooner) == Ok(65)
        and Debounce.deadline(later_ignored) == Ok(65)
}
expect {
    from_idle = Debounce.arm_latest(Debounce.idle, 50, 30)
    sooner_ignored = Debounce.arm_latest(from_idle, 55, 10)
    later = Debounce.arm_latest(sooner_ignored, 60, 40)
    Debounce.deadline(from_idle) == Ok(80)
        and Debounce.deadline(sooner_ignored) == Ok(80)
        and Debounce.deadline(later) == Ok(100)
}
expect !Debounce.has_elapsed(Debounce.idle, 100, 0)
expect !Debounce.has_elapsed(Debounce.arm(50, 25), 40, 0)
expect Debounce.has_elapsed(Debounce.arm(50, 25), 65, 15)
expect !Debounce.has_elapsed(Debounce.arm(50, 25), 64, 15)

expect Debounce.remaining_or_zero(Debounce.idle, 100) == 0
expect Debounce.remaining_or_zero(Debounce.arm(50, 25), 60) == 15
expect Debounce.remaining_or_zero(Debounce.arm(50, 25), 75) == 0
expect Debounce.remaining_or_zero(Debounce.arm(50, 25), 90) == 0
expect !Debounce.is_overdue(Debounce.idle, 100)
expect !Debounce.is_overdue(Debounce.arm(50, 25), 75)
expect Debounce.is_overdue(Debounce.arm(50, 25), 76)
expect {
    restarted = Debounce.reset_clock(Debounce.arm(50, 25), 80)
    Debounce.started_at(restarted) == Ok(80)
        and Debounce.delay_of(restarted) == Ok(25)
        and Debounce.deadline(restarted) == Ok(105)
        and Debounce.is_idle(Debounce.reset_clock(Debounce.idle, 80))
}
expect {
    shifted = Debounce.shift_start(Debounce.arm(50, 25), 15)
    saturated = Debounce.shift_start(Debounce.arm(18446744073709551610, 5), 20)
    Debounce.started_at(shifted) == Ok(65)
        and Debounce.delay_of(shifted) == Ok(25)
        and Debounce.started_at(saturated) == Ok(18446744073709551615)
        and Debounce.is_idle(Debounce.shift_start(Debounce.idle, 15))
}
expect {
    raised = Debounce.floor_deadline(Debounce.arm(50, 20), 90)
    unchanged = Debounce.floor_deadline(Debounce.arm(50, 60), 90)
    past = Debounce.floor_deadline(Debounce.arm(50, 20), 40)
    Debounce.deadline(raised) == Ok(90)
        and Debounce.deadline(unchanged) == Ok(110)
        and Debounce.deadline(past) == Ok(70)
        and Debounce.is_idle(Debounce.floor_deadline(Debounce.idle, 90))
}
expect Debounce.elapsed_or_zero(Debounce.idle, 100) == 0
expect Debounce.elapsed_or_zero(Debounce.arm(50, 25), 40) == 0
expect Debounce.elapsed_or_zero(Debounce.arm(50, 25), 65) == 15
expect Debounce.overdue_or_zero(Debounce.idle, 100) == 0
expect Debounce.overdue_or_zero(Debounce.arm(50, 25), 75) == 0
expect Debounce.overdue_or_zero(Debounce.arm(50, 25), 90) == 15
expect {
    armed = Debounce.arm(50, 25)
    still_armed = Debounce.cancel_if_due(armed, 74)
    cancelled = Debounce.cancel_if_due(armed, 75)
    Debounce.is_armed(still_armed)
        and Debounce.is_idle(cancelled)
        and Debounce.is_idle(Debounce.cancel_if_due(Debounce.idle, 100))
}
