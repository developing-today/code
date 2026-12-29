# ABI boundary note (Refs #20792, #20785):
# Pure Roc consumer expect-test module exercising `circuits.Runtime`
# (`minutes`, `energy_for`, `load_for`, and `Runtime.Failure`).
# Platform-agnostic with no FFI exports or Wasm32 guest ABI bindings
# (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# `pkgs/id/examples/roc-stdio/platform.roc`).

import circuits.Runtime

RuntimeConsumer := {}.{}

expect match (Runtime.minutes(100_000, 50_000, 10_000), Runtime.minutes(100_000, 50_000, 8_000)) {
    (Ok(120), Ok(96)) => Bool.True
    _ => Bool.False
}

expect match (Runtime.minutes(1, 100, 10_000), Runtime.minutes(0, 1, 1)) {
    (Ok(0), Ok(0)) => Bool.True
    _ => Bool.False
}

expect match (Runtime.energy_for(1, 61, 10_000), Runtime.energy_for(0, 10, 8_000)) {
    (Ok(2), Ok(0)) => Bool.True
    _ => Bool.False
}

expect match Runtime.energy_for(17, 123_456, 7_333) {
    Ok(required) => match (Runtime.minutes(required, 123_456, 7_333), Runtime.minutes(required - 1, 123_456, 7_333)) {
        (Ok(17), Ok(16)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Runtime.minutes(10, 0, 10_000), Runtime.energy_for(10, 1_000_000_001, 1),
    Runtime.minutes(10, 1, 0), Runtime.energy_for(10, 1, 10_001)) {
    (Err(Runtime.Failure.LoadOutOfRange), Err(Runtime.Failure.LoadOutOfRange),
        Err(Runtime.Failure.FractionOutOfRange), Err(Runtime.Failure.FractionOutOfRange)) => Bool.True
    _ => Bool.False
}

expect match (Runtime.minutes(1_000_000_000_001, 1, 10_000),
    Runtime.energy_for(1_000_001, 1, 10_000), Runtime.energy_for(1_000_000, 1_000_000_000, 1)) {
    (Err(Runtime.Failure.EnergyOutOfRange), Err(Runtime.Failure.DurationOutOfRange), Err(Runtime.Failure.EnergyOutOfRange)) => Bool.True
    _ => Bool.False
}

expect match (Runtime.minutes(1_000_000_000_000, 1, 10_000), Runtime.energy_for(60_000, 1_000_000_000, 10_000)) {
    (Ok(60_000_000_000_000), Ok(1_000_000_000_000)) => Bool.True
    _ => Bool.False
}

expect match (Runtime.load_for(100_000, 96, 8_000), Runtime.load_for(10, 7, 10_000),
    Runtime.load_for(0, 5, 10_000), Runtime.load_for(1_000_000_000_000, 1, 10_000)) {
    (Ok(50_000), Ok(85), Ok(0), Ok(1_000_000_000)) => Bool.True
    _ => Bool.False
}

expect match Runtime.load_for(10, 7, 10_000) {
    Ok(load) => match (Runtime.minutes(10, load, 10_000), Runtime.minutes(10, load + 1, 10_000)) {
        (Ok(7), Ok(6)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Runtime.load_for(10, 0, 10_000), Runtime.load_for(10, 1_000_001, 1),
    Runtime.load_for(10, 1, 0), Runtime.load_for(10, 1, 10_001),
    Runtime.load_for(1_000_000_000_001, 1, 10_000)) {
    (Err(Runtime.Failure.DurationOutOfRange), Err(Runtime.Failure.DurationOutOfRange),
        Err(Runtime.Failure.FractionOutOfRange), Err(Runtime.Failure.FractionOutOfRange),
        Err(Runtime.Failure.EnergyOutOfRange)) => Bool.True
    _ => Bool.False
}

expect match (
    Runtime.remaining_energy(100_000, 96, 50_000, 8_000),
    Runtime.remaining_energy(9, 1, 61, 10_000),
    Runtime.remaining_energy(9, 0, 61, 10_000),
    Runtime.remaining_energy(1, 1, 61, 10_000),
) {
    (Ok(0), Ok(7), Ok(9), Err(Runtime.RemainingFailure.InsufficientEnergy)) => Bool.True
    _ => Bool.False
}

expect match (
    Runtime.remaining_energy(1_000_000_000_001, 0, 1, 10_000),
    Runtime.remaining_energy(1_000_000_000_000, 1_000_000, 1_000_000_000, 1),
    Runtime.remaining_energy(0, 0, 0, 10_000),
    Runtime.remaining_energy(0, 0, 1, 0),
    Runtime.remaining_energy(0, 1_000_001, 1, 10_000),
) {
    (Err(Runtime.RemainingFailure.EnergyOutOfRange), Err(Runtime.RemainingFailure.InsufficientEnergy),
        Err(Runtime.RemainingFailure.LoadOutOfRange), Err(Runtime.RemainingFailure.FractionOutOfRange),
        Err(Runtime.RemainingFailure.DurationOutOfRange)) => Bool.True
    _ => Bool.False
}

balance_threshold_agrees : U64, U64, U64 -> Bool
balance_threshold_agrees = |duration, load, fraction|
    match Runtime.energy_for(duration, load, fraction) {
        Err(_) => Bool.False
        Ok(required) => if required == 0 { Bool.False }
            else { match (
                Runtime.remaining_energy(required, duration, load, fraction),
                Runtime.remaining_energy(required - 1, duration, load, fraction),
                Runtime.minutes(required, load, fraction),
                Runtime.minutes(required - 1, load, fraction),
            ) {
                (Ok(0), Err(Runtime.RemainingFailure.InsufficientEnergy), Ok(at), Ok(below)) =>
                    at >= duration and below < duration
                _ => Bool.False
            } }
    }

expect {
    times = [1.U64, 2, 17, 59, 60, 121, 1000]
    loads = [1.U64, 17, 60, 61, 200, 1000, 50_000]
    fractions = [1.U64, 2, 83, 1333, 7333, 8000, 9999, 10000]
    List.all(times, |duration| List.all(loads, |load| List.all(fractions, |fraction|
        balance_threshold_agrees(duration, load, fraction))))
}

expect {
    first_load : Runtime.LoadSegment
    first_load = { duration_min: 1, load_mw: 61 }
    later_load : Runtime.LoadSegment
    later_load = { duration_min: 2, load_mw: 60 }
    match (
        Runtime.remaining_after(9, 10_000, [first_load, later_load]),
        Runtime.remaining_after(3, 10_000, [first_load, later_load, { ..first_load, load_mw: 0 }]),
        Runtime.remaining_after(10, 10_000, [first_load, { ..first_load, load_mw: 0 }]),
        Runtime.remaining_after(9, 10_000, []),
        Runtime.remaining_after(9, 0, []),
        Runtime.remaining_after(1_000_000_000_001, 10_000, []),
        Runtime.remaining_after(0, 10_000, List.repeat({ ..first_load, duration_min: 0 }, 64)),
        Runtime.remaining_after(9, 10_000, List.repeat(first_load, 65)),
    ) {
        (Ok(5), Err(Runtime.SequenceFailure.SegmentFailed(1, Runtime.RemainingFailure.InsufficientEnergy)),
            Err(Runtime.SequenceFailure.SegmentFailed(1, Runtime.RemainingFailure.LoadOutOfRange)), Ok(9),
            Err(Runtime.SequenceFailure.FractionOutOfRange), Err(Runtime.SequenceFailure.EnergyOutOfRange),
            Ok(0), Err(Runtime.SequenceFailure.TooManySegments)) => Bool.True
        _ => Bool.False
    }
}

expect {
    charges = List.map_with_index(List.repeat(Bool.True, 17), |_, i| i)
    budgets = List.map_with_index(List.repeat(Bool.True, 33), |_, i| i)
    draws = [1.U64, 29, 60, 61, 149]
    List.all([5000.U64, 7500, 10_000], |fraction| List.all(draws, |early_load| List.all(draws, |late_load| {
        early_choices = List.keep_if(charges, |charge| charge * fraction * 60 >= early_load * 10_000)
        late_choices = List.keep_if(charges, |charge| charge * fraction * 60 >= late_load * 20_000)
        match (List.first(early_choices), List.first(late_choices)) {
            (Ok(early_charge), Ok(late_charge)) => List.all(budgets, |budget| {
                actual = Runtime.remaining_after(budget, fraction, [
                    { duration_min: 1, load_mw: early_load },
                    { duration_min: 2, load_mw: late_load },
                ])
                match actual {
                    Ok(balance) => budget >= early_charge + late_charge and balance == budget - early_charge - late_charge
                    Err(Runtime.SequenceFailure.SegmentFailed(index, Runtime.RemainingFailure.InsufficientEnergy)) =>
                        if budget < early_charge { index == 0 }
                        else { budget < early_charge + late_charge and index == 1 }
                    _ => Bool.False
                }
            })
            _ => Bool.False
        }
    })))
}
