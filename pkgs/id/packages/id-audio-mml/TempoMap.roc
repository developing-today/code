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
        else {
            indices = List.map_with_index(changes, |_, index| index)
            numerator = List.fold(indices, 0.U64, |elapsed, index| {
                match List.get(changes, index) {
                    Err(_) => elapsed
                    Ok(current) => {
                        end_tick = match List.get(changes, index + 1) {
                            Ok(next) => if next.tick < tick { next.tick } else { tick }
                            Err(_) => tick
                        }
                        if end_tick <= current.tick { elapsed }
                        else { elapsed + (end_tick - current.tick) * (60000000 / current.bpm) }
                    }
                }
            })
            Ok(numerator / 16)
        }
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

    ## Single-entry constant tempo map anchored at tick 0.
    constant : U64 -> List(Change)
    constant = |bpm| [{ tick: 0, bpm }]

    ## True when the tempo map starts at tick 0, is strictly ordered, has 1–128
    ## entries, and keeps every tick <= 12288 and BPM in 20–400.
    is_valid : List(Change) -> Bool
    is_valid = |changes| valid(changes)

    ## Active BPM in effect at `tick`, validating the entire map first.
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

    ## Number of tempo change entries in the map.
    change_count : List(Change) -> U64
    change_count = |changes| List.len(changes)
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

expect TempoMap.is_valid(TempoMap.constant(120)) == Bool.True
expect TempoMap.is_valid([]) == Bool.False
expect TempoMap.is_valid([{ tick: 1, bpm: 120 }]) == Bool.False
expect TempoMap.change_count(TempoMap.constant(120)) == 1
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 0) == Ok(120)
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 16) == Ok(60)
expect TempoMap.bpm_at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 12289) == Err(TempoMap.Failure.Outside)
expect TempoMap.at([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 32) == Ok(1_500_000)
expect TempoMap.span([{ tick: 0, bpm: 120 }, { tick: 16, bpm: 60 }], 16, 32) == Ok(1_000_000)
expect TempoMap.span(TempoMap.constant(120), 16, 8) == Err(TempoMap.Failure.Reversed)
