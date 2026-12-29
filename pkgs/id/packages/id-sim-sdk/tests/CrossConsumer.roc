import sim.Fixed
import sim.Kinematics

CrossConsumer := {}.{}

axes : I32, I32 -> Kinematics.Vec2
axes = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

cross_raw : I32, I32, I32, I32 -> Try(I32, [Overflow])
cross_raw = |ax, ay, bx, by| match Kinematics.cross(axes(ax, ay), axes(bx, by)) {
    Ok(value) => Ok(Fixed.to_raw(value))
    Err(Overflow) => Err(Overflow)
}

expect cross_raw(65536, 0, 0, 65536) == Ok(65536) and
    cross_raw(0, 65536, 65536, 0) == Ok(-65536)

# Two fractional products combine before narrowing. Swapping arguments flips sign.
expect cross_raw(200, 200, -200, 200) == Ok(1) and
    cross_raw(-200, 200, 200, 200) == Ok(-1)

expect cross_raw(2147483647, -2147483648, 2147483647, -2147483648) == Ok(0)
expect cross_raw(-2147483648, -2147483648, -2147483648, 2147483647) == Err(Overflow)

expect cross_raw(2147483647, -1, 65535, 65536) == Ok(2147483647)
expect cross_raw(2147483647, -1, 65536, 65536) == Err(Overflow)
expect cross_raw(-2147483648, 1, 65535, 65536) == Ok(-2147483648)
expect cross_raw(-2147483648, 1, 65536, 65536) == Err(Overflow)
