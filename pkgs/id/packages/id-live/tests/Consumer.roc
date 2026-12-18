import live.Controls
import live.Frame
import live.Sequence
import live.Interpolate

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
