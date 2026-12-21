import sim.ComponentWorld

ComponentConsumer := {}.{}

new_component_world = |entities, components| ComponentWorld.empty(entities, components) ?? crash "valid limits"
spawn_component_entity = |world| ComponentWorld.spawn(world) ?? crash "spare entity space"
put_component = |world, handle, value| ComponentWorld.put(world, handle, value) ?? crash "valid component insertion"
retire_component_entity = |world, handle| ComponentWorld.retire(world, handle) ?? crash "live entity"

expect match (ComponentWorld.empty(0, 0), ComponentWorld.empty(2, 3)) {
    (Err(InvalidLimits), Err(InvalidLimits)) => Bool.True
    _ => Bool.False
}

expect {
    first_component = spawn_component_entity(new_component_world(1, 1))
    saved_component = put_component(first_component.world, first_component.handle, "original")
    retired_world = retire_component_entity(saved_component, first_component.handle)
    reused_entity = spawn_component_entity(retired_world)
    ComponentWorld.component_count(retired_world) == 0 and
        reused_entity.handle.id == first_component.handle.id and reused_entity.handle.generation == 2 and
        ComponentWorld.get(reused_entity.world, first_component.handle) == Err(Stale) and
        ComponentWorld.get(reused_entity.world, reused_entity.handle) == Err(Missing) and
        ComponentWorld.get(saved_component, first_component.handle) == Ok("original")
}

expect {
    stale_entity = spawn_component_entity(new_component_world(1, 1))
    fresh_entity = spawn_component_entity(retire_component_entity(stale_entity.world, stale_entity.handle))
    fresh_world = put_component(fresh_entity.world, fresh_entity.handle, 42)
    match (ComponentWorld.put(fresh_world, stale_entity.handle, 1), ComponentWorld.retire(fresh_world, stale_entity.handle)) {
        (Err(Stale), Err(Stale)) => ComponentWorld.get(fresh_world, fresh_entity.handle) == Ok(42)
        _ => Bool.False
    }
}

expect {
    capacity_first = spawn_component_entity(new_component_world(2, 1))
    capacity_second = spawn_component_entity(capacity_first.world)
    with_one = put_component(capacity_second.world, capacity_first.handle, "one")
    match ComponentWorld.put(with_one, capacity_second.handle, "not yet") {
        Err(Full) => {
            replaced_at_capacity = put_component(with_one, capacity_first.handle, "updated")
            freed_slot = retire_component_entity(replaced_at_capacity, capacity_first.handle)
            with_second = put_component(freed_slot, capacity_second.handle, "two")
            ComponentWorld.entity_count(with_one) == 2 and ComponentWorld.component_count(with_one) == 1 and
                ComponentWorld.get(replaced_at_capacity, capacity_first.handle) == Ok("updated") and
                ComponentWorld.entity_count(with_second) == 1 and ComponentWorld.component_count(with_second) == 1 and
                ComponentWorld.get(with_second, capacity_second.handle) == Ok("two")
        }
        _ => Bool.False
    }
}

expect {
    compaction_first = spawn_component_entity(new_component_world(2, 2))
    compaction_second = spawn_component_entity(compaction_first.world)
    both = put_component(put_component(compaction_second.world, compaction_first.handle, 1), compaction_second.handle, 2)
    compacted = retire_component_entity(both, compaction_first.handle)
    ComponentWorld.get(compacted, compaction_second.handle) == Ok(2) and
        ComponentWorld.get(compacted, compaction_first.handle) == Err(Stale) and
        ComponentWorld.component_count(compacted) == 1
}

expect {
    no_component = spawn_component_entity(new_component_world(1, 0))
    after_plain_retire = retire_component_entity(no_component.world, no_component.handle)
    ComponentWorld.entity_count(after_plain_retire) == 0 and ComponentWorld.component_count(after_plain_retire) == 0 and
        !ComponentWorld.is_live(after_plain_retire, no_component.handle) and
        match ComponentWorld.spawn(no_component.world) {
            Err(Full) => Bool.True
            _ => Bool.False
        }
}

