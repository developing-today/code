## Capacity- and weight-bounded bag, stackable/unique items, equipment slots, durability, and item tags.
Inventory := {}.{
    Slot : [Weapon, Armor, Helm, Ring, Trinket, Tool]

    Stats : {
        attack : I64,
        defense : I64,
        magic : I64,
        speed : I64,
        max_hp : I64,
    }

    ItemDef : {
        id : Str,
        name : Str,
        weight : U64,
        max_stack : U64,
        unique : Bool,
        slot : [None, Equip(Slot)],
        stats : Stats,
        max_durability : U64,
        tags : List(Str),
    }

    ItemStack : {
        def : ItemDef,
        quantity : U64,
        durability : U64,
    }

    Equipment : {
        weapon : [Empty, Equipped(ItemStack)],
        armor : [Empty, Equipped(ItemStack)],
        helm : [Empty, Equipped(ItemStack)],
        ring : [Empty, Equipped(ItemStack)],
        trinket : [Empty, Equipped(ItemStack)],
        tool : [Empty, Equipped(ItemStack)],
    }

    State : {
        max_slots : U64,
        max_weight : U64,
        bag : List(ItemStack),
        equipment : Equipment,
    }

    zero_stats : Stats
    zero_stats = { attack: 0, defense: 0, magic: 0, speed: 0, max_hp: 0 }

    empty_equipment : Equipment
    empty_equipment = {
        weapon: Empty,
        armor: Empty,
        helm: Empty,
        ring: Empty,
        trinket: Empty,
        tool: Empty,
    }

    new : U64, U64 -> State
    new = |max_slots, max_weight| {
        max_slots,
        max_weight,
        bag: [],
        equipment: empty_equipment,
    }

    used_slots : State -> U64
    used_slots = |state| List.len(state.bag)

    bag_weight : State -> U64
    bag_weight = |state| List.fold(state.bag, 0, |acc, stack| {
        sat_add(acc, sat_mul(stack.def.weight, stack.quantity))
    })

    equipped_weight : State -> U64
    equipped_weight = |state| List.fold(all_slots, 0, |acc, slot| {
        match get_slot(state.equipment, slot) {
            Empty => acc
            Equipped(stack) => sat_add(acc, sat_mul(stack.def.weight, stack.quantity))
        }
    })

    total_weight : State -> U64
    total_weight = |state| sat_add(bag_weight(state), equipped_weight(state))

    has_tag : ItemDef, Str -> Bool
    has_tag = |def, tag| List.any(def.tags, |t| t == tag)

    count_by_id : State, Str -> U64
    count_by_id = |state, item_id| List.fold(state.bag, 0, |acc, stack| {
        if stack.def.id == item_id { sat_add(acc, stack.quantity) } else { acc }
    })

    count_by_id_total : State, Str -> U64
    count_by_id_total = |state, item_id| {
        eq_count = List.fold(all_slots, 0, |acc, slot| {
            match get_slot(state.equipment, slot) {
                Empty => acc
                Equipped(stack) => if stack.def.id == item_id { sat_add(acc, stack.quantity) } else { acc }
            }
        })
        sat_add(count_by_id(state, item_id), eq_count)
    }

    find_by_tag : State, Str -> List(ItemStack)
    find_by_tag = |state, tag| List.fold(state.bag, [], |acc, stack| {
        if has_tag(stack.def, tag) { List.append(acc, stack) } else { acc }
    })

    get_slot : Equipment, Slot -> [Empty, Equipped(ItemStack)]
    get_slot = |eq, slot| match slot {
        Weapon => eq.weapon
        Armor => eq.armor
        Helm => eq.helm
        Ring => eq.ring
        Trinket => eq.trinket
        Tool => eq.tool
    }

    ## Add quantity of an item definition to the bag atomically.
    ## Rejects zero quantity, invalid max_stack, duplicate unique items, weight overflow, and full bag.
    add_item : State, ItemDef, U64 -> Try(State, [ZeroQuantity, DuplicateUnique, BagFull, OverWeight, InvalidMaxStack])
    add_item = |state, def, quantity| {
        if quantity == 0 {
            Err(ZeroQuantity)
        } else if !def.unique and def.max_stack == 0 {
            Err(InvalidMaxStack)
        } else if def.unique and (quantity > 1 or count_by_id_total(state, def.id) > 0) {
            Err(DuplicateUnique)
        } else {
            incoming : ItemStack
            incoming = { def, quantity, durability: def.max_durability }
            add_stack(state, incoming)
        }
    }

    ## Remove quantity of item_id from the bag atomically.
    remove_item : State, Str, U64 -> Try(State, [ZeroQuantity, InsufficientItems])
    remove_item = |state, item_id, quantity| {
        if quantity == 0 {
            Err(ZeroQuantity)
        } else if count_by_id(state, item_id) < quantity {
            Err(InsufficientItems)
        } else {
            res = List.fold(state.bag, { rem: quantity, out: [] }, |acc, stack| {
                if acc.rem == 0 or stack.def.id != item_id {
                    { ..acc, out: List.append(acc.out, stack) }
                } else if stack.quantity <= acc.rem {
                    { rem: acc.rem - stack.quantity, out: acc.out }
                } else {
                    { rem: 0, out: List.append(acc.out, { ..stack, quantity: stack.quantity - acc.rem }) }
                }
            })
            Ok({ ..state, bag: res.out })
        }
    }

    ## Equip one unit from bag index into its declared equipment slot, swapping any previously
    ## equipped item back into the bag. Rolls back completely if bag capacity or weight is exceeded.
    equip_from_bag : State, U64 -> Try(State, [InvalidIndex, NotEquippable, BrokenItem, BagFull, OverWeight])
    equip_from_bag = |state, idx| {
        match List.get(state.bag, idx) {
            Err(_) => Err(InvalidIndex)
            Ok(stack) => match stack.def.slot {
                None => Err(NotEquippable)
                Equip(slot) => {
                    if stack.def.max_durability > 0 and stack.durability == 0 {
                        Err(BrokenItem)
                    } else {
                        unit : ItemStack
                        unit = { ..stack, quantity: 1 }
                        bag_after_take = if stack.quantity == 1 {
                            remove_at(state.bag, idx)
                        } else {
                            set_at(state.bag, idx, { ..stack, quantity: stack.quantity - 1 })
                        }
                        without_item = {
                            ..state,
                            bag: bag_after_take,
                            equipment: set_slot(state.equipment, slot, Empty),
                        }
                        match get_slot(state.equipment, slot) {
                            Empty => Ok({ ..without_item, equipment: set_slot(without_item.equipment, slot, Equipped(unit)) })
                            Equipped(prev) => {
                                match add_stack(without_item, prev) {
                                    Ok(swapped) => Ok({
                                        ..swapped,
                                        equipment: set_slot(swapped.equipment, slot, Equipped(unit)),
                                    })
                                    Err(BagFull) => Err(BagFull)
                                    Err(OverWeight) => Err(OverWeight)
                                    Err(_) => Err(BagFull)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Unequip an item from a slot and return it to the bag. Fails atomically if bag is full or overweight.
    unequip : State, Slot -> Try(State, [SlotEmpty, BagFull, OverWeight])
    unequip = |state, slot| {
        match get_slot(state.equipment, slot) {
            Empty => Err(SlotEmpty)
            Equipped(stack) => {
                cleared = { ..state, equipment: set_slot(state.equipment, slot, Empty) }
                match add_stack(cleared, stack) {
                    Ok(with_item) => Ok(with_item)
                    Err(BagFull) => Err(BagFull)
                    Err(OverWeight) => Err(OverWeight)
                    Err(_) => Err(BagFull)
                }
            }
        }
    }

    ## Reduce durability on an equipped item (saturating at 0). Fails if empty or indestructible.
    damage_equipped_durability : State, Slot, U64 -> Try({ state : State, broken : Bool }, [SlotEmpty, Indestructible])
    damage_equipped_durability = |state, slot, wear| {
        match get_slot(state.equipment, slot) {
            Empty => Err(SlotEmpty)
            Equipped(stack) => {
                if stack.def.max_durability == 0 {
                    Err(Indestructible)
                } else {
                    next_dur = sat_sub(stack.durability, wear)
                    next_stack = { ..stack, durability: next_dur }
                    Ok({
                        state: { ..state, equipment: set_slot(state.equipment, slot, Equipped(next_stack)) },
                        broken: next_dur == 0,
                    })
                }
            }
        }
    }

    ## Repair an equipped item, clamping durability to max_durability.
    repair_equipped : State, Slot, U64 -> Try(State, [SlotEmpty, Indestructible])
    repair_equipped = |state, slot, amount| {
        match get_slot(state.equipment, slot) {
            Empty => Err(SlotEmpty)
            Equipped(stack) => {
                if stack.def.max_durability == 0 {
                    Err(Indestructible)
                } else {
                    next_dur = min_u64(sat_add(stack.durability, amount), stack.def.max_durability)
                    next_stack = { ..stack, durability: next_dur }
                    Ok({ ..state, equipment: set_slot(state.equipment, slot, Equipped(next_stack)) })
                }
            }
        }
    }

    ## Sum stat bonuses from all equipped non-broken items (broken gear contributes 0).
    total_stats : State -> Stats
    total_stats = |state| List.fold(all_slots, zero_stats, |acc, slot| {
        match get_slot(state.equipment, slot) {
            Empty => acc
            Equipped(stack) => {
                if stack.def.max_durability > 0 and stack.durability == 0 {
                    acc
                } else {
                    add_stats(acc, stack.def.stats)
                }
            }
        }
    })

    ## Remaining unoccupied bag slots (saturating).
    remaining_slots : State -> U64
    remaining_slots = |state| sat_sub(state.max_slots, used_slots(state))

    ## Remaining bag weight capacity (saturating).
    remaining_weight : State -> U64
    remaining_weight = |state| sat_sub(state.max_weight, bag_weight(state))

    ## Whether the bag contains zero stacks.
    is_bag_empty : State -> Bool
    is_bag_empty = |state| used_slots(state) == 0

    ## Whether the bag has reached or exceeded its slot capacity.
    is_bag_full : State -> Bool
    is_bag_full = |state| used_slots(state) >= state.max_slots

    ## Whether at least one unit of item_id exists in either the bag or equipped slots.
    has_item : State, Str -> Bool
    has_item = |state, item_id| count_by_id_total(state, item_id) > 0

    ## Whether the given equipment slot currently holds an equipped item.
    is_slot_occupied : State, Slot -> Bool
    is_slot_occupied = |state, slot| match get_slot(state.equipment, slot) {
        Empty => Bool.False
        Equipped(_) => Bool.True
    }

    ## Total number of occupied equipment slots.
    equipped_count : State -> U64
    equipped_count = |state| List.fold(all_slots, 0, |acc, slot| {
        if is_slot_occupied(state, slot) { acc + 1 } else { acc }
    })

    ## Verify capacity, weight, stack, durability, and uniqueness invariants.
    invariants_hold : State -> Bool
    invariants_hold = |state| {
        slots_ok = List.len(state.bag) <= state.max_slots
        weight_ok = bag_weight(state) <= state.max_weight
        bag_items_ok = List.all(state.bag, |stack| {
            eff_max = effective_max_stack(stack.def)
            stack.quantity > 0 and
                stack.quantity <= eff_max and
                stack.durability <= stack.def.max_durability
        })
        eq_items_ok = List.all(all_slots, |slot| {
            match get_slot(state.equipment, slot) {
                Empty => Bool.True
                Equipped(stack) =>
                    stack.quantity == 1 and
                        stack.durability <= stack.def.max_durability and
                        stack.def.slot == Equip(slot)
            }
        })
        unique_bag_ok = List.all(state.bag, |stack| {
            if stack.def.unique { count_by_id_total(state, stack.def.id) == 1 } else { Bool.True }
        })
        unique_eq_ok = List.all(all_slots, |slot| {
            match get_slot(state.equipment, slot) {
                Empty => Bool.True
                Equipped(stack) =>
                    if stack.def.unique { count_by_id_total(state, stack.def.id) == 1 } else { Bool.True }
            }
        })
        slots_ok and weight_ok and bag_items_ok and eq_items_ok and unique_bag_ok and unique_eq_ok
    }
}

all_slots : List(Inventory.Slot)
all_slots = [Weapon, Armor, Helm, Ring, Trinket, Tool]

max_u64 : U64
max_u64 = 18446744073709551615

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

sat_add : U64, U64 -> U64
sat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }

sat_mul : U64, U64 -> U64
sat_mul = |a, b| {
    if a == 0 or b == 0 { 0 }
    else if max_u64 / a < b { max_u64 }
    else { a * b }
}

checked_mul : U64, U64 -> Try(U64, [Overflow])
checked_mul = |a, b| {
    if a == 0 or b == 0 { Ok(0) }
    else if max_u64 / a < b { Err(Overflow) }
    else { Ok(a * b) }
}

checked_add : U64, U64 -> Try(U64, [Overflow])
checked_add = |a, b| {
    if max_u64 - a < b { Err(Overflow) } else { Ok(a + b) }
}

sat_add_i64 : I64, I64 -> I64
sat_add_i64 = |a, b| {
    max_i64 = 9223372036854775807.I64
    min_i64 = -9223372036854775808.I64
    if b > 0 and a > max_i64 - b { max_i64 }
    else if b < 0 and a < min_i64 - b { min_i64 }
    else { a + b }
}

add_stats : Inventory.Stats, Inventory.Stats -> Inventory.Stats
add_stats = |a, b| {
    attack: sat_add_i64(a.attack, b.attack),
    defense: sat_add_i64(a.defense, b.defense),
    magic: sat_add_i64(a.magic, b.magic),
    speed: sat_add_i64(a.speed, b.speed),
    max_hp: sat_add_i64(a.max_hp, b.max_hp),
}

effective_max_stack : Inventory.ItemDef -> U64
effective_max_stack = |def| if def.unique { 1 } else { def.max_stack }

set_slot : Inventory.Equipment, Inventory.Slot, [Empty, Equipped(Inventory.ItemStack)] -> Inventory.Equipment
set_slot = |eq, slot, value| match slot {
    Weapon => { ..eq, weapon: value }
    Armor => { ..eq, armor: value }
    Helm => { ..eq, helm: value }
    Ring => { ..eq, ring: value }
    Trinket => { ..eq, trinket: value }
    Tool => { ..eq, tool: value }
}

add_stack : Inventory.State, Inventory.ItemStack -> Try(Inventory.State, [ZeroQuantity, DuplicateUnique, BagFull, OverWeight, InvalidMaxStack])
add_stack = |state, incoming| {
    eff_max = effective_max_stack(incoming.def)
    if incoming.quantity == 0 {
        Err(ZeroQuantity)
    } else if eff_max == 0 {
        Err(InvalidMaxStack)
    } else if incoming.def.unique and (incoming.quantity > 1 or Inventory.count_by_id_total(state, incoming.def.id) > 0) {
        Err(DuplicateUnique)
    } else {
        added_weight_res = checked_mul(incoming.def.weight, incoming.quantity)
        cur_weight = Inventory.bag_weight(state)
        match added_weight_res {
            Err(_) => Err(OverWeight)
            Ok(added_w) => match checked_add(cur_weight, added_w) {
                Err(_) => Err(OverWeight)
                Ok(next_w) => {
                    if next_w > state.max_weight {
                        Err(OverWeight)
                    } else {
                        # First fill existing matching stacks (only when stackable and matching durability).
                        filled = if !incoming.def.unique and eff_max > 1 {
                            List.fold(state.bag, { rem: incoming.quantity, out: [] }, |acc, stack| {
                                if acc.rem > 0 and
                                    stack.def.id == incoming.def.id and
                                    !stack.def.unique and
                                    stack.durability == incoming.durability and
                                    stack.quantity < eff_max {
                                    space = eff_max - stack.quantity
                                    take = min_u64(acc.rem, space)
                                    { rem: acc.rem - take, out: List.append(acc.out, { ..stack, quantity: stack.quantity + take }) }
                                } else {
                                    { ..acc, out: List.append(acc.out, stack) }
                                }
                            })
                        } else {
                            { rem: incoming.quantity, out: state.bag }
                        }
                        # Then allocate new slots for any remaining quantity.
                        final_bag_res = append_chunks(filled.out, incoming.def, incoming.durability, eff_max, filled.rem, state.max_slots)
                        match final_bag_res {
                            Err(BagFull) => Err(BagFull)
                            Ok(next_bag) => Ok({ ..state, bag: next_bag })
                        }
                    }
                }
            }
        }
    }
}

append_chunks : List(Inventory.ItemStack), Inventory.ItemDef, U64, U64, U64, U64 -> Try(List(Inventory.ItemStack), [BagFull])
append_chunks = |bag, def, durability, eff_max, rem, max_slots| {
    if rem == 0 {
        Ok(bag)
    } else if List.len(bag) >= max_slots {
        Err(BagFull)
    } else {
        chunk = min_u64(rem, eff_max)
        next_bag = List.append(bag, { def, quantity: chunk, durability })
        append_chunks(next_bag, def, durability, eff_max, rem - chunk, max_slots)
    }
}

remove_at : List(Inventory.ItemStack), U64 -> List(Inventory.ItemStack)
remove_at = |items, target| {
    List.fold(items, { idx: 0.U64, out: [] }, |acc, item| {
        if acc.idx == target {
            { idx: acc.idx + 1, out: acc.out }
        } else {
            { idx: acc.idx + 1, out: List.append(acc.out, item) }
        }
    }).out
}

set_at : List(Inventory.ItemStack), U64, Inventory.ItemStack -> List(Inventory.ItemStack)
set_at = |items, target, replacement| {
    List.fold(items, { idx: 0.U64, out: [] }, |acc, item| {
        chosen = if acc.idx == target { replacement } else { item }
        { idx: acc.idx + 1, out: List.append(acc.out, chosen) }
    }).out
}

expect {
    inv = Inventory.new(4, 20)
    Inventory.invariants_hold(inv)
        and Inventory.is_bag_empty(inv)
        and !Inventory.is_bag_full(inv)
        and Inventory.remaining_slots(inv) == 4
        and Inventory.remaining_weight(inv) == 20
        and Inventory.equipped_count(inv) == 0
        and !Inventory.is_slot_occupied(inv, Weapon)
}

expect {
    potion : Inventory.ItemDef
    potion = {
        id: "potion",
        name: "Health Potion",
        weight: 2,
        max_stack: 3,
        unique: Bool.False,
        slot: None,
        stats: Inventory.zero_stats,
        max_durability: 0,
        tags: ["consumable"],
    }
    relic : Inventory.ItemDef
    relic = {
        id: "relic",
        name: "Sun Relic",
        weight: 5,
        max_stack: 1,
        unique: Bool.True,
        slot: None,
        stats: Inventory.zero_stats,
        max_durability: 0,
        tags: ["quest"],
    }
    inv0 = Inventory.new(2, 12)
    step1 = Inventory.add_item(inv0, potion, 2)
    step2 = match step1 {
        Ok(s) => Inventory.add_item(s, potion, 2)
        Err(_) => Err(BagFull)
    }
    match step2 {
        Err(_) => Bool.False
        Ok(s2) => {
            dup_relic = match Inventory.add_item(inv0, relic, 1) {
                Ok(sr) => match Inventory.add_item(sr, relic, 1) {
                    Err(DuplicateUnique) => Bool.True
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            overweight = match Inventory.add_item(s2, relic, 1) {
                Err(OverWeight) => Bool.True
                _ => Bool.False
            }
            Inventory.invariants_hold(s2)
                and Inventory.used_slots(s2) == 2
                and Inventory.is_bag_full(s2)
                and Inventory.remaining_slots(s2) == 0
                and Inventory.remaining_weight(s2) == 4
                and Inventory.has_item(s2, "potion")
                and Inventory.count_by_id(s2, "potion") == 4
                and dup_relic
                and overweight
        }
    }
}

expect {
    sword : Inventory.ItemDef
    sword = {
        id: "iron_sword",
        name: "Iron Sword",
        weight: 6,
        max_stack: 1,
        unique: Bool.False,
        slot: Equip(Weapon),
        stats: { attack: 12, defense: 0, magic: 0, speed: -1, max_hp: 0 },
        max_durability: 10,
        tags: ["weapon"],
    }
    inv0 = Inventory.new(2, 10)
    res = match Inventory.add_item(inv0, sword, 1) {
        Ok(s1) => Inventory.equip_from_bag(s1, 0)
        Err(_) => Err(InvalidIndex)
    }
    match res {
        Err(_) => Bool.False
        Ok(eq) => {
            wear_res = Inventory.damage_equipped_durability(eq, Weapon, 10)
            match wear_res {
                Err(_) => Bool.False
                Ok(broken_out) => {
                    repaired_ok = match Inventory.repair_equipped(broken_out.state, Weapon, 4) {
                        Ok(rep) => Inventory.total_stats(rep).attack == 12 and Inventory.invariants_hold(rep)
                        Err(_) => Bool.False
                    }
                    Inventory.invariants_hold(eq)
                        and Inventory.is_bag_empty(eq)
                        and Inventory.is_slot_occupied(eq, Weapon)
                        and Inventory.equipped_count(eq) == 1
                        and Inventory.has_item(eq, "iron_sword")
                        and Inventory.total_stats(eq).attack == 12
                        and broken_out.broken
                        and Inventory.total_stats(broken_out.state).attack == 0
                        and repaired_ok
                }
            }
        }
    }
}
