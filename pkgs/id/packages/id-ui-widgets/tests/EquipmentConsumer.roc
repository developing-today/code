import widgets.Equipment

EquipmentConsumer := {}.{}

head : Equipment.Slot
head = { id: "head", label: "Head" }
hand : Equipment.Slot
hand = { id: "hand", label: "Hand" }
cap : Equipment.Gear
cap = { id: "cap", label: "Cap", slot: "head" }
lamp : Equipment.Gear
lamp = { id: "lamp", label: "Lamp", slot: "hand" }
hood : Equipment.Gear
hood = { id: "hood", label: "Hood", slot: "head" }
scarf : Equipment.Gear
scarf = { id: "scarf", label: "Scarf", slot: "head" }

expect match Equipment.project([hand, head], [hood, lamp, cap, scarf], [{ slot: "head", gear: "cap" }]) {
    Ok([first, second]) => match (first.occupant, second.occupant) {
        (Equipment.Occupant.Empty, Equipment.Occupant.Equipped(item)) =>
            first.slot.id == "hand" and second.slot.id == "head" and item.id == "cap" and
            List.map(first.alternatives, |gear| gear.id) == ["lamp"] and
            List.map(second.alternatives, |gear| gear.id) == ["hood", "scarf"]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Equipment.project([head, hand], [cap], [{ slot: "hand", gear: "cap" }]),
    Equipment.project([head], [cap], [{ slot: "head", gear: "gone" }]),
    Equipment.project([head], [cap, hood], [{ slot: "head", gear: "hood" }, { slot: "head", gear: "cap" }]),
    Equipment.project([head], [lamp], [])) {
    (Err(Equipment.Failure.InvalidAssignment), Err(Equipment.Failure.InvalidAssignment),
        Err(Equipment.Failure.InvalidAssignment), Err(Equipment.Failure.InvalidAssignment)) => Bool.True
    _ => Bool.False
}

expect match (Equipment.project([head, head], [], []), Equipment.project([head], [cap, cap], []),
    Equipment.project([{ ..head, label: " " }], [], [])) {
    (Err(Equipment.Failure.DuplicateSlot), Err(Equipment.Failure.DuplicateGear), Err(Equipment.Failure.BadText)) => Bool.True
    _ => Bool.False
}

expect match (Equipment.project([], [], []), Equipment.project([head], [], [])) {
    (Ok([]), Ok([row])) => match row.occupant {
        Equipment.Occupant.Empty => List.len(row.alternatives) == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Equipment.project(List.repeat(head, 13), [], []), Equipment.project([head], List.repeat(cap, 49), [])) {
    (Err(Equipment.Failure.TooManyRows), Err(Equipment.Failure.TooManyRows)) => Bool.True
    _ => Bool.False
}

preview_slot : Equipment.Slot
preview_slot = { id: "hand", label: "Hand" }

preview_old : Equipment.Gear
preview_old = { id: "wood", label: "Wood Sword", slot: "hand" }

preview_next : Equipment.Gear
preview_next = { id: "iron", label: "Iron Sword", slot: "hand" }

expect match Equipment.project([preview_slot], [preview_old, preview_next], [{ slot: "hand", gear: "wood" }]) {
    Ok([preview_row]) => match (
        Equipment.preview(preview_row, Equipment.Selection.Equip("iron")),
        Equipment.preview(preview_row, Equipment.Selection.Unequip),
        Equipment.preview(preview_row, Equipment.Selection.Equip("wood")),
    ) {
        (Ok(swap_preview), Ok(remove_preview), Err(Equipment.PreviewFailure.Unchanged)) =>
            match (swap_preview.before, swap_preview.after, remove_preview.after) {
                (Equipment.Occupant.Equipped(old_gear), Equipment.Occupant.Equipped(next_gear), Equipment.Occupant.Empty) =>
                    swap_preview.slot.id == "hand" and old_gear.id == "wood" and next_gear.id == "iron"
                    and Equipment.is_equipped(preview_row)
                _ => Bool.False
            }
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    preview_empty : Equipment.Row
    preview_empty = { slot: preview_slot, occupant: Equipment.Occupant.Empty,
        alternatives: [preview_next, { id: "cap", label: "Cap", slot: "head" }] }
    match (
        Equipment.preview(preview_empty, Equipment.Selection.Equip("iron")),
        Equipment.preview(preview_empty, Equipment.Selection.Equip("cap")),
        Equipment.preview(preview_empty, Equipment.Selection.Equip("unknown")),
        Equipment.preview(preview_empty, Equipment.Selection.Unequip),
    ) {
        (Ok(first_preview), Err(Equipment.PreviewFailure.MissingAlternative),
         Err(Equipment.PreviewFailure.MissingAlternative), Err(Equipment.PreviewFailure.Unchanged)) =>
            match first_preview.before {
                Equipment.Occupant.Empty => Bool.True
                _ => Bool.False
            }
        _ => Bool.False
    }
}

## A refresh can preserve, remove, or apply the same selected gear.
expect {
    equipped_old = [{ slot: "hand", gear: "wood" }]
    requested = Equipment.Selection.Equip("iron")
    match (
        Equipment.project([preview_slot], [preview_old, preview_next], equipped_old),
        Equipment.project([preview_slot], [preview_next, preview_old], equipped_old),
        Equipment.project([preview_slot], [preview_old], equipped_old),
        Equipment.project([preview_slot], [preview_old, preview_next], [{ slot: "hand", gear: "iron" }]),
    ) {
        (Ok([original]), Ok([reordered]), Ok([removed]), Ok([applied])) =>
            match (Equipment.preview(original, requested), Equipment.preview(reordered, requested),
                Equipment.preview(removed, requested), Equipment.preview(applied, requested)) {
                (Ok(prior), Ok(fresh), Err(Equipment.PreviewFailure.MissingAlternative), Err(Equipment.PreviewFailure.Unchanged)) =>
                    match (prior.after, fresh.after) {
                        (Equipment.Occupant.Equipped(first), Equipment.Occupant.Equipped(second)) =>
                            first.id == "iron" and second.id == first.id
                        _ => Bool.False
                    }
                _ => Bool.False
            }
        _ => Bool.False
    }
}
