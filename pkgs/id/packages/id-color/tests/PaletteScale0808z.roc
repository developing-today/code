import color.PaletteScale

PaletteScale0808z := {}.{}

# Channel clamping saturates at 255 and preserves 0..255 values.
expect PaletteScale.clamp_channel(0) == 0
    and PaletteScale.clamp_channel(255) == 255
    and PaletteScale.clamp_channel(256) == 255
    and PaletteScale.clamp_channel(999999) == 255
    and PaletteScale.rgb(500, 0, 256) == { r: 255, g: 0, b: 255 }

# lerp_channel handles den == 0, num > den saturation, and ascending/descending symmetry.
expect PaletteScale.lerp_channel(40, 200, 1, 0) == 40
    and PaletteScale.lerp_channel(300, 10, 0, 0) == 255
    and PaletteScale.lerp_channel(20, 120, 0, 10) == 20
    and PaletteScale.lerp_channel(20, 120, 10, 10) == 120
    and PaletteScale.lerp_channel(20, 120, 99, 10) == 120
    and PaletteScale.lerp_channel(20, 120, 1, 2) == 70
    and PaletteScale.lerp_channel(120, 20, 1, 2) == 70

# mix endpoints and tint/shade boundary percentages (0%, 100%, >100% saturation).
expect {
    base = { r: 80, g: 120, b: 200 }
    PaletteScale.mix(base, { r: 10, g: 20, b: 30 }, 0, 4) == base
        and PaletteScale.mix(base, { r: 10, g: 20, b: 30 }, 4, 4) == { r: 10, g: 20, b: 30 }
        and PaletteScale.tint(base, 0) == base
        and PaletteScale.tint(base, 100) == { r: 255, g: 255, b: 255 }
        and PaletteScale.tint(base, 250) == { r: 255, g: 255, b: 255 }
        and PaletteScale.shade(base, 0) == base
        and PaletteScale.shade(base, 100) == { r: 0, g: 0, b: 0 }
        and PaletteScale.shade(base, 250) == { r: 0, g: 0, b: 0 }
}

# Rec. 709 luma approximation preserves G > R > B ordering and clamps oversized inputs.
expect {
    red = PaletteScale.luma_approx({ r: 255, g: 0, b: 0 })
    green = PaletteScale.luma_approx({ r: 0, g: 255, b: 0 })
    blue = PaletteScale.luma_approx({ r: 0, g: 0, b: 255 })
    over = PaletteScale.luma_approx({ r: 999, g: 999, b: 999 })
    blue == 18
        and red == 54
        and green == 182
        and blue < red
        and red < green
        and over == 255
}

# ramp_step endpoints, single-step clamp, and out-of-range error handling.
expect {
    start = { r: 0, g: 40, b: 200 }
    end = { r: 200, g: 40, b: 0 }
    PaletteScale.ramp_step(start, end, 0, 0) == Err(InvalidSteps)
        and PaletteScale.ramp_step(start, end, 1, 1) == Err(OutOfRange)
        and PaletteScale.ramp_step(start, end, 5, 5) == Err(OutOfRange)
        and PaletteScale.ramp_step({ r: 300, g: 10, b: 20 }, end, 0, 1) == Ok({ r: 255, g: 10, b: 20 })
        and PaletteScale.ramp_step(start, end, 0, 5) == Ok(start)
        and PaletteScale.ramp_step(start, end, 2, 5) == Ok({ r: 100, g: 40, b: 100 })
        and PaletteScale.ramp_step(start, end, 4, 5) == Ok(end)
}
