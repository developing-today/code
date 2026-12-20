import live.Controls
import live.Frame
import live.Sequence
import live.Interpolate
import live.Seed
import live.TickLoop

Consumer := {}.{}

# Oracle: stable wire-format bits. Opposite directions cancel on each axis.
expect Controls.left == 1 and Controls.right == 2 and Controls.up == 4 and Controls.down == 8
expect Controls.primary == 16 and Controls.secondary == 32 and Controls.auxiliary == 64 and Controls.menu == 128
expect Controls.axis(5).x == -1 and Controls.axis(5).y == -1
expect Controls.axis(10).x == 1 and Controls.axis(10).y == 1
expect Controls.axis(255).x == 0 and Controls.axis(255).y == 0
expect Controls.axis(7).x == 0 and Controls.axis(7).y == -1
expect !Controls.valid(256) and Controls.valid(255)
expect !Controls.is_down(255, 0) and !Controls.is_down(255, 3) and !Controls.is_down(256, 1)

# Oracle: a press and release between ticks both survive until exactly one simulation step.
expect {
    movement = Controls.press(Controls.initial, Controls.up)
    tapped = Controls.press(movement, Controls.primary)
    lifted = Controls.release(tapped, Controls.primary)
    tick = Controls.consume(lifted)
    same = Controls.press(tick, Controls.up)
    lifted.held == 4 and lifted.pressed == 20 and lifted.released == 16 and
        tick.held == 4 and tick.pressed == 0 and tick.released == 0 and
        same.held == 4 and same.pressed == 0 and same.released == 0
}

# Oracle: a state snapshot can release some buttons and press others simultaneously.
expect {
    old = Controls.consume(Controls.sample(Controls.initial, 21))
    changed = Controls.sample(old, 148)
    bad = Controls.sample(changed, 1024)
    blurred = Controls.blur(bad)
    changed.held == 148 and changed.pressed == 128 and changed.released == 1 and
        bad.held == 148 and bad.pressed == 128 and bad.released == 1 and
        blurred.held == 0 and blurred.pressed == 0 and blurred.released == 149
}

# Oracle: re-presses before consume cannot add the same bit to either edge mask twice.
expect {
    once = Controls.sample(Controls.initial, 255)
    twice = Controls.sample(Controls.sample(once, 0), 255)
    final = Controls.sample(twice, 0)
    final.held == 0 and final.pressed == 255 and final.released == 255
}

# Oracle: sixteen 16 ms frames at 60 Hz total 15 ticks, with 360 thousandths carried.
accumulate : U64, U64, U64 -> Bool
accumulate = |frames, ticks, carry| {
    if frames == 0 { ticks == 15 and carry == 360 }
    else {
        match Frame.advance(60, 4, carry, 16) {
            Err(_) => Bool.False
            Ok(part) => part.dropped == 0 and accumulate(frames - 1, ticks + part.steps, part.carry)
        }
    }
}
expect accumulate(16, 0, 0)
expect match Frame.advance(1000, 0, 999, 18446744073709551615) {
    Ok(batch) => batch.steps == 0 and batch.dropped == 18446744073709551615 and batch.carry == 999
    Err(_) => Bool.False
}
expect match Frame.advance(0, 4, 0, 10) {
    Err(InvalidRate) => Bool.True
    _ => Bool.False
}
expect match Frame.advance(60, 4, 1000, 10) {
    Err(InvalidCarry) => Bool.True
    _ => Bool.False
}

# Oracle: independently paced clocks. A stall coalesces network sends into one current snapshot.
expect match Frame.plan(Frame.start(100), 117, 60, 20, 4) {
    Err(_) => Bool.False
    Ok(first) => match Frame.plan(first.clock, 350, 60, 20, 4) {
        Err(_) => Bool.False
        Ok(last) => first.steps == 1 and !first.publish and first.clock.simulation == 20 and
            last.steps == 4 and last.dropped == 10 and last.publish and last.skipped == 4 and
            last.clock.simulation == 0 and last.clock.publication == 0
    }
}
expect match Frame.plan(Frame.start(200), 199, 60, 20, 4) {
    Err(ReversedTime) => Bool.True
    _ => Bool.False
}
expect match Frame.plan(Frame.start(100), 220, 60, 1001, 4) {
    Err(InvalidRate) => Bool.True
    _ => Bool.False
}

