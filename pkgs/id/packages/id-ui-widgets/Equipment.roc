## Semantic paper-doll projection, not an inventory mutation.
Equipment := {}.{
    Slot := { id : Str, label : Str }.{}
    Gear := { id : Str, label : Str, slot : Str }.{}
    Assignment := { slot : Str, gear : Str }.{}
    Occupant := [Empty, Equipped(Gear)].{}
    Row := { slot : Slot, occupant : Occupant, alternatives : List(Gear) }.{}
    Failure := [TooManyRows, BadText, DuplicateSlot, DuplicateGear, InvalidAssignment].{}

    ## Preserve the supplied slot and gear order. Reject stale assignments
    ## or a gear item supplied for a different slot rather than masking it.
    project : List(Slot), List(Gear), List(Assignment) -> Try(List(Row), Failure)
    project = |slots, inventory, assignments| {
        if List.len(slots) > 12 or List.len(inventory) > 48 or List.len(assignments) > 12 {
            Err(Failure.TooManyRows)
        } else if List.any(slots, |slot| !valid_text(slot.id, 48) or !valid_text(slot.label, 160)) or
            List.any(inventory, |gear| !valid_text(gear.id, 48) or !valid_text(gear.label, 160)) {
            Err(Failure.BadText)
        } else {
            slot_ids = List.fold(slots, Dict.empty(), |known, slot| Dict.insert(known, slot.id, Bool.True))
            gear_ids = List.fold(inventory, Dict.empty(), |known, gear| Dict.insert(known, gear.id, gear))
            placement = List.fold(assignments, Dict.empty(), |known, row| Dict.insert(known, row.slot, row.gear))
            if Dict.len(slot_ids) != List.len(slots) { Err(Failure.DuplicateSlot) }
            else if Dict.len(gear_ids) != List.len(inventory) { Err(Failure.DuplicateGear) }
            else if List.any(inventory, |gear| (Dict.get(slot_ids, gear.slot) ?? Bool.False) == Bool.False) or
                Dict.len(placement) != List.len(assignments) or List.any(assignments, |row| {
                    match Dict.get(gear_ids, row.gear) {
                        Err(_) => Bool.True
                        Ok(gear) => gear.slot != row.slot
                    }
                }) {
                Err(Failure.InvalidAssignment)
            } else {
                Ok(List.map(slots, |slot| {
                    current = Dict.get(placement, slot.id) ?? ""
                    occupant = match Dict.get(gear_ids, current) {
                        Err(_) => Occupant.Empty
                        Ok(gear) => Occupant.Equipped(gear)
                    }
                    { slot, occupant,
                        alternatives: List.keep_if(inventory, |gear| gear.slot == slot.id and gear.id != current) }
                }))
            }
        }
    }
}

valid_text : Str, U64 -> Bool
valid_text = |text, cap| List.len(Str.to_utf8(text)) <= cap and Str.trim(text) != ""
