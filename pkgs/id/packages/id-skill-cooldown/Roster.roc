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

    ## Number of registered abilities in the roster.
    ability_count : State -> U64
    ability_count = |roster| List.len(roster.slots)

    ## Return Bool.True iff an ability with this ID exists uniquely in the roster.
    has_ability : State, Str -> Bool
    has_ability = |roster, id| match status(roster, id) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Return Bool.True iff the named ability exists and has at least one ready charge.
    can_spend : State, Str -> Bool
    can_spend = |roster, id| match status(roster, id) {
        Ok(charge) => charge.ready > 0
        Err(_) => Bool.False
    }

    ## IDs of all abilities that currently have at least one ready charge, in roster order.
    ready_ids : State -> List(Str)
    ready_ids = |roster| List.map(List.keep_if(roster.slots, |slot| slot.charge.ready > 0), |slot| slot.id)

    ## Return Bool.True iff every ability in the roster is at full charge capacity.
    all_full : State -> Bool
    all_full = |roster| List.all(roster.slots, |slot| slot.charge.ready == slot.charge.capacity)
}

valid_id : Str -> Bool
valid_id = |id| id == Str.trim(id) and List.len(Str.to_utf8(id)) >= 1 and List.len(Str.to_utf8(id)) <= 48

expect {
    specs = [
        { id: "dash", capacity: 1, delay: 5 },
        { id: "blink", capacity: 2, delay: 8 },
    ]
    roster = Roster.start(specs) ?? crash "valid specs"
    after_dash = Roster.spend(roster, "dash") ?? crash "dash is ready"
    recovered = Roster.advance(after_dash, 5) ?? crash "valid advance"
    match Roster.ticks_until(after_dash, "dash", 1) {
        Ok(wait) =>
            Roster.ability_count(roster) == 2
                and Roster.has_ability(roster, "dash")
                and !Roster.has_ability(roster, "unknown")
                and Roster.all_full(roster)
                and Roster.ready_ids(roster) == ["dash", "blink"]
                and !Roster.all_full(after_dash)
                and !Roster.can_spend(after_dash, "dash")
                and Roster.can_spend(after_dash, "blink")
                and Roster.ready_ids(after_dash) == ["blink"]
                and wait == 5
                and Roster.all_full(recovered)
        Err(_) => Bool.False
    }
}

expect {
    dup_specs = [
        { id: "dash", capacity: 1, delay: 5 },
        { id: "dash", capacity: 2, delay: 5 },
    ]
    roster = Roster.start([{ id: "dash", capacity: 1, delay: 5 }]) ?? crash "valid spec"
    spent = Roster.spend(roster, "dash") ?? crash "dash ready"
    match (
        Roster.start(dup_specs),
        Roster.status(roster, "missing"),
        Roster.spend(spent, "dash"),
    ) {
        (Err(Roster.Failure.DuplicateId), Err(Roster.Failure.UnknownAbility), Err(Roster.Failure.NoCharge)) => Bool.True
        _ => Bool.False
    }
}