# Oracle: freshness uses the forward half of a 16-bit ring per stream.
expect Sequence.newer(65535, 0) and !Sequence.newer(0, 65535)
expect Sequence.newer(0, 32767) and !Sequence.newer(0, 32768) and !Sequence.newer(32768, 0)
expect !Sequence.newer(7, 7) and !Sequence.newer(65536, 0)
expect Sequence.next(65535) == Ok(0)
expect Sequence.next(65536) == Err(OutOfRange)
expect {
    bad = Sequence.receive(Sequence.initial, 65536)
    first = Sequence.receive(bad.state, 65534)
    after = Sequence.receive(first.state, 1)
    old = Sequence.receive(after.state, 65535)
    duplicate = Sequence.receive(old.state, 1)
    !bad.accepted and !bad.state.known and first.accepted and first.missed == 0 and
        after.accepted and after.missed == 2 and !old.accepted and !duplicate.accepted and
        duplicate.state.latest == 1
}

# Oracle: the timeline waits one interpolation interval, then freezes on the latest entry.
expect Interpolate.playhead(1040, 12, 40) == 1012
expect Interpolate.playhead(1040, 60, 40) == 1040
expect Interpolate.playhead(20, 0, 40) == 0
expect Interpolate.phase(1000, 1040, 1012) == Ok(300)
expect Interpolate.phase(20, 20, 20) == Err(Unordered)
expect Interpolate.phase(21, 20, 21) == Err(Unordered)
expect Interpolate.phase(1, 10, 0) == Ok(0)
expect Interpolate.phase(1, 10, 11) == Ok(1000)
expect Interpolate.phase(0, 18446744073709551615, 9223372036854775807) == Ok(499)
expect Interpolate.phase(0, 18446744073709551615, 9223372036854775808) == Ok(500)
expect Interpolate.blend(20, 10, 300) == 17
expect Interpolate.blend(0, 18446744073709551615, 500) == 9223372036854775807
expect Interpolate.blend(123, 555, 1001) == 555
expect Interpolate.wrapped(100, 98, 2, 500) == Ok(0)
expect Interpolate.wrapped(100, 2, 98, 750) == Ok(99)
expect Interpolate.wrapped(100, 0, 50, 500) == Ok(25)
expect Interpolate.wrapped(0, 0, 0, 100) == Err(Outside)

## These literal witnesses use unbounded integer floor(1000 * elapsed / span)
## and exercise both sides of the U64 multiplication and phase transitions.
expect {
    cases = [
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709550.U64, expected: 0.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709551.U64, expected: 0.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709552.U64, expected: 1.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709551.U64, expected: 0.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709552.U64, expected: 1.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18446744073709553.U64, expected: 1.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 313594649253062377.U64, expected: 16.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 313594649253062378.U64, expected: 17.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 313594649253062379.U64, expected: 17.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 6142765776545280687.U64, expected: 332.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 6142765776545280688.U64, expected: 333.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 6142765776545280689.U64, expected: 333.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 9241818780928485359.U64, expected: 500.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 9241818780928485360.U64, expected: 501.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 9241818780928485361.U64, expected: 501.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18428297329635842063.U64, expected: 998.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18428297329635842064.U64, expected: 999.U64 },
        { older: 0.U64, newer: 18446744073709551615.U64, target: 18428297329635842065.U64, expected: 999.U64 },
        { older: 1234567.U64, newer: 18446744073709551615.U64, target: 6142765776546104143.U64, expected: 332.U64 },
        { older: 1234567.U64, newer: 18446744073709551615.U64, target: 6142765776546104144.U64, expected: 333.U64 },
        { older: 1234567.U64, newer: 18446744073709551615.U64, target: 12931167595670764817.U64, expected: 700.U64 },
        { older: 1234567.U64, newer: 18446744073709551615.U64, target: 12931167595670764818.U64, expected: 701.U64 },
    ]
    List.all(cases, |sample|
        Interpolate.phase(sample.older, sample.newer, sample.target) == Ok(sample.expected))
}

