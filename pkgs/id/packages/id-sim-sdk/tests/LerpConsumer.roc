# ABI.md drift audit (Run 116, 2026-12-27T01:11:27Z, base_sha a3412fa9720c): pure Roc
# unit-test consumer module (`sim.Fixed`, `sim.Kinematics.lerp`) with no platform
# binding or FFI host surface; zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.
# Refs #20792, Refs #20785
import sim.Fixed
import sim.Kinematics

LerpConsumer := {}.{}

axes : I32, I32 -> Kinematics.Vec2
axes = |x, y| { x: Fixed.from_raw(x), y: Fixed.from_raw(y) }

lerp_raw : I32, I32, I32, I32, I32 -> Try({ x : I32, y : I32 }, [InvalidFraction, Overflow])
lerp_raw = |ax, ay, bx, by, fraction| match Kinematics.lerp(axes(ax, ay), axes(bx, by), Fixed.from_raw(fraction)) {
    Ok(v) => Ok({ x: Fixed.to_raw(v.x), y: Fixed.to_raw(v.y) })
    Err(InvalidFraction) => Err(InvalidFraction)
    Err(Overflow) => Err(Overflow)
}

expect lerp_raw(-2147483648, 13, 2147483647, -13, 0) == Ok({ x: -2147483648, y: 13 })
expect lerp_raw(-2147483648, 13, 2147483647, -13, 65536) == Ok({ x: 2147483647, y: -13 })
expect lerp_raw(0, 65536, 65536, 0, 16384) == Ok({ x: 16384, y: 49152 })
expect lerp_raw(-2147483648, 2147483647, 2147483647, -2147483648, 32768) == Ok({ x: 0, y: 0 })
expect lerp_raw(1, -1, 1, -1, 32768) == Ok({ x: 1, y: -1 })
expect lerp_raw(-1, 1, 0, 0, 32768) == Ok({ x: 0, y: 0 })
expect lerp_raw(1, 2, 3, 4, -1) == Err(InvalidFraction)
expect lerp_raw(1, 2, 3, 4, 65537) == Err(InvalidFraction)
