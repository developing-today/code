import sim.Entities

EntitiesConsumer := {}.{}

new_entities = |limit| Entities.empty(limit) ?? crash "valid limit"
spawn_entity = |registry| Entities.spawn(registry) ?? crash "spare capacity"
retire_entity = |registry, handle| Entities.retire(registry, handle) ?? crash "live entity"

expect match (Entities.empty(0), Entities.empty(65537)) {
    (Err(InvalidLimit), Err(InvalidLimit)) => Bool.True
    _ => Bool.False
}

expect {
    initial_entities = new_entities(2)
    first_entity = spawn_entity(initial_entities)
    second_entity = spawn_entity(first_entity.registry)
    Entities.count(initial_entities) == 0 and Entities.count(second_entity.registry) == 2 and
        first_entity.handle.id == 0 and first_entity.handle.generation == 1 and
        second_entity.handle.id == 1 and second_entity.handle.generation == 1 and
        Entities.is_live(second_entity.registry, first_entity.handle) and
        !Entities.is_live(initial_entities, first_entity.handle)
}

expect match Entities.spawn(spawn_entity(new_entities(1)).registry) {
    Err(Full) => Bool.True
    Ok(_) => Bool.False
}

expect {
    first_life = spawn_entity(new_entities(1))
    after_retire = retire_entity(first_life.registry, first_life.handle)
    next_life = spawn_entity(after_retire)
    match Entities.retire(next_life.registry, first_life.handle) {
        Err(Stale) => Entities.count(after_retire) == 0 and Entities.count(next_life.registry) == 1 and
            next_life.handle.id == first_life.handle.id and next_life.handle.generation == 2 and
            !Entities.is_live(next_life.registry, first_life.handle) and Entities.is_live(next_life.registry, next_life.handle)
        Ok(_) => Bool.False
    }
}

expect {
    original_entity = spawn_entity(new_entities(1))
    free_entity = retire_entity(original_entity.registry, original_entity.handle)
    match (Entities.retire(free_entity, original_entity.handle), Entities.retire(free_entity, { id: 1, generation: 1 })) {
        (Err(Stale), Err(Stale)) => Entities.count(free_entity) == 0
        _ => Bool.False
    }
}

expect {
    one = spawn_entity(new_entities(3))
    two = spawn_entity(one.registry)
    three = spawn_entity(two.registry)
    retired_one = retire_entity(three.registry, one.handle)
    retired_three = retire_entity(retired_one, three.handle)
    first_reuse = spawn_entity(retired_three)
    second_reuse = spawn_entity(first_reuse.registry)
    first_reuse.handle.id == 2 and second_reuse.handle.id == 0 and Entities.count(second_reuse.registry) == 3 and
        Entities.is_live(second_reuse.registry, two.handle) and !Entities.is_live(second_reuse.registry, three.handle)
}

expect {
    issued = spawn_entity(new_entities(65536))
    supplied_wrong_generation = { id: issued.handle.id, generation: issued.handle.generation + 1 }
    !Entities.is_live(issued.registry, supplied_wrong_generation) and
        match Entities.retire(issued.registry, supplied_wrong_generation) {
            Err(Stale) => Entities.count(issued.registry) == 1
            Ok(_) => Bool.False
        }
}
