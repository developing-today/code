## Pure integer sRGB color interpolation, clamping, luminance, and tint/shade ramp helpers.
PaletteScale := {}.{
    Rgb : {
        r : U64,
        g : U64,
        b : U64,
    }

    ## Construct a clamped sRGB color with channels bounded to 0..255.
    rgb : U64, U64, U64 -> Rgb
    rgb = |r, g, b| {
        r: clamp_channel(r),
        g: clamp_channel(g),
        b: clamp_channel(b),
    }

    ## Clamp an unsigned channel value to the 8-bit range 0..255.
    clamp_channel : U64 -> U64
    clamp_channel = |v| {
        if v > 255 {
            255
        } else {
            v
        }
    }

    ## Linearly interpolate a single channel between `a` and `b` at weight `num / den` (0..den).
    lerp_channel : U64, U64, U64, U64 -> U64
    lerp_channel = |a, b, num, den| {
        if den == 0 {
            clamp_channel(a)
        } else {
            t = if num > den { den } else { num }
            ca = clamp_channel(a)
            cb = clamp_channel(b)
            if cb >= ca {
                ca + ((cb - ca) * t + (den // 2)) // den
            } else {
                ca - ((ca - cb) * t + (den // 2)) // den
            }
        }
    }

    ## Linearly mix two sRGB colors by `num / den` (0 returns `a`, `den` returns `b`).
    mix : Rgb, Rgb, U64, U64 -> Rgb
    mix = |a, b, num, den| {
        r: lerp_channel(a.r, b.r, num, den),
        g: lerp_channel(a.g, b.g, num, den),
        b: lerp_channel(a.b, b.b, num, den),
    }

    ## Lighten a color toward pure white by `percent` (0..100).
    tint : Rgb, U64 -> Rgb
    tint = |color, percent| {
        white = { r: 255, g: 255, b: 255 }
        mix(color, white, percent, 100)
    }

    ## Darken a color toward pure black by `percent` (0..100).
    shade : Rgb, U64 -> Rgb
    shade = |color, percent| {
        black = { r: 0, g: 0, b: 0 }
        mix(color, black, percent, 100)
    }

    ## Fast integer Rec. 709 luma approximation in 0..255 (2126*R + 7152*G + 722*B) / 10000.
    luma_approx : Rgb -> U64
    luma_approx = |color| {
        r = clamp_channel(color.r)
        g = clamp_channel(color.g)
        b = clamp_channel(color.b)
        (2126 * r + 7152 * g + 722 * b + 5000) // 10000
    }

    ## Sample step `index` out of `steps` (0..steps-1) along a ramp from `start` to `end`.
    ramp_step : Rgb, Rgb, U64, U64 -> Try(Rgb, [InvalidSteps, OutOfRange])
    ramp_step = |start, end, index, steps| {
        if steps == 0 {
            Err(InvalidSteps)
        } else if index >= steps {
            Err(OutOfRange)
        } else if steps == 1 {
            Ok(rgb(start.r, start.g, start.b))
        } else {
            Ok(mix(start, end, index, steps - 1))
        }
    }
}

expect PaletteScale.rgb(300, 128, 0) == { r: 255, g: 128, b: 0 }
expect PaletteScale.mix({ r: 0, g: 100, b: 200 }, { r: 100, g: 200, b: 0 }, 1, 2) == { r: 50, g: 150, b: 100 }
expect PaletteScale.tint({ r: 0, g: 0, b: 0 }, 100) == { r: 255, g: 255, b: 255 }
expect PaletteScale.shade({ r: 200, g: 100, b: 50 }, 50) == { r: 100, g: 50, b: 25 }
expect PaletteScale.luma_approx({ r: 0, g: 0, b: 0 }) == 0
expect PaletteScale.luma_approx({ r: 255, g: 255, b: 255 }) == 255
expect PaletteScale.ramp_step({ r: 0, g: 0, b: 0 }, { r: 100, g: 200, b: 250 }, 0, 0) == Err(InvalidSteps)
expect PaletteScale.ramp_step({ r: 0, g: 0, b: 0 }, { r: 100, g: 200, b: 250 }, 3, 3) == Err(OutOfRange)
expect PaletteScale.ramp_step({ r: 0, g: 0, b: 0 }, { r: 100, g: 200, b: 250 }, 0, 1) == Ok({ r: 0, g: 0, b: 0 })
expect PaletteScale.ramp_step({ r: 0, g: 0, b: 0 }, { r: 100, g: 200, b: 240 }, 1, 3) == Ok({ r: 50, g: 100, b: 120 })
