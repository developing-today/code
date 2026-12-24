import Entities
import SparseSet

## One typed component column tied to generational entity lifetimes.
ComponentWorld(a) := { registry : Entities.Registry, components : SparseSet(a) }.{
    ## Maximum rows accepted in one bounded put_rows or select_rows call.
    max_batch_rows : U64
    max_batch_rows = 256

    empty : U64, U64 -> Try(ComponentWorld(a), [InvalidLimits])
    empty = |entity_limit, component_limit| match (Entities.empty(entity_limit), SparseSet.empty(entity_limit, component_limit)) {
        (Ok(registry), Ok(components)) => Ok({ registry: registry, components: components })
        _ => Err(InvalidLimits)
    }

    entity_count : ComponentWorld(a) -> U64
    entity_count = |world| Entities.count(world.registry)

    component_count : ComponentWorld(a) -> U64
    component_count = |world| SparseSet.len(world.components)

    ## Count live entities that do not currently own a component.
    bare_entity_count : ComponentWorld(a) -> U64
    bare_entity_count = |world| entity_count(world) - component_count(world)

    is_empty : ComponentWorld(a) -> Bool
    is_empty = |world| entity_count(world) == 0

    is_live : ComponentWorld(a), Entities.Handle -> Bool
    is_live = |world, handle| Entities.is_live(world.registry, handle)

    spawn : ComponentWorld(a) -> Try({ world : ComponentWorld(a), handle : Entities.Handle }, [Full])
    spawn = |world| match Entities.spawn(world.registry) {
        Err(Full) => Err(Full)
        Ok(created) => Ok({ world: { ..world, registry: created.registry }, handle: created.handle })
    }

    ## Atomically spawn a live entity and attach an initial component.
    ## Returns Err(Full) without leaking a bare entity if component capacity is full.
    spawn_with : ComponentWorld(a), a -> Try({ world : ComponentWorld(a), handle : Entities.Handle }, [Full])
    spawn_with = |world, value| match spawn(world) {
        Err(Full) => Err(Full)
        Ok(created) => match put(created.world, created.handle, value) {
            Ok(next) => Ok({ world: next, handle: created.handle })
            Err(_) => Err(Full)
        }
    }

    ## Return Bool.True iff the handle is live and currently owns a component.
    has_component : ComponentWorld(a), Entities.Handle -> Bool
    has_component = |world, handle| match get(world, handle) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Do not use a bare entity ID as authority to read a component.
    get : ComponentWorld(a), Entities.Handle -> Try(a, [Stale, Missing])
    get = |world, handle| {
        if !is_live(world, handle) { Err(Stale) }
        else {
            match SparseSet.get(world.components, handle.id) {
                Ok(value) => Ok(value)
                Err(Missing) => Err(Missing)
                Err(Outside) => Err(Stale)
            }
        }
    }

    ## Read a live entity's component, or return the caller's fallback when bare or stale.
    get_or : ComponentWorld(a), Entities.Handle, a -> a
    get_or = |world, handle, fallback| match get(world, handle) {
        Ok(value) => value
        Err(_) => fallback
    }

    put : ComponentWorld(a), Entities.Handle, a -> Try(ComponentWorld(a), [Stale, Full])
    put = |world, handle, value| {
        if !is_live(world, handle) { Err(Stale) }
        else {
            match SparseSet.put(world.components, handle.id, value) {
                Ok(components) => Ok({ ..world, components })
                Err(Full) => Err(Full)
                Err(Outside) => Err(Stale)
            }
        }
    }

    ## Transform an existing component on a live entity without exposing partial state.
    update : ComponentWorld(a), Entities.Handle, (a -> a) -> Try(ComponentWorld(a), [Stale, Missing, Full])
    update = |world, handle, transform| match get(world, handle) {
        Err(Stale) => Err(Stale)
        Err(Missing) => Err(Missing)
        Ok(current) => match put(world, handle, transform(current)) {
            Ok(next) => Ok(next)
            Err(Stale) => Err(Stale)
            Err(Full) => Err(Full)
        }
    }

    ## Apply a bounded edit list for current handles from this registry,
    ## in strictly increasing entity-ID order. Errors expose no partial world.
    ## As with select_rows, at most 256 rows are accepted in one call.
    put_rows : ComponentWorld(a), List({ handle : Entities.Handle, value : a }), U64 -> Try(ComponentWorld(a), [OverBudget, NonIncreasing, Stale, Full])
    put_rows = |world, edits, max_rows| {
        requested = List.len(edits)
        if requested > max_rows or requested > max_batch_rows { Err(OverBudget) }
        else {
            applied = List.fold_until(edits, Ok({ prior: 0, first: Bool.True, next: world }), |progress, edit| match progress {
                Err(reason) => Break(Err(reason))
                Ok(state) => {
                    if !state.first and edit.handle.id <= state.prior { Break(Err(NonIncreasing)) }
                    else match put(state.next, edit.handle, edit.value) {
                        Err(Stale) => Break(Err(Stale))
                        Err(Full) => Break(Err(Full))
                        Ok(next) => Continue(Ok({ prior: edit.handle.id, first: Bool.False, next }))
                    }
                }
            })
            match applied {
                Err(reason) => Err(reason)
                Ok(state) => Ok(state.next)
            }
        }
    }

    ## Remove one component without retiring its entity. Return the
    ## previous value and keep the live handle available for later put.
    take_component : ComponentWorld(a), Entities.Handle ->
        Try({ world : ComponentWorld(a), value : a }, [Stale, Missing])
    take_component = |world, handle| {
        if !is_live(world, handle) { Err(Stale) }
        else match SparseSet.remove(world.components, handle.id) {
            Ok(removed) => Ok({ world: { ..world, components: removed.store }, value: removed.value })
            Err(Missing) => Err(Missing)
            Err(Outside) => Err(Stale)
        }
    }

    ## Idempotently clear a component on a live entity without retiring it.
    ## Succeeds unchanged when the entity is live and bare, and rejects stale handles.
    remove_component : ComponentWorld(a), Entities.Handle -> Try(ComponentWorld(a), [Stale])
    remove_component = |world, handle| match take_component(world, handle) {
        Ok(removed) => Ok(removed.world)
        Err(Missing) => Ok(world)
        Err(Stale) => Err(Stale)
    }

    ## Exchange the existing components of two live entities in this
    ## registry. A recycled ID is not a substitute for a live handle.
    swap_components : ComponentWorld(a), Entities.Handle, Entities.Handle -> Try(ComponentWorld(a), [Stale, Missing])
    swap_components = |world, left, right| {
        if !is_live(world, left) or !is_live(world, right) { Err(Stale) }
        else match SparseSet.swap_values(world.components, left.id, right.id) {
            Ok(components) => Ok({ ..world, components })
            Err(Missing) => Err(Missing)
            Err(Outside) => Err(Stale)
        }
    }

    ## Stable read-only component rows for a locally owned world. Keep
    ## current generations and skip entities without a component.
    ## Interpret the roster only in its originating registry lineage.
    ## Bound both the live roster scanned and the component rows returned.
    component_rows : ComponentWorld(a), U64, U64 -> Try(List({ handle : Entities.Handle, value : a }), [OverBudget, Inconsistent])
    component_rows = |world, max_entities, max_components| {
        if component_count(world) > max_components { Err(OverBudget) }
        else match Entities.live_handles(world.registry, max_entities) {
            Err(OverBudget) => Err(OverBudget)
            Ok(handles) => {
                found = List.fold_until(handles, Ok(List.with_capacity(component_count(world))), |progress, handle| match progress {
                    Err(reason) => Break(Err(reason))
                    Ok(rows) => match get(world, handle) {
                        Err(Missing) => Continue(Ok(rows))
                        Err(Stale) => Break(Err(Inconsistent))
                        Ok(value) => Continue(Ok(List.append(rows, { handle, value })))
                    }
                })
                match found {
                    Err(reason) => Err(reason)
                    Ok(rows) => if List.len(rows) == component_count(world) { Ok(rows) } else { Err(Inconsistent) }
                }
            }
        }
    }

    ## Read a known selection without scanning the registry. Supply current
    ## handles from the same registry, sorted by strictly increasing ID.
    ## Both the caller's budget and the SDK limit of 256 selections apply.
    select_rows : ComponentWorld(a), List(Entities.Handle), U64 -> Try(List({ handle : Entities.Handle, value : a }), [OverBudget, NonIncreasing, Stale, Missing])
    select_rows = |world, handles, max_rows| {
        requested = List.len(handles)
        if requested > max_rows or requested > max_batch_rows { Err(OverBudget) }
        else {
            found = List.fold_until(handles, Ok({ prior: 0, first: Bool.True, rows: List.with_capacity(requested) }), |progress, handle| match progress {
                Err(reason) => Break(Err(reason))
                Ok(state) => {
                    if !state.first and handle.id <= state.prior { Break(Err(NonIncreasing)) }
                    else match get(world, handle) {
                        Err(Stale) => Break(Err(Stale))
                        Err(Missing) => Break(Err(Missing))
                        Ok(value) => Continue(Ok({ prior: handle.id, first: Bool.False, rows: List.append(state.rows, { handle, value }) }))
                    }
                }
            })
            match found {
                Err(reason) => Err(reason)
                Ok(state) => Ok(state.rows)
            }
        }
    }

    ## Retiring a live entity also discards its component, if present.
    ## Returning a new combined value makes the reuse boundary atomic.
    retire : ComponentWorld(a), Entities.Handle -> Try(ComponentWorld(a), [Stale])
    retire = |world, handle| match Entities.retire(world.registry, handle) {
        Err(Stale) => Err(Stale)
        Ok(registry) => match SparseSet.remove(world.components, handle.id) {
            Ok(removed) => Ok({ registry: registry, components: removed.store })
            Err(Missing) => Ok({ ..world, registry })
            Err(Outside) => Err(Stale)
        }
    }
}