# Oracle: Seed is deterministic across repeated runs, distinguishes splits, and round-trips JSON totals.
expect {
    s0 = Seed.from_u64(0)
    s1 = Seed.next_u64(s0)
    s2 = Seed.next_u64(s1.seed)
    again = Seed.next_u64(Seed.from_u64(0))
    child_a = Seed.split(s1.seed, 1)
    child_b = Seed.split(s1.seed, 2)
    decoded = Seed.decode_json(Seed.encode_json(s2.seed))
    s0.initial == 0 and
        s1.value == again.value and
        s1.value != s2.value and
        s2.seed.draws == 2 and
        child_a.initial != child_b.initial and
        decoded == Ok(s2.seed)
}

expect match Seed.bounded(Seed.from_u64(42), 0) {
    Err(EmptyRange) => Bool.True
    Ok(_) => Bool.False
}

expect match Seed.bounded(Seed.from_u64(42), 7) {
    Ok(drawn) => drawn.value < 7 and drawn.seed.draws == 1
    Err(_) => Bool.False
}

expect match (
    Seed.decode_json("{\"initial\":1,\"current\":0,\"draws\":0}"),
    Seed.decode_json("{\"initial\":01,\"current\":2,\"draws\":0}"),
    Seed.decode_json("{\"initial\":1,\"current\":2}"),
    Seed.decode_json("bad"),
) {
    (Err(InvalidSeed), Err(InvalidSeed), Err(InvalidSeed), Err(InvalidSeed)) => Bool.True
    _ => Bool.False
}

