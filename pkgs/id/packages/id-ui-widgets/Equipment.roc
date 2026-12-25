## Semantic paper-doll projection, not an inventory mutation.
Equipment := {}.{
    Slot := { id : Str, label : Str }.{}
    Gear := { id : Str, label : Str, slot : Str }.{}
    Assignment := { slot : Str, gear : Str }.{}
    Occupant := [Empty, Equipped(Gear)].{}
    Row := { slot : Slot, occupant : Occupant, alternatives : List(Gear) }.{}
    Failure := [TooManyRows, BadText, DuplicateSlot, DuplicateGear, InvalidAssignment].{}

    ## Maximum equipment slots (and assignments) accepted by project.
    max_slots : U64
    max_slots = 12

    ## Maximum inventory gear items accepted by project.
    max_inventory : U64
    max_inventory = 48

    ## Maximum UTF-8 byte length for slot and gear IDs.
    max_id_bytes : U64
    max_id_bytes = 48

    ## Maximum UTF-8 byte length for slot and gear labels.
    max_label_bytes : U64
    max_label_bytes = 160

    ## Preserve the supplied slot and gear order. Reject stale assignments
    ## or a gear item supplied for a different slot rather than masking it.
    project : List(Slot), List(Gear), List(Assignment) -> Try(List(Row), Failure)
    project = |slots, inventory, assignments| {
        if List.len(slots) > max_slots or List.len(inventory) > max_inventory or List.len(assignments) > max_slots {
            Err(Failure.TooManyRows)
        } else if List.any(slots, |slot| !valid_text(slot.id, max_id_bytes) or !valid_text(slot.label, max_label_bytes)) or
            List.any(inventory, |gear| !valid_text(gear.id, max_id_bytes) or !valid_text(gear.label, max_label_bytes)) {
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

    Selection := [Equip(Str), Unequip].{}
    Preview := { slot : Slot, before : Occupant, after : Occupant }.{}
    PreviewFailure := [Unchanged, MissingAlternative].{}

    ## Show the proposed occupants only. The host revalidates and applies
    ## any real equipment operation separately.
    preview : Row, Selection -> Try(Preview, PreviewFailure)
    preview = |row, selection| match selection {
        Selection.Unequip => if is_equipped(row) {
            Ok({ slot: row.slot, before: row.occupant, after: Occupant.Empty })
        } else { Err(PreviewFailure.Unchanged) }
        Selection.Equip(gear_id) => {
            unchanged = match row.occupant {
                Occupant.Equipped(current) => current.id == gear_id
                Occupant.Empty => Bool.False
            }
            if unchanged { Err(PreviewFailure.Unchanged) }
            else { match List.find_first(row.alternatives, |gear| gear.id == gear_id and gear.slot == row.slot.id) {
                Err(_) => Err(PreviewFailure.MissingAlternative)
                Ok(gear) => Ok({ slot: row.slot, before: row.occupant, after: Occupant.Equipped(gear) })
            } }
        }
    }

    ## Return Bool.True iff the projected slot currently has equipped gear.
    is_equipped : Row -> Bool
    is_equipped = |row| match row.occupant {
        Occupant.Equipped(_) => Bool.True
        Occupant.Empty => Bool.False
    }

    ## Return Bool.True iff at least one unequipped alternative exists for this slot.
    has_alternatives : Row -> Bool
    has_alternatives = |row| !List.is_empty(row.alternatives)

    ## Count projected rows that currently hold equipped gear.
    equipped_count : List(Row) -> U64
    equipped_count = |rows| List.fold(rows, 0, |count, row| if is_equipped(row) { count + 1 } else { count })

    ## Count projected rows that are currently empty.
    empty_slot_count : List(Row) -> U64
    empty_slot_count = |rows| List.fold(rows, 0, |count, row| if is_equipped(row) { count } else { count + 1 })

    ## Look up a projected row by its slot ID.
    find_row : List(Row), Str -> Try(Row, [NotFound])
    find_row = |rows, slot_id| match List.find_first(rows, |row| row.slot.id == slot_id) {
        Ok(row) => Ok(row)
        Err(_) => Err(NotFound)
    }

    ## Return the currently equipped gear for a row, or NotEquipped when empty.
    equipped_gear : Row -> Try(Gear, [NotEquipped])
    equipped_gear = |row| match row.occupant {
        Occupant.Equipped(gear) => Ok(gear)
        Occupant.Empty => Err(NotEquipped)
    }

    ## Number of unequipped alternative gear items available for this slot.
    alternative_count : Row -> U64
    alternative_count = |row| List.len(row.alternatives)

    ## Total unequipped alternative gear items across all projected rows.
    total_alternatives : List(Row) -> U64
    total_alternatives = |rows| List.fold(rows, 0, |total, row| total + alternative_count(row))

    ## Return Bool.True iff the preview swaps one equipped item for another.
    is_preview_swap : Preview -> Bool
    is_preview_swap = |diff| match (diff.before, diff.after) {
        (Occupant.Equipped(_), Occupant.Equipped(_)) => Bool.True
        _ => Bool.False
    }
}

valid_text = |text, cap| List.len(Str.to_utf8(text)) <= cap and Str.trim(text) != ""

expect {
    slots = [
        { id: "head", label: "Head" },
        { id: "hand", label: "Hand" },
    ]
    inventory = [
        { id: "helm", label: "Iron Helm", slot: "head" },
        { id: "hood", label: "Cloth Hood", slot: "head" },
        { id: "blade", label: "Short Blade", slot: "hand" },
    ]
    assignments = [{ slot: "head", gear: "helm" }]
    match Equipment.project(slots, inventory, assignments) {
        Err(_) => Bool.False
        Ok(rows) => match (
            Equipment.find_row(rows, "head"),
            Equipment.find_row(rows, "hand"),
            Equipment.find_row(rows, "feet"),
        ) {
            (Ok(head_row), Ok(hand_row), Err(NotFound)) =>
                Equipment.equipped_count(rows) == 1
                    and Equipment.empty_slot_count(rows) == 1
                    and Equipment.is_equipped(head_row)
                    and Equipment.has_alternatives(head_row)
                    and !Equipment.is_equipped(hand_row)
                    and Equipment.has_alternatives(hand_row)
            _ => Bool.False
        }
    }
}

expect {
    slots = [{ id: "head", label: "Head" }, { id: "hand", label: "Hand" }]
    dup_slots = [{ id: "head", label: "Head" }, { id: "head", label: "Head 2" }]
    gear = [{ id: "helm", label: "Iron Helm", slot: "head" }]
    dup_gear = [
        { id: "helm", label: "Iron Helm", slot: "head" },
        { id: "helm", label: "Steel Helm", slot: "head" },
    ]
    match (
        Equipment.project(dup_slots, [], []),
        Equipment.project(slots, dup_gear, []),
        Equipment.project(slots, gear, [{ slot: "hand", gear: "helm" }]),
    ) {
        (Err(Equipment.Failure.DuplicateSlot), Err(Equipment.Failure.DuplicateGear), Err(Equipment.Failure.InvalidAssignment)) => Bool.True
        _ => Bool.False
    }
}

expect {
    slots = [
        { id: "head", label: "Head" },
        { id: "hand", label: "Hand" },
    ]
    inventory = [
        { id: "helm", label: "Iron Helm", slot: "head" },
        { id: "hood", label: "Cloth Hood", slot: "head" },
        { id: "blade", label: "Short Blade", slot: "hand" },
    ]
    assignments = [{ slot: "head", gear: "helm" }]
    match Equipment.project(slots, inventory, assignments) {
        Err(_) => Bool.False
        Ok(rows) => match (Equipment.find_row(rows, "head"), Equipment.find_row(rows, "hand")) {
            (Ok(head_row), Ok(hand_row)) =>
                Equipment.alternative_count(head_row) == 1
                    and Equipment.alternative_count(hand_row) == 1
                    and Equipment.total_alternatives(rows) == 2
                    and match Equipment.equipped_gear(head_row) { Ok(g) => g.id == "helm", Err(_) => Bool.False }
                    and match Equipment.equipped_gear(hand_row) { Err(NotEquipped) => Bool.True, _ => Bool.False }
                    and match Equipment.preview(head_row, Equipment.Selection.Equip("hood")) {
                        Ok(diff) => Equipment.is_preview_swap(diff)
                        Err(_) => Bool.False
                    }
                    and match Equipment.preview(hand_row, Equipment.Selection.Equip("blade")) {
                        Ok(diff) => !Equipment.is_preview_swap(diff)
                        Err(_) => Bool.False
                    }
                    and match Equipment.preview(head_row, Equipment.Selection.Unequip) {
                        Ok(diff) => !Equipment.is_preview_swap(diff)
                        Err(_) => Bool.False
                    }
                    and match Equipment.preview(head_row, Equipment.Selection.Equip("helm")) {
                        Err(Equipment.PreviewFailure.Unchanged) => Bool.True
                        _ => Bool.False
                    }
            _ => Bool.False
        }
    }
}