expect {
    empty_world = ComponentWorld.empty(3, 2) ?? crash "valid capacities"
    first = ComponentWorld.spawn(empty_world) ?? crash "spare slot"
    second = ComponentWorld.spawn(first.world) ?? crash "spare slot"
    third = ComponentWorld.spawn(second.world) ?? crash "spare slot"
    with_high = ComponentWorld.put(third.world, third.handle, "high") ?? crash "component space"
    with_both = ComponentWorld.put(with_high, first.handle, "old") ?? crash "component space"
    removed = ComponentWorld.retire(with_both, first.handle) ?? crash "first handle is live"
    reused = ComponentWorld.spawn(removed) ?? crash "recycled slot"
    current = ComponentWorld.put(reused.world, reused.handle, "new") ?? crash "component space"
    match (ComponentWorld.component_rows(with_both, 3, 2), ComponentWorld.component_rows(current, 3, 2)) {
        (Ok(older), Ok(newer)) => {
            List.map(older, |row| row.value) == ["old", "high"]
                and List.map(newer, |row| row.value) == ["new", "high"]
                and List.map(newer, |row| row.handle.id) == [0, 2]
                and List.map(newer, |row| row.handle.generation) == [2, 1]
        }
        _ => Bool.False
    }
}

expect {
    empty_world = ComponentWorld.empty(2, 1) ?? crash "valid capacities"
    owner = ComponentWorld.spawn(empty_world) ?? crash "spare slot"
    peer = ComponentWorld.spawn(owner.world) ?? crash "spare slot"
    data = ComponentWorld.put(peer.world, owner.handle, "component") ?? crash "component space"
    match (ComponentWorld.component_rows(data, 2, 0), ComponentWorld.component_rows(data, 1, 1)) {
        (Err(OverBudget), Err(OverBudget)) => Bool.True
        _ => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(4, 3) ?? crash "valid capacities"
    first = ComponentWorld.spawn(fresh) ?? crash "free first"
    second = ComponentWorld.spawn(first.world) ?? crash "free second"
    third = ComponentWorld.spawn(second.world) ?? crash "free third"
    data1 = ComponentWorld.put(third.world, second.handle, "not selected") ?? crash "spare component"
    data2 = ComponentWorld.put(data1, third.handle, "last") ?? crash "spare component"
    data3 = ComponentWorld.put(data2, first.handle, "first") ?? crash "spare component"
    match ComponentWorld.select_rows(data3, [first.handle, third.handle], 2) {
        Ok(rows) => List.map(rows, |row| row.value) == ["first", "last"]
            and List.map(rows, |row| row.handle.id) == [0, 2]
            and ComponentWorld.component_count(data3) == 3
        Err(_) => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(2, 2) ?? crash "valid capacities"
    first = ComponentWorld.spawn(fresh) ?? crash "free first"
    second = ComponentWorld.spawn(first.world) ?? crash "free second"
    data1 = ComponentWorld.put(second.world, first.handle, "first") ?? crash "spare component"
    data2 = ComponentWorld.put(data1, second.handle, "second") ?? crash "spare component"
    match (
        ComponentWorld.select_rows(data2, [first.handle, first.handle], 2),
        ComponentWorld.select_rows(data2, [second.handle, first.handle], 2),
        ComponentWorld.select_rows(data2, [first.handle, second.handle], 1),
        ComponentWorld.select_rows(data2, List.repeat(first.handle, 257), 257),
    ) {
        (Err(NonIncreasing), Err(NonIncreasing), Err(OverBudget), Err(OverBudget)) => Bool.True
        _ => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(2, 1) ?? crash "valid capacities"
    first = ComponentWorld.spawn(fresh) ?? crash "free first"
    second = ComponentWorld.spawn(first.world) ?? crash "free second"
    discarded = ComponentWorld.retire(second.world, first.handle) ?? crash "live handle"
    recycled = ComponentWorld.spawn(discarded) ?? crash "recycled handle"
    data = ComponentWorld.put(recycled.world, recycled.handle, "new value") ?? crash "spare component"
    match (
        ComponentWorld.select_rows(data, [first.handle], 1),
        ComponentWorld.select_rows(data, [recycled.handle, second.handle], 2),
        ComponentWorld.select_rows(data, [], 0),
    ) {
        (Err(Stale), Err(Missing), Ok(rows)) => List.is_empty(rows)
            and ComponentWorld.get(data, recycled.handle) == Ok("new value")
        _ => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(2, 1) ?? crash "valid capacities"
    created = ComponentWorld.spawn_with(fresh, 10) ?? crash "first entity with component"
    bumped = ComponentWorld.update(created.world, created.handle, |v| v + 5) ?? crash "live component"
    match ComponentWorld.spawn_with(bumped, 99) {
        Err(Full) => ComponentWorld.is_empty(fresh)
            and !ComponentWorld.is_empty(bumped)
            and ComponentWorld.has_component(bumped, created.handle)
            and ComponentWorld.entity_count(bumped) == 1
            and ComponentWorld.get(bumped, created.handle) == Ok(15)
        Ok(_) => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(2, 2) ?? crash "valid capacities"
    bare = ComponentWorld.spawn(fresh) ?? crash "bare entity"
    retired = ComponentWorld.retire(bare.world, bare.handle) ?? crash "live handle"
    match (
        ComponentWorld.update(bare.world, bare.handle, |v| v + 1),
        ComponentWorld.update(retired, bare.handle, |v| v + 1),
    ) {
        (Err(Missing), Err(Stale)) => !ComponentWorld.has_component(bare.world, bare.handle)
            and !ComponentWorld.has_component(retired, bare.handle)
        _ => Bool.False
    }
}

expect {
    fresh = ComponentWorld.empty(3, 2) ?? crash "valid capacities"
    bare = ComponentWorld.spawn(fresh) ?? crash "bare entity"
    owned = ComponentWorld.spawn_with(bare.world, "active") ?? crash "owned entity"
    cleared = ComponentWorld.remove_component(owned.world, owned.handle) ?? crash "live component"
    cleared_again = ComponentWorld.remove_component(cleared, owned.handle) ?? crash "idempotent clear"
    retired = ComponentWorld.retire(cleared_again, bare.handle) ?? crash "live bare handle"
    match ComponentWorld.remove_component(retired, bare.handle) {
        Err(Stale) => ComponentWorld.max_batch_rows == 256
            and ComponentWorld.bare_entity_count(owned.world) == 1
            and ComponentWorld.bare_entity_count(cleared) == 2
            and ComponentWorld.bare_entity_count(cleared_again) == 2
            and ComponentWorld.get_or(owned.world, owned.handle, "fallback") == "active"
            and ComponentWorld.get_or(owned.world, bare.handle, "fallback") == "fallback"
            and ComponentWorld.get_or(retired, bare.handle, "fallback") == "fallback"
        Ok(_) => Bool.False
    }
}
