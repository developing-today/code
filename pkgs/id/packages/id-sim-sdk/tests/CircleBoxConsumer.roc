import sim.Fixed
import sim.Kinematics

CircleBoxConsumer := {}.{}

point : I32, I32 -> Kinematics.Vec2
point = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

touches : I32, I32, I32, I32, I32, I32, I32 -> Try(Bool, [InvalidBounds, NegativeRadius])
touches = |x, y, radius, low_x, low_y, high_x, high_y|
    Kinematics.circle_intersects_box(point(x, y), Fixed.from_raw(radius), point(low_x, low_y), point(high_x, high_y))

expect touches(0, 0, 0, -10, -10, 10, 10) == Ok(Bool.True)
expect touches(0, 15, 5, -10, -10, 10, 10) == Ok(Bool.True)
expect touches(0, 16, 5, -10, -10, 10, 10) == Ok(Bool.False)
expect touches(13, 14, 5, -10, -10, 10, 10) == Ok(Bool.True)
expect touches(14, 14, 5, -10, -10, 10, 10) == Ok(Bool.False)
expect touches(-2147483648, 0, 2147483647, -1, 0, -1, 0) == Ok(Bool.True)
expect touches(-2147483648, 0, 2147483647, 2147483647, 0, 2147483647, 0) == Ok(Bool.False)
expect touches(0, 0, -1, 0, 2, 2, 1) == Err(InvalidBounds)
expect touches(0, 0, -1, 0, 0, 2, 2) == Err(NegativeRadius)

expect Kinematics.boxes_overlap(point(-10, -10), point(10, 10), point(10, 10), point(10, 10)) == Ok(Bool.True)
expect Kinematics.boxes_overlap(point(-10, -10), point(10, 10), point(-2, 11), point(2, 12)) == Ok(Bool.False)
expect Kinematics.boxes_overlap(point(-10, -10), point(10, 10), point(11, -2), point(12, 2)) == Ok(Bool.False)
expect Kinematics.boxes_overlap(point(-2147483648, -2147483648), point(2147483647, 2147483647), point(-2147483648, 2147483647), point(-2147483648, 2147483647)) == Ok(Bool.True)
expect Kinematics.boxes_overlap(point(0, 0), point(5, 5), point(3, 4), point(2, 9)) == Err(InvalidBounds)
expect Kinematics.boxes_overlap(point(0, 2), point(5, 1), point(0, 0), point(5, 5)) == Err(InvalidBounds)
