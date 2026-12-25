import sim.Fixed
import sim.Kinematics

KinematicsVecOpsConsumer := {}.{}

vec : I32, I32 -> Kinematics.Vec2
vec = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

vec_is : Kinematics.Vec2, I32, I32 -> Bool
vec_is = |v, x, y| Fixed.to_raw(v.x) == x and Fixed.to_raw(v.y) == y

expect vec_is(Kinematics.zero, 0, 0)

expect match (
    Kinematics.add(vec(65536, -32768), vec(32768, 98304)),
    Kinematics.sub(vec(65536, -32768), vec(32768, 98304)),
    Kinematics.negate(vec(65536, -32768)),
    Kinematics.scale(vec(131072, -65536), Fixed.from_raw(32768)),
) {
    (Ok(sum), Ok(diff), Ok(neg), Ok(scaled)) =>
        vec_is(sum, 98304, 65536)
            and vec_is(diff, 32768, -131072)
            and vec_is(neg, -65536, 32768)
            and vec_is(scaled, 65536, -32768)
    _ => Bool.False
}

expect match (
    Kinematics.add(vec(2147483647, 0), vec(1, 0)),
    Kinematics.sub(vec(-2147483648, 0), vec(1, 0)),
    Kinematics.negate(vec(0, -2147483648)),
    Kinematics.scale(vec(2147483647, 0), Fixed.from_raw(131072)),
) {
    (Err(Overflow), Err(Overflow), Err(Overflow), Err(Overflow)) => Bool.True
    _ => Bool.False
}
