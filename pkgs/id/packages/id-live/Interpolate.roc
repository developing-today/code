## Smooth snapshot positions and fixed-tick motion in bounded or wrapping worlds.
Interpolate := {}.{
    ## Present a delayed remote timeline, stopping at the newest known snapshot.
    playhead : U64, U64, U64 -> U64
    playhead = |latest_ms, since_arrival_ms, delay_ms| {
        if since_arrival_ms >= delay_ms { latest_ms }
        else {
            remaining = delay_ms - since_arrival_ms
            if remaining >= latest_ms { 0 } else { latest_ms - remaining }
        }
    }

    ## Return thousandths between two timestamps. Clamp outside that interval.
    phase : U64, U64, U64 -> Try(U64, [Unordered])
    phase = |older, newer, target| {
        if older >= newer { Err(Unordered) }
        else if target <= older { Ok(0) }
        else if target >= newer { Ok(1000) }
        else {
            part = target - older
            whole = newer - older
            if part <= 18446744073709551 { Ok((part * 1000) / whole) }
            else { Ok(find_phase(part, whole, 0, 1000)) }
        }
    }

    ## The phase is compatible with Frame.advance carry. Round distance toward the initial point.
    blend : U64, U64, U64 -> U64
    blend = |first, last, thousandths| {
        if thousandths >= 1000 { last }
        else if first <= last { first + scaled(last - first, thousandths) }
        else { first - scaled(first - last, thousandths) }
    }

    ## Follow the shorter path on a circular axis, preferring the direct path on a tie.
    wrapped : U64, U64, U64, U64 -> Try(U64, [Outside])
    wrapped = |extent, first, last, thousandths| {
        if first >= extent or last >= extent { Err(Outside) }
        else if thousandths >= 1000 { Ok(last) }
        else {
            direct = if first <= last { last - first } else { first - last }
            around = extent - direct
            if direct <= around { Ok(blend(first, last, thousandths)) }
            else {
                step = scaled(around, thousandths)
                if first > last {
                    room = extent - first
                    if step >= room { Ok(step - room) } else { Ok(first + step) }
                } else {
                    if step > first { Ok(extent - (step - first)) } else { Ok(first - step) }
                }
            }
        }
    }

    ## Shortest unsigned distance between two points on a circular axis.
    wrapped_distance : U64, U64, U64 -> Try(U64, [Outside])
    wrapped_distance = |extent, first, last| {
        if first >= extent or last >= extent { Err(Outside) }
        else {
            direct = if first <= last { last - first } else { first - last }
            around = extent - direct
            if direct <= around { Ok(direct) } else { Ok(around) }
        }
    }

    ## Move current toward target by at most max_delta without underflow or overflow.
    step_toward : U64, U64, U64 -> U64
    step_toward = |current, target, max_delta| {
        if current < target {
            gap = target - current
            if max_delta >= gap { target } else { current + max_delta }
        } else {
            gap = current - target
            if max_delta >= gap { target } else { current - max_delta }
        }
    }

    ## Integer smoothstep easing on thousandths [0, 1000]: t^2 * (3000 - 2*t) / 1_000_000.
    smoothstep : U64 -> U64
    smoothstep = |thousandths| {
        if thousandths >= 1000 { 1000 }
        else { (thousandths * thousandths * (3000 - 2 * thousandths)) / 1000000 }
    }
}

scaled : U64, U64 -> U64
scaled = |size, weight| (size / 1000) * weight + ((size % 1000) * weight) / 1000

# Only needed for huge spans. The lower bound fits and the upper bound does not.
# Compare ceil(whole * mid / 1000) against part without wide intermediates.
find_phase : U64, U64, U64, U64 -> U64
find_phase = |part, whole, low, high| {
    if high - low <= 1 { low }
    else {
        mid = (low + high) / 2
        threshold = (whole / 1000) * mid + ((whole % 1000) * mid + 999) / 1000
        if threshold <= part { find_phase(part, whole, mid, high) }
        else { find_phase(part, whole, low, mid) }
    }
}
