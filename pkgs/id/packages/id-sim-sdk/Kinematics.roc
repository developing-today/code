import Fixed

## Deterministic 2D motion with caller-supplied duration and acceleration.
Kinematics := {}.{
    Vec2 := { x : Fixed, y : Fixed }.{}
    Body := { position : Vec2, velocity : Vec2 }.{}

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

    ## Semi-implicit Euler: update velocity, then advance position with
    ## that velocity. All math uses checked Q16.16 and truncates toward
    ## zero. Negative duration is refused. An overflow in either axis
    ## yields no partially updated body.
    step : Body, Vec2, Fixed -> Try(Body, [NegativeDuration, Overflow])
    step = |body, acceleration, duration| {
        if Fixed.to_raw(duration) < 0 { Err(NegativeDuration) }
        else {
            match advance_axis(body.position.x, body.velocity.x, acceleration.x, duration) {
                Err(Overflow) => Err(Overflow)
                Ok(horizontal) => match advance_axis(body.position.y, body.velocity.y, acceleration.y, duration) {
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