expect {
    zero_column = spawn_component_entity(new_component_world(1, 0))
    match ComponentWorld.put(zero_column.world, zero_column.handle, Bool.True) {
        Err(Full) => ComponentWorld.get(zero_column.world, zero_column.handle) == Err(Missing) and
            ComponentWorld.entity_count(zero_column.world) == 1
        _ => Bool.False
    }
}

expect {
    allocated = List.fold_with_index(List.repeat(Bool.True, 4096), new_component_world(4096, 2048), |world, _, index| {
        entry = spawn_component_entity(world)
        if index % 2 == 0 { put_component(entry.world, entry.handle, index) }
        else { entry.world }
    })
    match ComponentWorld.component_rows(allocated, 4096, 2048) {
        Err(_) => Bool.False
        Ok(initial) => {
            oldest = List.first(initial) ?? crash "even slots have components"
            changed = spawn_component_entity(retire_component_entity(allocated, oldest.handle))
            updated = put_component(changed.world, changed.handle, 9999)
            match (
                ComponentWorld.component_rows(updated, 4096, 2048),
                ComponentWorld.component_rows(updated, 4095, 2048),
                ComponentWorld.component_rows(updated, 4096, 2047),
            ) {
                (Ok(rows), Err(OverBudget), Err(OverBudget)) => {
                    valid = List.fold_with_index(rows, Bool.True, |ok, row, index| {
                        expected_id = index * 2
                        expected_value = if index == 0 { 9999 } else { expected_id }
                        expected_generation = if index == 0 { 2 } else { 1 }
                        ok and row.handle.id == expected_id and row.handle.generation == expected_generation
                            and row.value == expected_value
                    })
                    List.len(initial) == 2048 and List.len(rows) == 2048 and valid
                        and ComponentWorld.get(updated, oldest.handle) == Err(Stale)
                        and ComponentWorld.get(allocated, oldest.handle) == Ok(0)
                }
                _ => Bool.False
            }
        }
    }
}

expect {
    swap_a = spawn_component_entity(new_component_world(2, 2))
    swap_b = spawn_component_entity(swap_a.world)
    swap_ac = put_component(swap_b.world, swap_a.handle, "a")
    swap_bc = put_component(swap_ac, swap_b.handle, "b")
    match (ComponentWorld.swap_components(swap_ac, swap_a.handle, swap_b.handle),
        ComponentWorld.swap_components(swap_bc, swap_a.handle, swap_b.handle)) {
        (Err(Missing), Ok(exchanged)) =>
            ComponentWorld.component_count(exchanged) == 2 and ComponentWorld.get(exchanged, swap_a.handle) == Ok("b") and
                ComponentWorld.get(exchanged, swap_b.handle) == Ok("a") and ComponentWorld.get(swap_bc, swap_b.handle) == Ok("b")
        _ => Bool.False
    }
}

expect {
    old_swap_actor = spawn_component_entity(new_component_world(2, 2))
    swap_peer = spawn_component_entity(old_swap_actor.world)
    removed_swap_actor = retire_component_entity(swap_peer.world, old_swap_actor.handle)
    reused_swap_actor = spawn_component_entity(removed_swap_actor)
    swap_live_world = put_component(put_component(reused_swap_actor.world, reused_swap_actor.handle, "new"), swap_peer.handle, "peer")
    match (ComponentWorld.swap_components(swap_live_world, old_swap_actor.handle, swap_peer.handle),
        ComponentWorld.swap_components(swap_live_world, swap_peer.handle, old_swap_actor.handle)) {
        (Err(Stale), Err(Stale)) => ComponentWorld.get(swap_live_world, reused_swap_actor.handle) == Ok("new")
        _ => Bool.False
    }
}

