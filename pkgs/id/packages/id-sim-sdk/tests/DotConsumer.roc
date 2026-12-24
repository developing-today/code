import sim.Fixed
import sim.Kinematics

DotConsumer := {}.{}

axes : I32, I32 -> Kinematics.Vec2
axes = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

product : I32, I32, I32, I32 -> Try(I32, [Overflow])
product = |ax, ay, bx, by| match Kinematics.dot(axes(ax, ay), axes(bx, by)) {
    Ok(value) => Ok(Fixed.to_raw(value))
    Err(Overflow) => Err(Overflow)
}

# Two sub-unit products give one raw output unit only if rounded after summing.
expect product(200, 200, 200, 200) == Ok(1)
expect product(200, 200, -200, -200) == Ok(-1)

# Each product alone would be out of range, but they cancel exactly.
expect product(2147483647, 2147483647, 2147483647, -2147483647) == Ok(0) and
    product(2147483647, -2147483647, 2147483647, 2147483647) == Ok(0)

expect product(2147483647, 1, 65536, 65535) == Ok(2147483647)
expect product(2147483647, 1, 65536, 65536) == Err(Overflow)
expect product(-2147483648, -1, 65536, 65535) == Ok(-2147483648)
expect product(-2147483648, -1, 65536, 65536) == Err(Overflow)

# Positive sum is 2^63 in product units and must be rejected before adding.
expect product(-2147483648, -2147483648, -2147483648, -2147483648) == Err(Overflow)
