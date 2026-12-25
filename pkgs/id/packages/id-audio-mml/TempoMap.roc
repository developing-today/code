## Variable tempo boundaries matching integer Standard MIDI File tempo rates.
TempoMap := {}.{
    Change := { tick : U64, bpm : U64 }.{}
    Failure := [InvalidMap, Outside, Reversed].{}

    ## A map starts at tick 0, has up to 128 strictly ordered changes and
    ## uses integer BPM 20–400. Validate the whole map even for early queries.
    at : List(Change), U64 -> Try(U64, Failure)
    at = |changes, tick| {
        if tick > 12288 { Err(Failure.Outside) }
        else if !valid(changes) { Err(Failure.InvalidMap) }
        else { Ok(elapsed_at_valid(changes, tick)) }
    }

    ## Subtract rounded absolute boundaries so adjacent spans add exactly.
    span : List(Change), U64, U64 -> Try(U64, Failure)
    span = |changes, first, last| {
        if first > last { Err(Failure.Reversed) }
        else { match (at(changes, first), at(changes, last)) {
            (Ok(a), Ok(b)) => Ok(b - a)
            (Err(reason), _) => Err(reason)
            (_, Err(reason)) => Err(reason)
        } }
    }
    ## Return the BPM in effect at the requested tick, including an
    ## exact change boundary. Validate the entire map first.
    bpm_at : List(Change), U64 -> Try(U64, Failure)
    bpm_at = |changes, tick| {
        if tick > 12288 { Err(Failure.Outside) }
        else if !valid(changes) { Err(Failure.InvalidMap) }
        else {
            # A valid map starts at zero, so the fold always sees a tempo.
            active = List.fold_until(changes, 0.U64, |current, entry|
                if entry.tick > tick { Break(current) } else { Continue(entry.bpm) })
            Ok(active)
        }
    }
    Span := { start : U64, stop : U64, bpm : U64 }.{}

    ## True when the tempo map starts at tick 0, has 1..=128 strictly ordered
    ## changes within tick 12288, and keeps every BPM in 20..=400.
    is_valid : List(Change) -> Bool
    is_valid = |changes| valid(changes)

    ## Number of tempo change entries in the map.
    change_count : List(Change) -> U64
    change_count = |changes| List.len(changes)

    ## Active BPM at `tick`, validating both the tick bound and the entire map.
    bpm_at : List(Change), U64 -> Try(U64, Failure)
    bpm_at = |changes, tick| {
        if tick > 12288 { Err(Failure.Outside) }
        else if !valid(changes) { Err(Failure.InvalidMap) }
        else {
            active = List.fold(changes, 0.U64, |current_bpm, change| {
                if change.tick <= tick { change.bpm } else { current_bpm }
            })
            Ok(active)
        }
    }
    ## Greatest tick no later than the given elapsed microseconds.
    ## Reject elapsed values past the caller's inclusive end boundary.
    tick_at : List(Change), U64, U64 -> Try(U64, Failure)
    tick_at = |changes, microseconds, end_tick| match at(changes, end_tick) {
        Err(reason) => Err(reason)
        Ok(end_us) => if microseconds > end_us { Err(Failure.Outside) }
            else { Ok(seek_tick(changes, microseconds, 0, end_tick)) }
    }

    ## Single-entry constant tempo map anchored at tick 0.
    constant : U64 -> List(Change)
    constant = |bpm| [{ tick: 0, bpm }]

    ## Clip the tempo map's nonempty intervals to a half-open tick range.
    ## Keep exact boundaries, even for adjacent equal-tempo directives.
    spans : List(Change), U64, U64 -> Try(List(Span), Failure)
    spans = |changes, start, stop| {
        if start > stop { Err(Failure.Reversed) }
        else if stop > 12288 { Err(Failure.Outside) }
        else if !valid(changes) { Err(Failure.InvalidMap) }
        else {
            Ok(List.fold_with_index(changes, [], |result, current, index| {
                lo = if current.tick < start { start } else { current.tick }
                hi = match List.get(changes, index + 1) {
                    Ok(next) => if next.tick < stop { next.tick } else { stop }
                    Err(_) => stop
                }
                if lo < hi { List.append(result, { start: lo, stop: hi, bpm: current.bpm }) } else { result }
            }))
        }
    }

    ## Greatest tick no later than the given elapsed microseconds.
    ## Reject elapsed values past the caller's inclusive end boundary.
    tick_at : List(Change), U64, U64 -> Try(U64, Failure)
    tick_at = |changes, microseconds, end_tick| match at(changes, end_tick) {
        Err(reason) => Err(reason)
        Ok(end_us) => if microseconds > end_us { Err(Failure.Outside) }
            else { Ok(seek_tick(changes, microseconds, 0, end_tick)) }
    }
}

