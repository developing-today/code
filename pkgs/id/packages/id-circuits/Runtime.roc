## Ideal constant-load planning with no hardware-specific assumptions.
Runtime := {}.{
    Failure := [EnergyOutOfRange, LoadOutOfRange, FractionOutOfRange, DurationOutOfRange].{}

    ## Floor to whole minutes. Zero stored energy gives zero minutes.
    minutes : U64, U64, U64 -> Try(U64, Failure)
    minutes = |energy_mwh, load_mw, effective_bps| {
        if load_mw == 0 or load_mw > 1_000_000_000 { Err(Failure.LoadOutOfRange) }
        else if effective_bps == 0 or effective_bps > 10_000 { Err(Failure.FractionOutOfRange) }
        else if energy_mwh > 1_000_000_000_000 { Err(Failure.EnergyOutOfRange) }
        else {
            # The bounded numerator is at most 6e17; the denominator at most 1e13.
            Ok(energy_mwh * effective_bps * 60 / (load_mw * 10_000))
        }
    }

    ## Round up the required stored energy to a whole milliwatt-hour.
    energy_for : U64, U64, U64 -> Try(U64, Failure)
    energy_for = |duration_min, load_mw, effective_bps| {
        if load_mw == 0 or load_mw > 1_000_000_000 { Err(Failure.LoadOutOfRange) }
        else if effective_bps == 0 or effective_bps > 10_000 { Err(Failure.FractionOutOfRange) }
        else if duration_min > 1_000_000 { Err(Failure.DurationOutOfRange) }
        else {
            # The numerator is at most 1e19. Ceiling via remainder avoids adding to it.
            product = duration_min * load_mw * 10_000
            divisor = effective_bps * 60
            whole = product / divisor
            required = if product % divisor == 0 { whole } else { whole + 1 }
            if required > 1_000_000_000_000 { Err(Failure.EnergyOutOfRange) }
            else { Ok(required) }
        }
    }

    ## Highest whole-milliwatt load supported for the requested minutes.
    ## Zero means no positive integral load fits; cap at the modeled load limit.
    load_for : U64, U64, U64 -> Try(U64, Failure)
    load_for = |energy_mwh, duration_min, effective_bps| {
        if duration_min == 0 or duration_min > 1_000_000 { Err(Failure.DurationOutOfRange) }
        else if effective_bps == 0 or effective_bps > 10_000 { Err(Failure.FractionOutOfRange) }
        else if energy_mwh > 1_000_000_000_000 { Err(Failure.EnergyOutOfRange) }
        else {
            # The numerator is bounded by 6e17; the denominator by 1e10.
            load = energy_mwh * effective_bps * 60 / (duration_min * 10_000)
            Ok(if load > 1_000_000_000 { 1_000_000_000 } else { load })
        }
    }

    RemainingFailure := [EnergyOutOfRange, LoadOutOfRange, FractionOutOfRange, DurationOutOfRange, InsufficientEnergy].{}

    ## Conservative whole-mWh balance after a constant-load segment.
    remaining_energy : U64, U64, U64, U64 -> Try(U64, RemainingFailure)
    remaining_energy = |available_mwh, duration_min, load_mw, effective_bps| {
        if available_mwh > 1_000_000_000_000 { Err(RemainingFailure.EnergyOutOfRange) }
        else { match energy_for(duration_min, load_mw, effective_bps) {
            Err(Failure.LoadOutOfRange) => Err(RemainingFailure.LoadOutOfRange)
            Err(Failure.FractionOutOfRange) => Err(RemainingFailure.FractionOutOfRange)
            Err(Failure.DurationOutOfRange) => Err(RemainingFailure.DurationOutOfRange)
            Err(Failure.EnergyOutOfRange) => Err(RemainingFailure.InsufficientEnergy)
            Ok(required) => if required > available_mwh { Err(RemainingFailure.InsufficientEnergy) }
                else { Ok(available_mwh - required) }
        } }
    }

    LoadSegment := { duration_min : U64, load_mw : U64 }.{}
    SequenceFailure := [TooManySegments, EnergyOutOfRange, FractionOutOfRange, SegmentFailed(U64, RemainingFailure)].{}

    ## Run at most 64 ideal constant-load segments using one effective fraction.
    ## Each segment rounds up independently; errors identify the first index.
    remaining_after : U64, U64, List(LoadSegment) -> Try(U64, SequenceFailure)
    remaining_after = |available_mwh, effective_bps, segments| {
        if List.len(segments) > 64 { Err(SequenceFailure.TooManySegments) }
        else if available_mwh > 1_000_000_000_000 { Err(SequenceFailure.EnergyOutOfRange) }
        else if effective_bps == 0 or effective_bps > 10_000 { Err(SequenceFailure.FractionOutOfRange) }
        else {
            begin : Try(U64, SequenceFailure)
            begin = Ok(available_mwh)
            List.fold_with_index(segments, begin, |current, item, index| match current {
                Err(_) => current
                Ok(balance) => match remaining_energy(balance, item.duration_min, item.load_mw, effective_bps) {
                    Err(reason) => Err(SequenceFailure.SegmentFailed(index, reason))
                    Ok(remaining) => Ok(remaining)
                }
            })
        }
    }
}
