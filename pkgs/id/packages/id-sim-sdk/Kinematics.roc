import Fixed

## Deterministic 2D motion with caller-supplied duration and acceleration.
Kinematics := {}.{
    Vec2 := { x : Fixed, y : Fixed }.{}
    Body := { position : Vec2, velocity : Vec2 }.{}

    ## Additive identity vector (0, 0) in Q16.16.
    zero : Vec2
    zero = { x: Fixed.from_raw(0), y: Fixed.from_raw(0) }

    ## Construct a 2D Q16.16 vector from x and y components.
    vec2 : Fixed, Fixed -> Vec2
    vec2 = |x, y| { x, y }

    ## Construct a kinematic body from position and velocity vectors.
    body : Vec2, Vec2 -> Body
    body = |position, velocity| { position, velocity }

    ## Construct a kinematic body at rest (zero velocity) at the given position.
    stationary : Vec2 -> Body
    stationary = |position| { position, velocity: zero }

    ## Return Bool.True iff both components of the vector are exactly zero.
    is_zero : Vec2 -> Bool
    is_zero = |vector| Fixed.to_raw(vector.x) == 0 and Fixed.to_raw(vector.y) == 0

    ## Checked Euclidean speed (magnitude of velocity) for a kinematic body.
    speed : Body -> Try(Fixed, [Overflow])
    speed = |b| magnitude(b.velocity)

    ## Checked Euclidean distance between two Q16.16 points.
    distance : Vec2, Vec2 -> Try(Fixed, [Overflow])
    distance = |left, right| match sub(left, right) {
        Err(Overflow) => Err(Overflow)
        Ok(delta) => magnitude(delta)
    }

    ## Return Bool.True iff lower <= upper on both axes (valid non-inverted box).
    box_is_valid : Vec2, Vec2 -> Bool
    box_is_valid = |lower, upper|
        Fixed.to_raw(lower.x) <= Fixed.to_raw(upper.x)
            and Fixed.to_raw(lower.y) <= Fixed.to_raw(upper.y)

    ## Checked component-wise vector addition in Q16.16.
    add : Vec2, Vec2 -> Try(Vec2, [Overflow])
    add = |left, right| match Fixed.add(left.x, right.x) {
        Err(Overflow) => Err(Overflow)
        Ok(x) => match Fixed.add(left.y, right.y) {
            Err(Overflow) => Err(Overflow)
            Ok(y) => Ok({ x, y })
        }
    }

    ## Checked component-wise vector subtraction in Q16.16.
    sub : Vec2, Vec2 -> Try(Vec2, [Overflow])
    sub = |left, right| match Fixed.sub(left.x, right.x) {
        Err(Overflow) => Err(Overflow)
        Ok(x) => match Fixed.sub(left.y, right.y) {
            Err(Overflow) => Err(Overflow)
            Ok(y) => Ok({ x, y })
        }
    }

    ## Checked component-wise vector negation in Q16.16.
    negate : Vec2 -> Try(Vec2, [Overflow])
    negate = |vector| match Fixed.negate(vector.x) {
        Err(Overflow) => Err(Overflow)
        Ok(x) => match Fixed.negate(vector.y) {
            Err(Overflow) => Err(Overflow)
            Ok(y) => Ok({ x, y })
        }
    }

    ## Checked scalar multiplication in Q16.16, truncating each axis toward zero.
    scale : Vec2, Fixed -> Try(Vec2, [Overflow])
    scale = |vector, factor| match Fixed.mul(vector.x, factor) {
        Err(Overflow) => Err(Overflow)
        Ok(x) => match Fixed.mul(vector.y, factor) {
            Err(Overflow) => Err(Overflow)
            Ok(y) => Ok({ x, y })
        }
    }

    ## Euclidean vector magnitude in Q16.16; checked without narrowing the squares.
    magnitude : Vec2 -> Try(Fixed, [Overflow])
    magnitude = |vector| Fixed.hypot(vector.x, vector.y)

    ## Dot product rounded toward zero once after summing both products.
    dot : Vec2, Vec2 -> Try(Fixed, [Overflow])
    dot = |left, right| Fixed.sum_products(left.x, right.x, left.y, right.y)

    ## Signed 2D cross product, left.x*right.y - left.y*right.x.
    ## Positive means a counterclockwise turn in a y-up coordinate system.
    cross : Vec2, Vec2 -> Try(Fixed, [Overflow])
    cross = |left, right| Fixed.difference_products(left.x, right.y, left.y, right.x)

    ## Interpolate between two vectors using a fraction in [0, 1].
    ## Weighted products combine before one truncation per axis, so even
    ## opposite extreme endpoints do not overflow during subtraction.
    lerp : Vec2, Vec2, Fixed -> Try(Vec2, [InvalidFraction, Overflow])
    lerp = |start, finish, fraction| {
        raw = Fixed.to_raw(fraction)
        if raw < 0 or raw > 65536 {
            Err(InvalidFraction)
        } else {
            left_weight = Fixed.from_raw(65536 - raw)
            match Fixed.sum_products(start.x, left_weight, finish.x, fraction) {
                Err(Overflow) => Err(Overflow)
                Ok(x) => match Fixed.sum_products(start.y, left_weight, finish.y, fraction) {
                    Err(Overflow) => Err(Overflow)
                    Ok(y) => Ok({ x, y })
                }
            }
        }
    }

    ## Test an inclusive radius without flooring a distance or narrowing
    ## the difference between opposite signed endpoints. Reject an axis
    ## beyond the radius before squaring, so each square fits in I64.
    within_radius : Vec2, Vec2, Fixed -> Try(Bool, [NegativeRadius])
    within_radius = |left, right, radius| {
        limit = I32.to_i64(Fixed.to_raw(radius))
        if limit < 0 {
            Err(NegativeRadius)
        } else {
            dx = I32.to_i64(Fixed.to_raw(left.x)) - I32.to_i64(Fixed.to_raw(right.x))
            dy = I32.to_i64(Fixed.to_raw(left.y)) - I32.to_i64(Fixed.to_raw(right.y))
            low = 0 - limit
            if dx < low or dx > limit or dy < low or dy > limit {
                Ok(Bool.False)
            } else {
                Ok(dx * dx <= limit * limit - dy * dy)
            }
        }
    }

    ## Inclusive L1 radius for orthogonal movement. Widen before
    ## subtracting so the two maximum raw distances still fit in I64.
    within_manhattan_radius : Vec2, Vec2, Fixed -> Try(Bool, [NegativeRadius])
    within_manhattan_radius = |left, right, radius| {
        limit = I32.to_i64(Fixed.to_raw(radius))
        if limit < 0 {
            Err(NegativeRadius)
        } else {
            dx = I32.to_i64(Fixed.to_raw(left.x)) - I32.to_i64(Fixed.to_raw(right.x))
            dy = I32.to_i64(Fixed.to_raw(left.y)) - I32.to_i64(Fixed.to_raw(right.y))
            x_distance = if dx < 0 { 0 - dx } else { dx }
            y_distance = if dy < 0 { 0 - dy } else { dy }
            Ok(x_distance + y_distance <= limit)
        }
    }

    ## Inclusive L-infinity radius: diagonals cost one step on an
    ## eight-direction grid with equal move costs. This ignores obstacles.
    within_chebyshev_radius : Vec2, Vec2, Fixed -> Try(Bool, [NegativeRadius])
    within_chebyshev_radius = |left, right, radius| {
        limit = I32.to_i64(Fixed.to_raw(radius))
        if limit < 0 {
            Err(NegativeRadius)
        } else {
            dx = I32.to_i64(Fixed.to_raw(left.x)) - I32.to_i64(Fixed.to_raw(right.x))
            dy = I32.to_i64(Fixed.to_raw(left.y)) - I32.to_i64(Fixed.to_raw(right.y))
            Ok(dx >= 0 - limit and dx <= limit and dy >= 0 - limit and dy <= limit)
        }
    }

    ## Inclusive intersection of two axis-aligned closed boxes.
    ## Degenerate boxes are valid; inverted bounds are not normalized.
    ## Compare Q16.16 endpoints directly, without subtracting extremes.
    boxes_overlap : Vec2, Vec2, Vec2, Vec2 -> Try(Bool, [InvalidBounds])
    boxes_overlap = |a_lower, a_upper, b_lower, b_upper| {
        ax0 = Fixed.to_raw(a_lower.x)
        ax1 = Fixed.to_raw(a_upper.x)
        ay0 = Fixed.to_raw(a_lower.y)
        ay1 = Fixed.to_raw(a_upper.y)
        bx0 = Fixed.to_raw(b_lower.x)
        bx1 = Fixed.to_raw(b_upper.x)
        by0 = Fixed.to_raw(b_lower.y)
        by1 = Fixed.to_raw(b_upper.y)
        if ax0 > ax1 or ay0 > ay1 or bx0 > bx1 or by0 > by1 {
            Err(InvalidBounds)
        } else {
            Ok(ax0 <= bx1 and bx0 <= ax1 and ay0 <= by1 and by0 <= ay1)
        }
    }

    ## Return the exact overlap rectangle. Closed boxes may touch on an
    ## edge or at a single point. Select endpoints without arithmetic.
    box_intersection : Vec2, Vec2, Vec2, Vec2 -> Try([Disjoint, Intersection({ lower : Vec2, upper : Vec2 })], [InvalidBounds])
    box_intersection = |a_lower, a_upper, b_lower, b_upper| match boxes_overlap(a_lower, a_upper, b_lower, b_upper) {
        Err(InvalidBounds) => Err(InvalidBounds)
        Ok(Bool.False) => Ok(Disjoint)
        Ok(Bool.True) =>
            Ok(Intersection({
                lower: {
                    x: if Fixed.to_raw(a_lower.x) >= Fixed.to_raw(b_lower.x) { a_lower.x } else { b_lower.x },
                    y: if Fixed.to_raw(a_lower.y) >= Fixed.to_raw(b_lower.y) { a_lower.y } else { b_lower.y },
                },
                upper: {
                    x: if Fixed.to_raw(a_upper.x) <= Fixed.to_raw(b_upper.x) { a_upper.x } else { b_upper.x },
                    y: if Fixed.to_raw(a_upper.y) <= Fixed.to_raw(b_upper.y) { a_upper.y } else { b_upper.y },
                },
            }))
    }

    ## Smallest closed axis-aligned box containing both input boxes.
    ## This is an enclosure, not an intersection or a collision decision.
    ## Select input endpoints directly, including at fixed-point extremes.
    box_enclosure : Vec2, Vec2, Vec2, Vec2 -> Try({ lower : Vec2, upper : Vec2 }, [InvalidBounds])
    box_enclosure = |a_lower, a_upper, b_lower, b_upper| match boxes_overlap(a_lower, a_upper, b_lower, b_upper) {
        Err(InvalidBounds) => Err(InvalidBounds)
        Ok(_) => Ok({
            lower: {
                x: if Fixed.to_raw(a_lower.x) <= Fixed.to_raw(b_lower.x) { a_lower.x } else { b_lower.x },
                y: if Fixed.to_raw(a_lower.y) <= Fixed.to_raw(b_lower.y) { a_lower.y } else { b_lower.y },
            },
            upper: {
                x: if Fixed.to_raw(a_upper.x) >= Fixed.to_raw(b_upper.x) { a_upper.x } else { b_upper.x },
                y: if Fixed.to_raw(a_upper.y) >= Fixed.to_raw(b_upper.y) { a_upper.y } else { b_upper.y },
            },
        })
    }

    ## Nearest point in a closed box, keeping interior points unchanged.
    ## Degenerate boxes are valid; inverted bounds are never normalized.
    nearest_box_point : Vec2, Vec2, Vec2 -> Try(Vec2, [InvalidBounds])
    nearest_box_point = |point, lower, upper| {
        lo_x = Fixed.to_raw(lower.x)
        lo_y = Fixed.to_raw(lower.y)
        hi_x = Fixed.to_raw(upper.x)
        hi_y = Fixed.to_raw(upper.y)
        if lo_x > hi_x or lo_y > hi_y {
            Err(InvalidBounds)
        } else {
            Ok({
                x: Fixed.from_raw(clamp_raw(Fixed.to_raw(point.x), lo_x, hi_x)),
                y: Fixed.from_raw(clamp_raw(Fixed.to_raw(point.y), lo_y, hi_y)),
            })
        }
    }

    ## Exact closed-box hit test, including corners and degenerate boxes.
    ## Reuse checked bounds and compare raw axes without subtracting extremes.
    box_contains_point : Vec2, Vec2, Vec2 -> Try(Bool, [InvalidBounds])
    box_contains_point = |point, lower, upper| match nearest_box_point(point, lower, upper) {
        Err(InvalidBounds) => Err(InvalidBounds)
        Ok(nearest) => Ok(Fixed.to_raw(nearest.x) == Fixed.to_raw(point.x) and
            Fixed.to_raw(nearest.y) == Fixed.to_raw(point.y))
    }

    ## Inclusive circle intersection with an axis-aligned closed box.
    ## Bounds are validated before the radius; clamp before any subtraction.
    circle_intersects_box : Vec2, Fixed, Vec2, Vec2 -> Try(Bool, [InvalidBounds, NegativeRadius])
    circle_intersects_box = |center, radius, lower, upper| match nearest_box_point(center, lower, upper) {
        Err(InvalidBounds) => Err(InvalidBounds)
        Ok(nearest) => match within_radius(center, nearest, radius) {
            Err(NegativeRadius) => Err(NegativeRadius)
            Ok(overlaps) => Ok(overlaps)
        }
    }

    clamp_raw : I32, I32, I32 -> I32
    clamp_raw = |value, low, high| {
        if value < low { low } else if value > high { high } else { value }
    }

    ## Semi-implicit Euler: update velocity, then advance position with
    ## that velocity. All math uses checked Q16.16 and truncates toward
    ## zero. Negative duration is refused. An overflow in either axis
    ## yields no partially updated body.
    step : Body, Vec2, Fixed -> Try(Body, [NegativeDuration, Overflow])
    step = |current_body, acceleration, duration| {
        if Fixed.to_raw(duration) < 0 { Err(NegativeDuration) }
        else {
            match advance_axis(current_body.position.x, current_body.velocity.x, acceleration.x, duration) {
                Err(Overflow) => Err(Overflow)
                Ok(horizontal) => match advance_axis(current_body.position.y, current_body.velocity.y, acceleration.y, duration) {
                    Err(Overflow) => Err(Overflow)
                    Ok(vertical) => Ok({
                        position: { x: horizontal.position, y: vertical.position },
                        velocity: { x: horizontal.velocity, y: vertical.velocity },
                    })
                }
            }
        }
    }

    advance_axis : Fixed, Fixed, Fixed, Fixed -> Try({ position : Fixed, velocity : Fixed }, [Overflow])
    advance_axis = |position, velocity, force, duration| match Fixed.mul(force, duration) {
        Err(Overflow) => Err(Overflow)
        Ok(change) => match Fixed.add(velocity, change) {
            Err(Overflow) => Err(Overflow)
            Ok(next_velocity) => match Fixed.mul(next_velocity, duration) {
                Err(Overflow) => Err(Overflow)
                Ok(displacement) => match Fixed.add(position, displacement) {
                    Err(Overflow) => Err(Overflow)
                    Ok(next_position) => Ok({ position: next_position, velocity: next_velocity })
                }
            }
        }
    }
}

expect {
    origin = Kinematics.zero
    v34 = Kinematics.vec2(Fixed.from_raw(196608), Fixed.from_raw(262144))
    rest = Kinematics.stationary(v34)
    moving = Kinematics.body(origin, v34)
    speed_ok = match Kinematics.speed(moving) {
        Ok(s) => Fixed.to_raw(s) == 327680
        Err(_) => Bool.False
    }
    dist_ok = match Kinematics.distance(origin, v34) {
        Ok(d) => Fixed.to_raw(d) == 327680
        Err(_) => Bool.False
    }
    Kinematics.is_zero(origin)
        and !Kinematics.is_zero(v34)
        and Kinematics.is_zero(rest.velocity)
        and speed_ok
        and dist_ok
        and Kinematics.box_is_valid(origin, v34)
        and Kinematics.box_is_valid(v34, v34)
        and !Kinematics.box_is_valid(v34, origin)
}
