import sim.Fixed
import sim.Kinematics

RadiusConsumer := {}.{}

point : I32, I32 -> Kinematics.Vec2
point = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

within : I32, I32, I32, I32, I32 -> Try(Bool, [NegativeRadius])
within = |ax, ay, bx, by, radius|
    Kinematics.within_radius(point(ax, ay), point(bx, by), Fixed.from_raw(radius))

expect within(0, 0, 3, 4, 5) == Ok(Bool.True)
expect within(-3, -4, 0, 0, 5) == Ok(Bool.True)
expect within(0, 0, 4, 4, 5) == Ok(Bool.False)
expect within(0, 0, 5, 1, 5) == Ok(Bool.False)
expect within(-2147483648, 0, -1, 0, 2147483647) == Ok(Bool.True)
expect within(-2147483648, -2147483648, 2147483647, 2147483647, 2147483647) == Ok(Bool.False)
expect within(-1, 9, -1, 9, 0) == Ok(Bool.True) and within(-1, 9, 0, 9, 0) == Ok(Bool.False)
expect within(0, 0, 0, 0, -1) == Err(NegativeRadius)

within_l1 : I32, I32, I32, I32, I32 -> Try(Bool, [NegativeRadius])
within_l1 = |ax, ay, bx, by, radius|
    Kinematics.within_manhattan_radius(point(ax, ay), point(bx, by), Fixed.from_raw(radius))

expect within_l1(0, 0, 3, 4, 7) == Ok(Bool.True)
expect within_l1(0, 0, 3, 4, 6) == Ok(Bool.False)
expect within_l1(-3, 4, 0, 0, 7) == Ok(Bool.True)
expect within_l1(-2147483648, 0, -1, 0, 2147483647) == Ok(Bool.True)
expect within_l1(-2147483648, -2147483648, 2147483647, 2147483647, 2147483647) == Ok(Bool.False)
expect within_l1(0, 0, 0, 0, -1) == Err(NegativeRadius)

within_linf : I32, I32, I32, I32, I32 -> Try(Bool, [NegativeRadius])
within_linf = |ax, ay, bx, by, radius|
    Kinematics.within_chebyshev_radius(point(ax, ay), point(bx, by), Fixed.from_raw(radius))

expect within_linf(0, 0, 4, 4, 4) == Ok(Bool.True)
expect within_linf(0, 0, 4, 4, 3) == Ok(Bool.False)
expect within_linf(5, -6, 1, -2, 4) == Ok(Bool.True)
expect within_linf(0, 0, 1, -5, 4) == Ok(Bool.False)
expect within_linf(0, 0, 0, 0, 0) == Ok(Bool.True)
expect within_linf(0, 0, 0, 0, -1) == Err(NegativeRadius)
expect within_linf(-2147483648, 0, -1, 0, 2147483647) == Ok(Bool.True)
expect within_linf(-2147483648, 0, 2147483647, 0, 2147483647) == Ok(Bool.False)
