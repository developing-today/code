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

nearest_is : Kinematics.Vec2, Kinematics.Vec2, Kinematics.Vec2, I32, I32 -> Bool
nearest_is = |p, lower, upper, wanted_x, wanted_y| match Kinematics.nearest_box_point(p, lower, upper) {
    Ok(near) => Fixed.to_raw(near.x) == wanted_x and Fixed.to_raw(near.y) == wanted_y
    Err(_) => Bool.False
}

expect nearest_is(point(-20, 24), point(-7, 2), point(11, 19), -7, 19)
expect nearest_is(point(3, 8), point(-7, 2), point(11, 19), 3, 8)
expect nearest_is(point(-2147483648, 2147483647), point(9, -7), point(9, -7), 9, -7)
expect match Kinematics.nearest_box_point(point(0, 0), point(-7, 19), point(11, 2)) {
    Err(InvalidBounds) => Bool.True
    Ok(_) => Bool.False
}

expect match Kinematics.box_intersection(point(-2147483648, -8), point(5, 2147483647), point(-3, -2147483648), point(2147483647, 9)) {
    Ok(Intersection(region)) => Fixed.to_raw(region.lower.x) == -3 and Fixed.to_raw(region.lower.y) == -8 and
        Fixed.to_raw(region.upper.x) == 5 and Fixed.to_raw(region.upper.y) == 9
    _ => Bool.False
}

expect match Kinematics.box_intersection(point(0, 0), point(4, 3), point(4, 3), point(8, 9)) {
    Ok(Intersection(region)) => Fixed.to_raw(region.lower.x) == 4 and Fixed.to_raw(region.upper.x) == 4 and
        Fixed.to_raw(region.lower.y) == 3 and Fixed.to_raw(region.upper.y) == 3
    _ => Bool.False
}

expect match (Kinematics.box_intersection(point(0, 0), point(2, 2), point(3, 0), point(4, 2)),
    Kinematics.box_intersection(point(2, 0), point(0, 2), point(3, 0), point(4, 2))) {
    (Ok(Disjoint), Err(InvalidBounds)) => Bool.True
    _ => Bool.False
}

expect Kinematics.box_contains_point(point(7, 0), point(-9, -8), point(9, 8)) == Ok(Bool.True)
expect Kinematics.box_contains_point(point(-9, 8), point(-9, -8), point(9, 8)) == Ok(Bool.True)
expect Kinematics.box_contains_point(point(-10, 8), point(-9, -8), point(9, 8)) == Ok(Bool.False)
expect Kinematics.box_contains_point(point(3, -5), point(3, -5), point(3, -5)) == Ok(Bool.True)
expect Kinematics.box_contains_point(point(2147483647, -2147483648), point(-2147483648, -2147483648), point(2147483647, 2147483647)) == Ok(Bool.True)
expect Kinematics.box_contains_point(point(0, 0), point(-2, 5), point(2, 4)) == Err(InvalidBounds)