# Oracle: TickLoop enforces Playing vs Paused vs Ended invariants, preserves rev on restart,
# and marks next_tick_assisted only after step_next_tick.
expect {
    s0 = TickLoop.start(99, Bool.False)
    play_ok = match TickLoop.step_play(s0) {
        Ok(s1) =>
            s1.tick == 1 and s1.seq == 1 and !s1.next_tick_assisted and
            TickLoop.step_mode_label(s1.last_step_mode) == "play"
        Err(_) => Bool.False
    }
    no_next_while_playing = match TickLoop.step_next_tick(s0) {
        Err(WrongRunMode) => Bool.True
        Ok(_) => Bool.False
    }
    paused_flow = match TickLoop.pause(s0) {
        Ok(p0) => {
            no_play_while_paused = match TickLoop.step_play(p0) {
                Err(WrongRunMode) => Bool.True
                Ok(_) => Bool.False
            }
            step_ok = match TickLoop.step_next_tick(p0) {
                Ok(p1) =>
                    TickLoop.is_paused(p1) and
                    p1.tick == 1 and
                    p1.next_tick_assisted and
                    TickLoop.step_mode_label(p1.last_step_mode) == "next_tick" and
                    match TickLoop.apply_settings(p1) {
                        Ok(p2) =>
                            p2.rev == 1 and p2.adjusted and
                            match TickLoop.restart(p2, 1234) {
                                Ok(r0) =>
                                    r0.tick == 0 and
                                    r0.round == 2 and
                                    r0.rev == 1 and
                                    r0.seed.initial == 1234 and
                                    !TickLoop.is_paused(r0) and
                                    match TickLoop.end(TickLoop.mark_offline(r0)) {
                                        Ok(done) =>
                                            done.offline and
                                            TickLoop.run_mode_label(done.run_mode) == "ended" and
                                            TickLoop.pause(done) == Err(AlreadyEnded) and
                                            TickLoop.step_next_tick(done) == Err(WrongRunMode) and
                                            TickLoop.restart(done, 5) == Err(AlreadyEnded)
                                        Err(_) => Bool.False
                                    }
                                Err(_) => Bool.False
                            }
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
            no_play_while_paused and step_ok
        }
        Err(_) => Bool.False
    }
    play_ok and no_next_while_playing and paused_flow and
        Str.contains(TickLoop.encode_state_json(s0), "\"run_schema\":\"id.run/v1\"") and
        Str.contains(TickLoop.encode_event_json(s0, "start"), "\"kind\":\"start\"")
}

# Oracle (PBT): 120 seeded iterations verify Seed determinism, bounded range, split distinctness, and JSON round-trip.
seed_pbt_loop : Seed.State, U64 -> Bool
seed_pbt_loop = |state, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        step = Seed.next_u64(state)
        bound = (step.value % 97) + 1
        bounded_ok = match Seed.bounded(state, bound) {
            Ok(drawn) => drawn.value < bound and drawn.seed.draws == state.draws + 1
            Err(_) => Bool.False
        }
        split_a = Seed.split(step.seed, bound)
        split_b = Seed.split(step.seed, bound + 1)
        round_trip = Seed.decode_json(Seed.encode_json(step.seed)) == Ok(step.seed)
        if step.seed.draws == state.draws + 1 and step.value != 0 and
            split_a.initial != split_b.initial and bounded_ok and round_trip {
            seed_pbt_loop(step.seed, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect seed_pbt_loop(Seed.from_u64(1337), 120)

# Oracle (MBT): 120 pseudo-random transitions verify TickLoop against an explicit state-machine reference model.
LoopOracle : {
    mode : TickLoop.RunMode,
    last_step : TickLoop.StepMode,
    tick : U64,
    seq : U64,
    round : U64,
    rev : U64,
    assisted : Bool,
    adjusted : Bool,
    offline : Bool,
    initial_seed : U64,
}

tickloop_matches_oracle : TickLoop.State, LoopOracle -> Bool
tickloop_matches_oracle = |actual, model| {
    actual.run_mode == model.mode and
        actual.last_step_mode == model.last_step and
        actual.tick == model.tick and
        actual.seq == model.seq and
        actual.round == model.round and
        actual.rev == model.rev and
        actual.next_tick_assisted == model.assisted and
        actual.adjusted == model.adjusted and
        actual.offline == model.offline and
        actual.seed.initial == model.initial_seed and
        Str.contains(TickLoop.encode_state_json(actual), "\"run_schema\":\"id.run/v1\"") and
        Str.contains(TickLoop.encode_event_json(actual, "tick"), "\"tick\":${U64.to_str(model.tick)}")
}

tickloop_mbt_loop : TickLoop.State, LoopOracle, Seed.State, U64 -> Bool
tickloop_mbt_loop = |state, model, rng, remaining| {
    if remaining == 0 {
        tickloop_matches_oracle(state, model)
    } else {
        draw = Seed.next_u64(rng)
        op = if remaining <= 12 and model.mode != Ended {
            draw.value % 8
        } else {
            draw.value % 7
        }
        step_res : Try({ state : TickLoop.State, model : LoopOracle }, [Mismatch])
        step_res = match op {
            0 => match (TickLoop.pause(state), model.mode) {
                (Ok(ns), Playing) => Ok({ state: ns, model: { ..model, mode: Paused, seq: model.seq + 1 } })
                (Err(AlreadyPaused), Paused) => Ok({ state, model })
                (Err(AlreadyEnded), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            1 => match (TickLoop.resume(state), model.mode) {
                (Ok(ns), Paused) => Ok({ state: ns, model: { ..model, mode: Playing, seq: model.seq + 1 } })
                (Err(NotPaused), Playing) => Ok({ state, model })
                (Err(AlreadyEnded), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            2 => match (TickLoop.step_play(state), model.mode) {
                (Ok(ns), Playing) => Ok({ state: ns, model: { ..model, last_step: Play, tick: model.tick + 1, seq: model.seq + 1 } })
                (Err(WrongRunMode), Paused) => Ok({ state, model })
                (Err(WrongRunMode), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            3 => match (TickLoop.step_next_tick(state), model.mode) {
                (Ok(ns), Paused) => Ok({ state: ns, model: { ..model, last_step: NextTick, tick: model.tick + 1, seq: model.seq + 1, assisted: Bool.True } })
                (Err(WrongRunMode), Playing) => Ok({ state, model })
                (Err(WrongRunMode), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            4 => match (TickLoop.apply_settings(state), model.mode) {
                (Ok(ns), Playing) => Ok({ state: ns, model: { ..model, seq: model.seq + 1, rev: model.rev + 1, adjusted: Bool.True } })
                (Ok(ns), Paused) => Ok({ state: ns, model: { ..model, seq: model.seq + 1, rev: model.rev + 1, adjusted: Bool.True } })
                (Err(AlreadyEnded), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
            5 => {
                ns = TickLoop.mark_offline(state)
                nm = if model.mode == Ended { model } else { { ..model, seq: model.seq + 1, offline: Bool.True } }
                Ok({ state: ns, model: nm })
            }
            6 => {
                next_seed = draw.value % 65536
                match (TickLoop.restart(state, next_seed), model.mode) {
                    (Ok(ns), Playing) => Ok({ state: ns, model: { ..model, mode: Playing, last_step: Init, tick: 0, seq: model.seq + 1, round: model.round + 1, adjusted: Bool.True, initial_seed: next_seed } })
                    (Ok(ns), Paused) => Ok({ state: ns, model: { ..model, mode: Playing, last_step: Init, tick: 0, seq: model.seq + 1, round: model.round + 1, adjusted: Bool.True, initial_seed: next_seed } })
                    (Err(AlreadyEnded), Ended) => Ok({ state, model })
                    _ => Err(Mismatch)
                }
            }
            _ => match (TickLoop.end(state), model.mode) {
                (Ok(ns), Playing) => Ok({ state: ns, model: { ..model, mode: Ended, seq: model.seq + 1 } })
                (Ok(ns), Paused) => Ok({ state: ns, model: { ..model, mode: Ended, seq: model.seq + 1 } })
                (Err(AlreadyEnded), Ended) => Ok({ state, model })
                _ => Err(Mismatch)
            }
        }
        match step_res {
            Err(_) => Bool.False
            Ok(next) =>
                if tickloop_matches_oracle(next.state, next.model) {
                    tickloop_mbt_loop(next.state, next.model, draw.seed, remaining - 1)
                } else {
                    Bool.False
                }
        }
    }
}

expect {
    init_state = TickLoop.start(42, Bool.False)
    init_model : LoopOracle
    init_model = {
        mode: Playing,
        last_step: Init,
        tick: 0,
        seq: 0,
        round: 1,
        rev: 0,
        assisted: Bool.False,
        adjusted: Bool.False,
        offline: Bool.False,
        initial_seed: 42,
    }
    tickloop_mbt_loop(init_state, init_model, Seed.from_u64(9001), 120)
}

# Oracle: TickLoop mode predicates, step guards, and unmodified provenance check.
expect {
    s0 = TickLoop.start(99, Bool.False)
    paused_ok = match TickLoop.pause(s0) {
        Err(_) => Bool.False
        Ok(s1) => match TickLoop.step_next_tick(s1) {
            Err(_) => Bool.False
            Ok(s2) => match TickLoop.end(s2) {
                Err(_) => Bool.False
                Ok(s3) =>
                    !TickLoop.is_playing(s1) and
                        TickLoop.is_paused(s1) and
                        !TickLoop.is_ended(s1) and
                        !TickLoop.can_step_play(s1) and
                        TickLoop.can_step_next_tick(s1) and
                        TickLoop.is_unmodified(s1) and
                        !TickLoop.is_unmodified(s2) and
                        TickLoop.is_ended(s3) and
                        !TickLoop.can_step_play(s3) and
                        !TickLoop.can_step_next_tick(s3)
            }
        }
    }
    TickLoop.is_playing(s0) and
        !TickLoop.is_paused(s0) and
        !TickLoop.is_ended(s0) and
        TickLoop.is_unmodified(s0) and
        TickLoop.can_step_play(s0) and
        !TickLoop.can_step_next_tick(s0) and
        paused_ok
}
