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
