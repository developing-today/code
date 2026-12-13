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
