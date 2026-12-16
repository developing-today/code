import sim.Fixed
import sim.Kinematics

KinematicsConsumer := {}.{}

raw_motion = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }
raw_body = |px, py, vx, vy| { position: raw_motion(px, py), velocity: raw_motion(vx, vy) }

body_is = |body, px, py, vx, vy| Fixed.to_raw(body.position.x) == px and
    Fixed.to_raw(body.position.y) == py and Fixed.to_raw(body.velocity.x) == vx and
    Fixed.to_raw(body.velocity.y) == vy

expect match Kinematics.step(raw_body(65536, -32768, 32768, -65536), raw_motion(0, 0), Fixed.from_raw(65536)) {
    Err(_) => Bool.False
    Ok(next) => body_is(next, 98304, -98304, 32768, -65536)
}

expect {
    before = raw_body(1, -1, -3, 3)
    match Kinematics.step(before, raw_motion(2147483647, -2147483648), Fixed.from_raw(0)) {
        Err(_) => Bool.False
        Ok(same) => body_is(same, 1, -1, -3, 3)
    }
}

expect match Kinematics.step(raw_body(0, 0, 0, 0), raw_motion(0, 0), Fixed.from_raw(-1)) {
    Err(NegativeDuration) => Bool.True
    _ => Bool.False
}

expect {
    limit_body = raw_body(2147483647, 0, 1, 0)
    match Kinematics.step(limit_body, raw_motion(0, 65536), Fixed.from_raw(65536)) {
        Err(Overflow) => body_is(limit_body, 2147483647, 0, 1, 0)
        _ => Bool.False
    }
}

expect match Kinematics.step(raw_body(0, 0, 0, 2147483647), raw_motion(0, 1), Fixed.from_raw(65536)) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

expect {
    acceleration = raw_motion(131072, -65536)
    half = Fixed.from_raw(32768)
    first = Kinematics.step(raw_body(0, 0, 0, 0), acceleration, half) ?? crash "first valid step"
    second = Kinematics.step(first, acceleration, half) ?? crash "second valid step"
    third = Kinematics.step(second, acceleration, half) ?? crash "third valid step"
    body_is(first, 32768, -16384, 65536, -32768) and
        body_is(second, 98304, -49152, 131072, -65536) and
        body_is(third, 196608, -98304, 196608, -98304)
}