## Only called for a checked map and a tick within the limit. Accumulate
## the unrounded numerator and round once, identically for lookup and seek.
elapsed_at_valid : List(TempoMap.Change), U64 -> U64
elapsed_at_valid = |changes, tick| {
    numerator = List.fold_with_index(changes, 0.U64, |elapsed, current, index| {
        end_tick = match List.get(changes, index + 1) {
            Ok(next) => if next.tick < tick { next.tick } else { tick }
            Err(_) => tick
        }
        if end_tick <= current.tick { elapsed }
        else { elapsed + (end_tick - current.tick) * (60000000 / current.bpm) }
    })
    numerator / 16
}

seek_tick : List(TempoMap.Change), U64, U64, U64 -> U64
seek_tick = |changes, target, low, high| if low == high { low }
    else {
        mid = low + (high - low + 1) / 2
        if elapsed_at_valid(changes, mid) <= target { seek_tick(changes, target, mid, high) }
        else { seek_tick(changes, target, low, mid - 1) }
    }

valid : List(TempoMap.Change) -> Bool
valid = |changes| {
    if List.len(changes) == 0 or List.len(changes) > 128 { Bool.False }
    else {
        checks = List.map_with_index(changes, |change, index| {
            ordered = if index == 0 { change.tick == 0 }
                else { match List.get(changes, index - 1) {
                    Ok(previous) => previous.tick < change.tick
                    Err(_) => Bool.False
                } }
            ordered and change.tick <= 12288 and change.bpm >= 20 and change.bpm <= 400
        })
        List.all(checks, |holds| holds)
    }
}

expect {
    valid_map = [{ tick: 0, bpm: 120 }, { tick: 64, bpm: 150 }]
    TempoMap.is_valid(valid_map) == Bool.True
        and TempoMap.change_count(valid_map) == 2
        and TempoMap.is_valid([]) == Bool.False
        and TempoMap.is_valid([{ tick: 1, bpm: 120 }]) == Bool.False
        and TempoMap.is_valid([{ tick: 0, bpm: 120 }, { tick: 0, bpm: 140 }]) == Bool.False
        and TempoMap.is_valid([{ tick: 0, bpm: 19 }]) == Bool.False
        and TempoMap.is_valid([{ tick: 0, bpm: 401 }]) == Bool.False
}

expect {
    changes = [{ tick: 0, bpm: 120 }, { tick: 64, bpm: 150 }, { tick: 128, bpm: 90 }]
    match (
        TempoMap.bpm_at(changes, 0),
        TempoMap.bpm_at(changes, 63),
        TempoMap.bpm_at(changes, 64),
        TempoMap.bpm_at(changes, 200),
        TempoMap.bpm_at(changes, 12289),
        TempoMap.bpm_at([], 0),
    ) {
        (Ok(120), Ok(120), Ok(150), Ok(90), Err(TempoMap.Failure.Outside), Err(TempoMap.Failure.InvalidMap)) =>
            Bool.True
        _ => Bool.False
    }
}
expect TempoMap.is_valid(TempoMap.constant(120)) == Bool.True
expect TempoMap.is_valid([]) == Bool.False
expect TempoMap.is_valid([{ tick: 1, bpm: 120 }]) == Bool.False
expect TempoMap.change_count(TempoMap.constant(120)) == 1
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 0) == Ok(120)
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 16) == Ok(60)
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 12289) == Err(TempoMap.Failure.Outside)
expect TempoMap.at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 32) == Ok(1500000)
expect TempoMap.span([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 16, 32) == Ok(1000000)
expect TempoMap.span(TempoMap.constant(120), 16, 8) == Err(TempoMap.Failure.Reversed)