expect {
    blank = ComponentWorld.empty(3, 2) ?? crash "valid world"
    first = ComponentWorld.spawn(blank) ?? crash "free entity"
    second = ComponentWorld.spawn(first.world) ?? crash "free entity"
    with_first = ComponentWorld.put(second.world, first.handle, "target") ?? crash "free component"
    both = ComponentWorld.put(with_first, second.handle, "neighbor") ?? crash "free component"
    removed = ComponentWorld.take_component(both, first.handle) ?? crash "take present component"
    restored = ComponentWorld.put(removed.world, first.handle, "replacement") ?? crash "reinsert using same handle"
    removed.value == "target"
        and ComponentWorld.is_live(removed.world, first.handle)
        and ComponentWorld.entity_count(removed.world) == 2
        and ComponentWorld.component_count(removed.world) == 1
        and ComponentWorld.get(removed.world, first.handle) == Err(Missing)
        and ComponentWorld.get(removed.world, second.handle) == Ok("neighbor")
        and ComponentWorld.get(restored, first.handle) == Ok("replacement")
        and ComponentWorld.get(both, first.handle) == Ok("target")
}

expect {
    blank = ComponentWorld.empty(1, 1) ?? crash "valid world"
    old = ComponentWorld.spawn(blank) ?? crash "free entity"
    retired = ComponentWorld.retire(old.world, old.handle) ?? crash "live entity"
    current = ComponentWorld.spawn(retired) ?? crash "recycled entity"
    populated = ComponentWorld.put(current.world, current.handle, "current") ?? crash "free component"
    match (ComponentWorld.take_component(populated, old.handle), ComponentWorld.take_component(current.world, current.handle)) {
        (Err(Stale), Err(Missing)) => ComponentWorld.get(populated, current.handle) == Ok("current")
        _ => Bool.False
    }
}

expect {
    first = spawn_component_entity(new_component_world(3, 2))
    second = spawn_component_entity(first.world)
    third = spawn_component_entity(second.world)
    base = put_component(third.world, first.handle, 10)
    a = { handle: first.handle, value: 11 }
    b = { handle: second.handle, value: 21 }
    c = { handle: third.handle, value: 31 }
    match (
        ComponentWorld.put_rows(base, [a, b], 2),
        ComponentWorld.put_rows(base, [a, b, c], 3),
        ComponentWorld.put_rows(base, [a, a], 2),
        ComponentWorld.put_rows(base, [b, a], 2),
        ComponentWorld.put_rows(base, [a, b], 1),
        ComponentWorld.put_rows(base, List.repeat(a, 257), 257),
    ) {
        (Ok(updated), Err(Full), Err(NonIncreasing), Err(NonIncreasing), Err(OverBudget), Err(OverBudget)) =>
            ComponentWorld.get(updated, first.handle) == Ok(11)
            and ComponentWorld.get(updated, second.handle) == Ok(21)
            and ComponentWorld.get(updated, third.handle) == Err(Missing)
            and ComponentWorld.get(base, first.handle) == Ok(10)
            and ComponentWorld.get(base, second.handle) == Err(Missing)
        _ => Bool.False
    }
}

expect {
    first = spawn_component_entity(new_component_world(2, 2))
    second = spawn_component_entity(first.world)
    base = put_component(second.world, first.handle, "old")
    fresh = spawn_component_entity(retire_component_entity(base, second.handle))
    edits = [{ handle: first.handle, value: "edited" }, { handle: second.handle, value: "stale" }]
    match (ComponentWorld.put_rows(fresh.world, edits, 2), ComponentWorld.put_rows(fresh.world, [], 0)) {
        (Err(Stale), Ok(unchanged)) =>
            ComponentWorld.get(fresh.world, first.handle) == Ok("old")
            and ComponentWorld.get(unchanged, first.handle) == Ok("old")
            and ComponentWorld.get(unchanged, fresh.handle) == Err(Missing)
        _ => Bool.False
    }
}
