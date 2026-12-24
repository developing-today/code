## NPC definitions, schedule-driven locations, disposition/reputation, conditioned dialogue, vendor stock, and quest-giver hooks.
Npc := {}.{
    ScheduleEntry : {
        start_tick : U64,
        end_tick : U64,
        location : Str,
        activity : Str,
    }

    Disposition : [Hostile, Unfriendly, Neutral, Friendly, Allied]

    Condition : {
        min_reputation : I64,
        max_reputation : I64,
        required_flags : List(Str),
        forbidden_flags : List(Str),
        required_location : [Any, At(Str)],
        min_tick : [Any, At(U64)],
        max_tick : [Any, At(U64)],
    }

    DialogueLine : {
        id : Str,
        text : Str,
        priority : I64,
        condition : Condition,
    }

    VendorItem : {
        item_id : Str,
        price : U64,
        stock : U64,
        min_reputation : I64,
    }

    QuestHook : {
        quest_id : Str,
        role : [Giver, TurnIn, Both],
        min_reputation : I64,
        required_flags : List(Str),
    }

    NpcDef : {
        id : Str,
        name : Str,
        default_location : Str,
        cycle_len : U64,
        schedule : List(ScheduleEntry),
        dialogues : List(DialogueLine),
        vendor_stock : List(VendorItem),
        quest_hooks : List(QuestHook),
    }

    State : {
        def : NpcDef,
        reputation : I64,
        min_rep : I64,
        max_rep : I64,
        current_location : Str,
        current_activity : Str,
        stock : List(VendorItem),
        talked_count : U64,
    }

    WorldContext : {
        tick : U64,
        flags : List(Str),
    }

    default_condition : Condition
    default_condition = {
        min_reputation: -1000,
        max_reputation: 1000,
        required_flags: [],
        forbidden_flags: [],
        required_location: Any,
        min_tick: Any,
        max_tick: Any,
    }

    ## Initialize NPC state with reputation clamped to [-100, 100].
    new : NpcDef, I64 -> State
    new = |def, initial_rep| {
        def,
        reputation: clamp_i64(initial_rep, -100, 100),
        min_rep: -100,
        max_rep: 100,
        current_location: def.default_location,
        current_activity: "idle",
        stock: def.vendor_stock,
        talked_count: 0,
    }

    ## Initialize NPC state with explicit reputation bounds.
    new_with_bounds : NpcDef, I64, I64, I64 -> Try(State, [InvalidBounds])
    new_with_bounds = |def, initial_rep, min_rep, max_rep| {
        if min_rep > max_rep {
            Err(InvalidBounds)
        } else {
            Ok({
                def,
                reputation: clamp_i64(initial_rep, min_rep, max_rep),
                min_rep,
                max_rep,
                current_location: def.default_location,
                current_activity: "idle",
                stock: def.vendor_stock,
                talked_count: 0,
            })
        }
    }

    ## Map numeric reputation to discrete disposition tier.
    disposition : State -> Disposition
    disposition = |state| {
        if state.reputation < -50 { Hostile }
        else if state.reputation < -10 { Unfriendly }
        else if state.reputation <= 25 { Neutral }
        else if state.reputation <= 70 { Friendly }
        else { Allied }
    }

    ## Adjust reputation by delta, saturating and clamping to [min_rep, max_rep].
    adjust_reputation : State, I64 -> State
    adjust_reputation = |state, delta| {
        raw = sat_add_i64(state.reputation, delta)
        { ..state, reputation: clamp_i64(raw, state.min_rep, state.max_rep) }
    }

    ## Evaluate the NPC's schedule at tick (modulo cycle_len when cycle_len > 0).
    location_at : NpcDef, U64 -> { location : Str, activity : Str }
    location_at = |def, tick| {
        effective = if def.cycle_len > 0 { tick % def.cycle_len } else { tick }
        found = List.fold_until(def.schedule, None, |_, entry| {
            if effective >= entry.start_tick and effective < entry.end_tick {
                Break(Found({ location: entry.location, activity: entry.activity }))
            } else {
                Continue(None)
            }
        })
        match found {
            Found(place) => place
            None => { location: def.default_location, activity: "idle" }
        }
    }

    ## Update the NPC's current location and activity from its schedule for the given tick.
    advance_to_tick : State, U64 -> State
    advance_to_tick = |state, tick| {
        place = location_at(state.def, tick)
        { ..state, current_location: place.location, current_activity: place.activity }
    }

    ## Select the highest-priority dialogue line whose conditions match state and world context.
    ## On equal priority, the earliest matching entry wins deterministically.
    lookup_dialogue : State, WorldContext -> Try(DialogueLine, [NoMatchingDialogue])
    lookup_dialogue = |state, ctx| {
        best = List.fold(state.def.dialogues, None, |acc, line| {
            if condition_matches(line.condition, state, ctx) {
                match acc {
                    None => Some(line)
                    Some(prev) => if line.priority > prev.priority { Some(line) } else { Some(prev) }
                }
            } else {
                acc
            }
        })
        match best {
            Some(line) => Ok(line)
            None => Err(NoMatchingDialogue)
        }
    }

    ## Look up the matching dialogue line and increment talked_count.
    talk : State, WorldContext -> Try({ state : State, line : DialogueLine }, [NoMatchingDialogue])
    talk = |state, ctx| {
        match lookup_dialogue(state, ctx) {
            Err(e) => Err(e)
            Ok(line) => Ok({ state: { ..state, talked_count: sat_add(state.talked_count, 1) }, line })
        }
    }

    ## Return vendor items currently in stock and unlocked at the NPC's reputation level.
    available_vendor_items : State -> List(VendorItem)
    available_vendor_items = |state| List.fold(state.stock, [], |acc, item| {
        if item.stock > 0 and state.reputation >= item.min_reputation {
            List.append(acc, item)
        } else {
            acc
        }
    })

    ## Buy quantity of item_id from vendor using player_gold. All checks run atomically.
    buy_item : State, Str, U64, U64 -> Try({ state : State, remaining_gold : U64, total_cost : U64 }, [ItemNotFound, ZeroQuantity, InsufficientReputation, OutOfStock, InsufficientGold, CostOverflow])
    buy_item = |state, item_id, quantity, player_gold| {
        if quantity == 0 {
            Err(ZeroQuantity)
        } else {
            match find_vendor_index(state.stock, item_id) {
                Err(_) => Err(ItemNotFound)
                Ok(idx) => match List.get(state.stock, idx) {
                    Err(_) => Err(ItemNotFound)
                    Ok(item) => {
                        if state.reputation < item.min_reputation {
                            Err(InsufficientReputation)
                        } else if item.stock < quantity {
                            Err(OutOfStock)
                        } else {
                            match checked_mul(item.price, quantity) {
                                Err(_) => Err(CostOverflow)
                                Ok(total_cost) => {
                                    if player_gold < total_cost {
                                        Err(InsufficientGold)
                                    } else {
                                        next_item = { ..item, stock: item.stock - quantity }
                                        next_stock = set_vendor_at(state.stock, idx, next_item)
                                        Ok({
                                            state: { ..state, stock: next_stock },
                                            remaining_gold: player_gold - total_cost,
                                            total_cost,
                                        })
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Restock an existing vendor item (saturating at U64 max).
    sell_item : State, Str, U64 -> Try(State, [ItemNotFound, ZeroQuantity])
    sell_item = |state, item_id, quantity| {
        if quantity == 0 {
            Err(ZeroQuantity)
        } else {
            match find_vendor_index(state.stock, item_id) {
                Err(_) => Err(ItemNotFound)
                Ok(idx) => match List.get(state.stock, idx) {
                    Err(_) => Err(ItemNotFound)
                    Ok(item) => {
                        next_item = { ..item, stock: sat_add(item.stock, quantity) }
                        Ok({ ..state, stock: set_vendor_at(state.stock, idx, next_item) })
                    }
                }
            }
        }
    }

    ## Return all quest hooks unlocked by current reputation and world flags.
    available_quest_hooks : State, List(Str) -> List(QuestHook)
    available_quest_hooks = |state, flags| List.fold(state.def.quest_hooks, [], |acc, hook| {
        rep_ok = state.reputation >= hook.min_reputation
        flags_ok = List.all(hook.required_flags, |req| has_flag(flags, req))
        if rep_ok and flags_ok { List.append(acc, hook) } else { acc }
    })

    quests_to_give : State, List(Str) -> List(Str)
    quests_to_give = |state, flags| List.fold(available_quest_hooks(state, flags), [], |acc, hook| {
        match hook.role {
            Giver => List.append(acc, hook.quest_id)
            Both => List.append(acc, hook.quest_id)
            TurnIn => acc
        }
    })

    quests_to_turn_in : State, List(Str) -> List(Str)
    quests_to_turn_in = |state, flags| List.fold(available_quest_hooks(state, flags), [], |acc, hook| {
        match hook.role {
            TurnIn => List.append(acc, hook.quest_id)
            Both => List.append(acc, hook.quest_id)
            Giver => acc
        }
    })
}

max_u64 : U64
max_u64 = 18446744073709551615

sat_add : U64, U64 -> U64
sat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }

checked_mul : U64, U64 -> Try(U64, [Overflow])
checked_mul = |a, b| {
    if a == 0 or b == 0 { Ok(0) }
    else if max_u64 / a < b { Err(Overflow) }
    else { Ok(a * b) }
}

sat_add_i64 : I64, I64 -> I64
sat_add_i64 = |a, b| {
    max_i64 = 9223372036854775807.I64
    min_i64 = -9223372036854775808.I64
    if b > 0 and a > max_i64 - b { max_i64 }
    else if b < 0 and a < min_i64 - b { min_i64 }
    else { a + b }
}

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |value, lo, hi| if value < lo { lo } else if value > hi { hi } else { value }

has_flag : List(Str), Str -> Bool
has_flag = |flags, target| List.any(flags, |f| f == target)

condition_matches : Npc.Condition, Npc.State, Npc.WorldContext -> Bool
condition_matches = |cond, state, ctx| {
    rep_ok = state.reputation >= cond.min_reputation and state.reputation <= cond.max_reputation
    req_ok = List.all(cond.required_flags, |req| has_flag(ctx.flags, req))
    forb_ok = List.all(cond.forbidden_flags, |forb| !has_flag(ctx.flags, forb))
    loc_ok = match cond.required_location {
        Any => Bool.True
        At(loc) => state.current_location == loc
    }
    min_tick_ok = match cond.min_tick {
        Any => Bool.True
        At(t) => ctx.tick >= t
    }
    max_tick_ok = match cond.max_tick {
        Any => Bool.True
        At(t) => ctx.tick <= t
    }
    rep_ok and req_ok and forb_ok and loc_ok and min_tick_ok and max_tick_ok
}

find_vendor_index : List(Npc.VendorItem), Str -> Try(U64, [NotFound])
find_vendor_index = |items, target_id| {
    res = List.fold_until(items, { idx: 0.U64, found: Bool.False }, |acc, item| {
        if item.item_id == target_id {
            Break({ idx: acc.idx, found: Bool.True })
        } else {
            Continue({ idx: acc.idx + 1, found: Bool.False })
        }
    })
    if res.found { Ok(res.idx) } else { Err(NotFound) }
}

set_vendor_at : List(Npc.VendorItem), U64, Npc.VendorItem -> List(Npc.VendorItem)
set_vendor_at = |items, target, replacement| {
    List.fold(items, { idx: 0.U64, out: [] }, |acc, item| {
        chosen = if acc.idx == target { replacement } else { item }
        { idx: acc.idx + 1, out: List.append(acc.out, chosen) }
    }).out
}
