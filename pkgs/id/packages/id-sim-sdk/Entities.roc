## Generational entity identity for a bounded simulation.
## Handles apply only to the registry lineage that issued them.
Entities := {}.{
    Handle := { id : U64, generation : U64 }.{}
    Slot := [Alive(U64), Available(U64), Exhausted].{}
    Registry := { slots : List(Slot), recycled : List(U64), limit : U64, alive_count : U64 }.{}

    empty : U64 -> Try(Registry, [InvalidLimit])
    empty = |limit|
        if limit == 0 or limit > 65536 { Err(InvalidLimit) }
        else { Ok({ slots: [], recycled: [], limit: limit, alive_count: 0 }) }

    count : Registry -> U64
    count = |registry| registry.alive_count

    ## Configured maximum number of slots in this registry.
    capacity : Registry -> U64
    capacity = |registry| registry.limit

    ## Whether no entities are currently live.
    is_empty : Registry -> Bool
    is_empty = |registry| registry.alive_count == 0

    ## Number of retired slots available for immediate generational reuse.
    recycled_count : Registry -> U64
    recycled_count = |registry| List.len(registry.recycled)

    ## Number of slots permanently exhausted at the U64 generation ceiling.
    exhausted_count : Registry -> U64
    exhausted_count = |registry| {
        List.fold(registry.slots, 0, |acc, slot| match slot {
            Slot.Exhausted => acc + 1
            _ => acc
        })
    }

    ## Remaining spawnable slots (both recycled and unallocated) before Full.
    remaining_capacity : Registry -> U64
    remaining_capacity = |registry| {
        allocated = List.len(registry.slots)
        unallocated = if allocated < registry.limit { registry.limit - allocated } else { 0 }
        List.len(registry.recycled) + unallocated
    }

    ## Whether the next spawn call will fail with Full.
    is_full : Registry -> Bool
    is_full = |registry| remaining_capacity(registry) == 0

    ## Current live generation for a raw slot ID, or NotLive if absent/retired/exhausted.
    generation_of : Registry, U64 -> Try(U64, [NotLive])
    generation_of = |registry, id| match List.get(registry.slots, id) {
        Ok(Slot.Alive(generation)) => Ok(generation)
        _ => Err(NotLive)
    }

    is_live : Registry, Handle -> Bool
    is_live = |registry, handle| match List.get(registry.slots, handle.id) {
        Ok(Slot.Alive(current)) => current == handle.generation
        _ => Bool.False
    }

    ## Project the current live IDs and generations in increasing slot order.
    ## The cap bounds output; return no partial roster when the limit is too
    ## small. Handles are still meaningful only in this registry's lineage.
    live_handles : Registry, U64 -> Try(List(Handle), [OverBudget])
    live_handles = |registry, max_handles| {
        if registry.alive_count > max_handles { Err(OverBudget) }
        else {
            scanned = List.fold(registry.slots, { next_id: 0, handles: List.with_capacity(registry.alive_count) }, |result, slot| {
                handles = match slot {
                    Slot.Alive(generation) => List.append(result.handles, { id: result.next_id, generation })
                    _ => result.handles
                }
                { next_id: result.next_id + 1, handles }
            })
            Ok(scanned.handles)
        }
    }

    ## Reuse the most recently released slot, or allocate a new ID.
    spawn : Registry -> Try({ registry : Registry, handle : Handle }, [Full])
    spawn = |registry| match List.last(registry.recycled) {
        Ok(reusable) => reuse(registry, reusable)
        Err(_) => {
            fresh = List.len(registry.slots)
            if fresh >= registry.limit { Err(Full) }
            else {
                Ok({
                    registry: { ..registry, slots: List.append(registry.slots, Slot.Alive(1)), alive_count: registry.alive_count + 1 },
                    handle: { id: fresh, generation: 1 },
                })
            }
        }
    }

    ## Stale, released, and unknown handles are refused. A generation at
    ## the U64 maximum exhausts that slot rather than wrapping to zero.
    retire : Registry, Handle -> Try(Registry, [Stale])
    retire = |registry, handle| {
        if !is_live(registry, handle) { Err(Stale) }
        else {
            exhausted = handle.generation == 18446744073709551615
            slot = if exhausted { Slot.Exhausted } else { Slot.Available(handle.generation + 1) }
            match List.set(registry.slots, handle.id, slot) {
                Err(_) => Err(Stale)
                Ok(slots) => {
                    recycled = if exhausted { registry.recycled } else { List.append(registry.recycled, handle.id) }
                    Ok({ ..registry, slots, recycled, alive_count: registry.alive_count - 1 })
                }
            }
        }
    }

    reuse : Registry, U64 -> Try({ registry : Registry, handle : Handle }, [Full])
    reuse = |registry, id| match List.get(registry.slots, id) {
        Ok(Slot.Available(generation)) =>
            match List.set(registry.slots, id, Slot.Alive(generation)) {
                Err(_) => Err(Full)
                Ok(slots) => Ok({
                    registry: { ..registry, slots, recycled: List.drop_last(registry.recycled, 1), alive_count: registry.alive_count + 1 },
                    handle: { id: id, generation: generation },
                })
            }
        _ => Err(Full)
    }
}

