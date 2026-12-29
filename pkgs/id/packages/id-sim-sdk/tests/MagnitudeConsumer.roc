# ABI drift audit (2026-12-27): pure Roc consumer test module (`MagnitudeConsumer`) importing
# `sim.Fixed` and `sim.Kinematics` with `expect` checks for fixed-point vector magnitude,
# overflow rejection, and square bounds; defines no Roc `platform` header, FFI exports, or
# host ABI shims. Checked against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`;
# zero ABI drift observed (Refs #20792, Refs #20785).
import sim.Fixed
import sim.Kinematics

MagnitudeConsumer := {}.{}

from_axes : I32, I32 -> Kinematics.Vec2
from_axes = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

length_is : I32, I32, I32 -> Bool
length_is = |x, y, expected| match Kinematics.magnitude(from_axes(x, y)) {
    Ok(found) => Fixed.to_raw(found) == expected
    Err(_) => Bool.False
}

rejects : I32, I32 -> Bool
rejects = |x, y| match Kinematics.magnitude(from_axes(x, y)) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

within_squares : I32, I32 -> Bool
within_squares = |x, y| match Kinematics.magnitude(from_axes(x, y)) {
    Err(_) => Bool.False
    Ok(found) => {
        a = I32.to_i64(x)
        b = I32.to_i64(y)
        expected_square = a * a + b * b
        floor = I32.to_i64(Fixed.to_raw(found))
        next = floor + 1
        floor >= 0 and floor * floor <= expected_square and expected_square < next * next
    }
}

expect length_is(196608, -262144, 327680) and length_is(-262144, 196608, 327680)
expect length_is(0, 0, 0) and length_is(1, 1, 1)
expect length_is(1966080000, 0, 1966080000) and length_is(2147483647, 1, 2147483647)
expect rejects(-2147483648, 0) and rejects(0, -2147483648) and rejects(-2147483648, -2147483648)
expect rejects(1966080000, 1966080000)
expect within_squares(1073741824, -1073741824) and within_squares(-54321, 76543) and within_squares(7, 17)
