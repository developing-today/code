## Pure deterministic integer basis-point pinch-to-zoom state helper portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Represents zoom levels in basis points (`10000` = `1.00x`) with explicit min/max clamping and ratio/step transitions.
PinchZoom := {}.{
    Bounds : {
        min_bps : U64,
        max_bps : U64,
        default_bps : U64,
    }

    ## Create zoom bounds requiring `0 < min_bps <= default_bps <= max_bps`.
    init : U64, U64, U64 -> Try(Bounds, [InvalidBounds])
    init = |min_bps, max_bps, default_bps| {
        if min_bps == 0 or max_bps < min_bps or default_bps < min_bps or default_bps > max_bps {
            Err(InvalidBounds)
        } else {
            Ok({
                min_bps: min_bps,
                max_bps: max_bps,
                default_bps: default_bps,
            })
        }
    }

    ## Clamp any candidate zoom value into `[min_bps, max_bps]`.
    clamp : Bounds, U64 -> U64
    clamp = |bounds, bps| {
        if bps < bounds.min_bps {
            bounds.min_bps
        } else if bps > bounds.max_bps {
            bounds.max_bps
        } else {
            bps
        }
    }

    ## Apply a rational scale factor `num / den` to `current_bps`, clamping to `bounds`.
    apply_ratio : Bounds, U64, U64, U64 -> Try(U64, [ZeroDenominator])
    apply_ratio = |bounds, current_bps, num, den| {
        if den == 0 {
            Err(ZeroDenominator)
        } else {
            scaled = (current_bps * num) // den
            Ok(clamp(bounds, scaled))
        }
    }

    ## Increase zoom by `delta_bps`, clamped at `max_bps`.
    step_in : Bounds, U64, U64 -> U64
    step_in = |bounds, current_bps, delta_bps| clamp(bounds, current_bps + delta_bps)

    ## Decrease zoom by `delta_bps` (saturating at `0`), clamped at `min_bps`.
    step_out : Bounds, U64, U64 -> U64
    step_out = |bounds, current_bps, delta_bps| {
        raw = if current_bps >= delta_bps { current_bps - delta_bps } else { 0 }
        clamp(bounds, raw)
    }

    ## True when `current_bps` equals `default_bps`.
    is_default : Bounds, U64 -> Bool
    is_default = |bounds, current_bps| current_bps == bounds.default_bps
}

expect PinchZoom.init(0, 30000, 10000) == Err(InvalidBounds)
expect PinchZoom.init(15000, 10000, 10000) == Err(InvalidBounds)
expect PinchZoom.init(5000, 30000, 4000) == Err(InvalidBounds)
expect {
    match PinchZoom.init(5000, 30000, 10000) {
        Ok(b) => {
            PinchZoom.clamp(b, 2000) == 5000
                and PinchZoom.clamp(b, 40000) == 30000
                and PinchZoom.apply_ratio(b, 10000, 3, 0) == Err(ZeroDenominator)
                and PinchZoom.apply_ratio(b, 10000, 3, 2) == Ok(15000)
                and PinchZoom.apply_ratio(b, 25000, 2, 1) == Ok(30000)
                and PinchZoom.step_in(b, 10000, 2500) == 12500
                and PinchZoom.step_out(b, 6000, 10000) == 5000
                and PinchZoom.is_default(b, 10000) == Bool.True
                and PinchZoom.is_default(b, 12500) == Bool.False
        }
        Err(_) => Bool.False
    }
}
