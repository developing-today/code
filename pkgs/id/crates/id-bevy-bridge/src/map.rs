//! [`IdEntityMap`] and the world-state components it guards.
//!
//! Design §1.1: every projected ID entity corresponds to exactly one
//! Bevy [`Entity`](bevy_ecs::prelude::Entity), allocated by the bridge on
//! first projection. The bridge owns this mapping table, including the
//! journal position at which each mapping was created. Bevy entities with
//! no ID counterpart carry [`LocalOnly`] and never enter the map.

use bevy_ecs::prelude::*;
use std::collections::HashMap;

/// Marker for Bevy entities with no ID counterpart (particles, UI nodes,
/// purely local actors). The bridge never journals them and the mapping
/// table never contains them (design §1.1).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalOnly;

/// World-state name component: carries the journaled value verbatim
/// (design §1.2). Bevy systems read; mutation only via intents (§2.2).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct WorldName(pub String);

/// World-state position component: carries the journaled value verbatim
/// (design §1.2).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct WorldPosition {
    /// Journaled x coordinate.
    pub x: f64,
    /// Journaled y coordinate.
    pub y: f64,
}

/// Bridge-owned mapping table: ID entity id ↔ Bevy entity, plus the
/// journal position at which each mapping was created (design §1.1).
#[derive(Resource, Debug, Default)]
pub struct IdEntityMap {
    entries: HashMap<String, (Entity, u64)>,
}

impl IdEntityMap {
    /// Create an empty map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a mapping created at `position`. Overwrites any existing
    /// entry for the same ID (re-projection after a despawn reallocates).
    pub fn insert(&mut self, id: &str, entity: Entity, position: u64) {
        self.entries.insert(id.to_owned(), (entity, position));
    }

    /// Look up the Bevy entity for an ID entity.
    #[must_use]
    pub fn entity(&self, id: &str) -> Option<Entity> {
        self.entries.get(id).map(|(entity, _)| *entity)
    }

    /// Look up the journal position at which a mapping was created.
    #[must_use]
    pub fn position(&self, id: &str) -> Option<u64> {
        self.entries.get(id).map(|(_, position)| *position)
    }

    /// Whether the map contains an entry for `id`.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Remove the entry for `id`. Returns the removed entity, if any.
    /// Called when the projection applies a retraction (design §1.1).
    pub fn remove(&mut self, id: &str) -> Option<Entity> {
        self.entries.remove(id).map(|(entity, _)| entity)
    }

    /// Number of mapped entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate over `(id, entity, position)` triples.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Entity, u64)> + '_ {
        self.entries
            .iter()
            .map(|(id, (entity, position))| (id.as_str(), *entity, *position))
    }

    /// Reverse lookup: find the ID entity string mapped to `entity`, if any.
    #[must_use]
    pub fn id_for_entity(&self, entity: Entity) -> Option<&str> {
        self.entries
            .iter()
            .find_map(|(id, (mapped, _))| (*mapped == entity).then_some(id.as_str()))
    }

    /// Whether any ID entity is currently mapped to `entity`.
    #[must_use]
    pub fn contains_entity(&self, entity: Entity) -> bool {
        self.id_for_entity(entity).is_some()
    }

    /// Highest journal position recorded across all active mappings, if any.
    #[must_use]
    pub fn max_position(&self) -> Option<u64> {
        self.entries.values().map(|(_, position)| *position).max()
    }

    /// Remove all entries from the mapping table.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::IdEntityMap;
    use bevy_ecs::prelude::World;

    #[test]
    fn reverse_lookup_max_position_and_clear_track_active_mappings() {
        let mut world = World::new();
        let e1 = world.spawn_empty().id();
        let e2 = world.spawn_empty().id();
        let unmapped = world.spawn_empty().id();

        let mut map = IdEntityMap::new();
        assert!(map.is_empty());
        assert_eq!(map.max_position(), None);
        assert!(!map.contains_entity(e1));

        map.insert("ent-a", e1, 10);
        map.insert("ent-b", e2, 25);
        assert_eq!(map.len(), 2);
        assert_eq!(map.id_for_entity(e1), Some("ent-a"));
        assert_eq!(map.id_for_entity(e2), Some("ent-b"));
        assert_eq!(map.id_for_entity(unmapped), None);
        assert!(map.contains_entity(e2));
        assert!(!map.contains_entity(unmapped));
        assert_eq!(map.max_position(), Some(25));

        assert_eq!(map.remove("ent-b"), Some(e2));
        assert!(!map.contains_entity(e2));
        assert_eq!(map.max_position(), Some(10));

        map.clear();
        assert!(map.is_empty());
        assert_eq!(map.max_position(), None);
        assert_eq!(map.id_for_entity(e1), None);
    }
}
