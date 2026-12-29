## Deterministic fixed-point milli-unit (0..1000) easing and linear stepping for cross-platform UI animations.
SpringEase := {}.{
    ## Fixed-point unity scale (1000 == 1.0).
    scale : U64
    scale = 1000

    ## Clamp a progress value into the closed `[0, 1000]` milli-unit range.
    clamp_t : U64 -> U64
    clamp_t = |t| if t > scale { scale } else { t }

    ## Linear easing in milli-units (clamped to `0..1000`).
    linear : U64 -> U64
    linear = |t| clamp_t(t)

    ## Quadratic ease-in curve (`t^2`) in milli-units.
    ease_in_quad : U64 -> U64
    ease_in_quad = |t| {
        c = clamp_t(t)
        (c * c) / scale
    }

    ## Quadratic ease-out curve (`1 - (1 - t)^2`) in milli-units.
    ease_out_quad : U64 -> U64
    ease_out_quad = |t| {
        c = clamp_t(t)
        inv = scale - c
        scale - ((inv * inv) / scale)
    }

    ## Symmetric quadratic ease-in-out curve in milli-units.
    ease_in_out_quad : U64 -> U64
    ease_in_out_quad = |t| {
        c = clamp_t(t)
        if c <= 500 {
            (2 * c * c) / scale
        } else {
            inv = scale - c
            scale - ((2 * inv * inv) / scale)
        }
    }

    ## Cubic Hermite smoothstep (`3t^2 - 2t^3`) in milli-units.
    smoothstep : U64 -> U64
    smoothstep = |t| {
        c = clamp_t(t)
        (c * c * (3 * scale - 2 * c)) / (scale * scale)
    }

    ## Linearly interpolate between signed integer endpoints using a milli-unit `t`.
    lerp_i64 : I64, I64, U64 -> I64
    lerp_i64 = |start, end, t| {
        c = clamp_t(t)
        diff = end - start
        start + (diff * U64.to_i64_wrap(c)) / 1000
    }

    ## Advance `current` toward `target` by at most `max_delta` without overshooting.
    step_towards : I64, I64, I64 -> I64
    step_towards = |current, target, max_delta| {
        if max_delta <= 0 {
            current
        } else if current < target {
            next = current + max_delta
            if next > target { target } else { next }
        } else if current > target {
            next = current - max_delta
            if next < target { target } else { next }
        } else {
            target
        }
    }

    ## True when `current` is within `epsilon` units of `target`.
    is_settled : I64, I64, U64 -> Bool
    is_settled = |current, target, epsilon| {
        dist = if current >= target {
            I64.to_u64_wrap(current - target)
        } else {
            I64.to_u64_wrap(target - current)
        }
        dist <= epsilon
    }
}

expect SpringEase.clamp_t(1500) == 1000
expect SpringEase.linear(420) == 420
expect SpringEase.ease_in_quad(500) == 250
expect SpringEase.ease_out_quad(500) == 750
expect SpringEase.ease_in_out_quad(0) == 0
expect SpringEase.ease_in_out_quad(500) == 500
expect SpringEase.ease_in_out_quad(1000) == 1000
expect SpringEase.smoothstep(0) == 0
expect SpringEase.smoothstep(500) == 500
expect SpringEase.smoothstep(1000) == 1000
expect SpringEase.lerp_i64(-100, 100, 500) == 0
expect SpringEase.lerp_i64(10, 110, 1200) == 110
expect SpringEase.step_towards(10, 25, 8) == 18
expect SpringEase.step_towards(18, 25, 10) == 25
expect SpringEase.step_towards(30, 20, 6) == 24
expect SpringEase.step_towards(10, 20, 0) == 10
expect SpringEase.is_settled(98, 100, 2) == Bool.True
expect SpringEase.is_settled(97, 100, 2) == Bool.False
