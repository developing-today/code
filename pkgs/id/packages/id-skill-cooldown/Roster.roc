import Cooldown

## Ability timers share an explicit tick source but recover independently.
Roster := {}.{
    Spec := { id : Str, capacity : U64, delay : U64 }.{}
    Slot := { id : Str, charge : Cooldown.State }.{}
    State := { slots : List(Slot) }.{}
    Failure := [TooMany, BadSpec, DuplicateId, UnknownAbility, NoCharge].{}
    ForecastFailure := [UnknownAbility, DuplicateId, BadState, AboveCapacity].{}

    start : List(Spec) -> Try(State, Failure)
    start = |specs| {
        if List.len(specs) > 16 { Err(Failure.TooMany) }
        else {
            initial : State
            initial = { slots: [] }
            List.fold(specs, Ok(initial), |built, spec| match built {
                Err(reason) => Err(reason)
                Ok(roster) => if !valid_id(spec.id) { Err(Failure.BadSpec) }
                    else if List.any(roster.slots, |slot| slot.id == spec.id) { Err(Failure.DuplicateId) }
                    else { match Cooldown.start(spec.capacity, spec.delay) {
                        Err(_) => Err(Failure.BadSpec)
                        Ok(charge) => {
                            slot : Slot
                            slot = { id: spec.id, charge }
                            Ok({ slots: List.append(roster.slots, slot) })
                        }
                    } }
            })
        }
    }

    status : State, Str -> Try(Cooldown.State, Failure)
    status = |roster, id| match List.keep_if(roster.slots, |slot| slot.id == id) {
        [slot] => Ok(slot.charge)
        [] => Err(Failure.UnknownAbility)
        _ => Err(Failure.DuplicateId)
    }

    ## Tick estimate for one named ability without spending or advancing.
    ticks_until : State, Str, U64 -> Try(U64, ForecastFailure)
    ticks_until = |roster, id, count| match status(roster, id) {
        Err(Failure.UnknownAbility) => Err(ForecastFailure.UnknownAbility)
        Err(Failure.DuplicateId) => Err(ForecastFailure.DuplicateId)
        Err(_) => Err(ForecastFailure.BadState)
        Ok(charge) => match Cooldown.ticks_until(charge, count) {
            Ok(ticks) => Ok(ticks)
            Err(Cooldown.ForecastFailure.AboveCapacity) => Err(ForecastFailure.AboveCapacity)
            Err(Cooldown.ForecastFailure.BadState) => Err(ForecastFailure.BadState)
        }
    }

    spend : State, Str -> Try(State, Failure)
    spend = |roster, id| match status(roster, id) {
        Err(reason) => Err(reason)
        Ok(charge) => match Cooldown.spend(charge) {
            Err(Cooldown.Failure.NoCharge) => Err(Failure.NoCharge)
            Err(_) => Err(Failure.BadSpec)
            Ok(next) => Ok({ slots: List.map(roster.slots, |slot|
                if slot.id == id { { ..slot, charge: next } } else { slot }) })
        }
    }

    ## Spend an ordered group as one operation, or return only the first
    ## failure. Repeated IDs intentionally spend repeated charges.
    spend_batch : State, List(Str) -> Try(State, Failure)
    spend_batch = |roster, ids| {
        if List.len(ids) > 16 or List.len(roster.slots) > 16 { Err(Failure.TooMany) }
        else { List.fold(ids, Ok(roster), |acc, id| match acc {
            Err(reason) => Err(reason)
            Ok(current) => spend(current, id)
        }) }
    }

    advance : State, U64 -> Try(State, Failure)
    advance = |roster, ticks| {
        initial : State
        initial = { slots: [] }
        if List.len(roster.slots) > 16 { Err(Failure.TooMany) }
        else { List.fold(roster.slots, Ok(initial), |built, slot| match built {
            Err(reason) => Err(reason)
            Ok(next) => match Cooldown.advance(slot.charge, ticks) {
                Err(_) => Err(Failure.BadSpec)
                Ok(charge) => Ok({ slots: List.append(next.slots, { ..slot, charge }) })
            }
        }) }
    }
}

valid_id : Str -> Bool
valid_id = |id| id == Str.trim(id) and List.len(Str.to_utf8(id)) >= 1 and List.len(Str.to_utf8(id)) <= 48
