import Entities
import SparseSet

## One typed component column tied to generational entity lifetimes.
ComponentWorld(a) := { registry : Entities.Registry, components : SparseSet(a) }.{
    empty : U64, U64 -> Try(ComponentWorld(a), [InvalidLimits])
    empty = |entity_limit, component_limit| match (Entities.empty(entity_limit), SparseSet.empty(entity_limit, component_limit)) {
        (Ok(registry), Ok(components)) => Ok({ registry: registry, components: components })
        _ => Err(InvalidLimits)
    }

    entity_count : ComponentWorld(a) -> U64
    entity_count = |world| Entities.count(world.registry)

    component_count : ComponentWorld(a) -> U64
    component_count = |world| SparseSet.len(world.components)

    is_live : ComponentWorld(a), Entities.Handle -> Bool
    is_live = |world, handle| Entities.is_live(world.registry, handle)

    spawn : ComponentWorld(a) -> Try({ world : ComponentWorld(a), handle : Entities.Handle }, [Full])
    spawn = |world| match Entities.spawn(world.registry) {
        Err(Full) => Err(Full)
        Ok(created) => Ok({ world: { ..world, registry: created.registry }, handle: created.handle })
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
