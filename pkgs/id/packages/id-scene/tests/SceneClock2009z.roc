import scene.Animation
import scene.StepClock

SceneClock2009z := {}.{}

# StepClock: overflow-safe advance, dropped-tick budgeting, backwards-clock guard, and period reconfiguration.
expect match (
    StepClock.advance(0, 4, 0, 100),
    StepClock.advance(16, 4, 16, 100),
    StepClock.advance(16, 3, 10, 70),
) {
    (Err(ZeroPeriod), Err(InvalidCarry), Ok(batch)) =>
        batch.steps == 3 and batch.dropped == 2 and batch.carry == 0
    _ => Bool.False
}

expect {
    c0 = StepClock.start_at(1000)
    match (
        StepClock.observe(16, 4, c0, 999),
        StepClock.observe(16, 4, c0, 1040),
    ) {
        (Err(TimeWentBackwards), Ok(obs)) =>
            obs.cursor.sampled_at == 1040
                and obs.cursor.carry == 8
                and obs.batch.steps == 2
                and obs.batch.dropped == 0
        _ => Bool.False
    }
}

expect match StepClock.create(500, 20, 4) {
    Ok(state0) => {
        state1 = StepClock.with_budget(state0, 8)
        match (StepClock.with_period(state1, 0), StepClock.with_period(state1, 10)) {
            (Err(ZeroPeriod), Ok(state2)) =>
                StepClock.is_playing(state0)
                    and !StepClock.is_paused(state0)
                    and StepClock.total_ticks(state0) == 0
                    and StepClock.play_ticks(state0) == 0
                    and !StepClock.next_tick_assisted(state0)
                    and StepClock.time_until_next_tick(state0) == 20
                    and StepClock.time_until_next_tick(state2) == 10
                    and StepClock.last_mode_label(Play) == "play"
                    and StepClock.last_mode_label(NextTick) == "next_tick"
            _ => Bool.False
        }
    }
    Err(_) => Bool.False
}

# Animation: Once/Loop/PingPong sampling, timed clips, total_duration overflow guards, and empty/zero errors.
expect match (
    Animation.sample(0, 10, Animation.Mode.Once, 0),
    Animation.sample(3, 0, Animation.Mode.Once, 0),
    Animation.sample(3, 10, Animation.Mode.Once, 25),
    Animation.sample(3, 10, Animation.Mode.Once, 30),
    Animation.sample(3, 10, Animation.Mode.Loop, 35),
    Animation.sample(4, 10, Animation.Mode.PingPong, 40),
) {
    (Err(EmptyClip), Err(ZeroDuration), Ok(mid), Ok(done), Ok(looped), Ok(bounce)) =>
        mid.frame == 2
            and !mid.finished
            and done.frame == 2
            and done.finished
            and looped.frame == 0
            and !looped.finished
            and bounce.frame == 2
            and !bounce.finished
    _ => Bool.False
}

expect match (
    Animation.total_duration(4, 10, Animation.Mode.PingPong),
    Animation.total_duration(1, 10, Animation.Mode.PingPong),
    Animation.timed_total([10, 25, 15]),
    Animation.timed_total([10, 0, 15]),
    Animation.sample_timed([10, 25, 15], Animation.TimedMode.Loop, 60),
    Animation.sample_timed([10, 25, 15], Animation.TimedMode.Once, 50),
) {
    (Ok(60), Ok(10), Ok(50), Err(ZeroDuration), Ok(wrapped), Ok(held)) =>
        wrapped.frame == 1
            and !wrapped.finished
            and held.frame == 2
            and held.finished
    _ => Bool.False
}