exhaustion_fixture : Entities.Registry
exhaustion_fixture = { slots: [Entities.Slot.Alive(18446744073709551615)], recycled: [], limit: 1, alive_count: 1 }

expect match Entities.retire(exhaustion_fixture, { id: 0, generation: 18446744073709551615 }) {
    Err(_) => Bool.False
    Ok(released) => match Entities.spawn(released) {
        Err(Full) => Entities.count(released) == 0 and !Entities.is_live(released, { id: 0, generation: 0 })
        Ok(_) => Bool.False
    }
}

expect {
    empty_registry = Entities.empty(3) ?? crash "valid limit"
    first = Entities.spawn(empty_registry) ?? crash "first slot"
    second = Entities.spawn(first.registry) ?? crash "second slot"
    third = Entities.spawn(second.registry) ?? crash "third slot"
    with_gap = Entities.retire(third.registry, second.handle) ?? crash "retire live slot"
    recycled = Entities.spawn(with_gap) ?? crash "reuse slot"
    match (Entities.live_handles(with_gap, 2), Entities.live_handles(recycled.registry, 3)) {
        (Ok(older), Ok(newer)) => {
            List.map(older, |h| h.id) == [0, 2]
                and List.map(newer, |h| h.id) == [0, 1, 2]
                and List.map(newer, |h| h.generation) == [1, 2, 1]
                and !Entities.is_live(recycled.registry, second.handle)
        }
        _ => Bool.False
    }
}

expect {
    no_slots = Entities.empty(1) ?? crash "valid limit"
    populated = Entities.spawn(no_slots) ?? crash "valid slot"
    match (Entities.live_handles(no_slots, 0), Entities.live_handles(populated.registry, 0)) {
        (Ok(handles), Err(OverBudget)) => List.is_empty(handles)
        _ => Bool.False
    }
}

expect {
    reg0 = Entities.empty(2) ?? crash "valid limit"
    s1 = Entities.spawn(reg0) ?? crash "first spawn"
    s2 = Entities.spawn(s1.registry) ?? crash "second spawn"
    after_retire = Entities.retire(s2.registry, s1.handle) ?? crash "retire first"
    Entities.capacity(reg0) == 2
        and Entities.is_empty(reg0)
        and !Entities.is_full(reg0)
        and Entities.remaining_capacity(reg0) == 2
        and Entities.is_full(s2.registry)
        and Entities.remaining_capacity(s2.registry) == 0
        and Entities.recycled_count(after_retire) == 1
        and Entities.remaining_capacity(after_retire) == 1
        and Entities.exhausted_count(after_retire) == 0
        and Entities.generation_of(after_retire, s2.handle.id) == Ok(1)
        and Entities.generation_of(after_retire, s1.handle.id) == Err(NotLive)
}

expect match Entities.retire(exhaustion_fixture, { id: 0, generation: 18446744073709551615 }) {
    Err(_) => Bool.False
    Ok(released) =>
        Entities.exhausted_count(released) == 1
            and Entities.recycled_count(released) == 0
            and Entities.remaining_capacity(released) == 0
            and Entities.is_full(released)
}
