//! Table, sparse tag, sparse set and relationship adapters.
//!
//! Pure native Rust ECS storage adapters (`bevy_ecs` Table/Sparse, `shipyard`,
//! `flecs`); invokes no Wasm guest ABI exports (see `../../roc-web-wasm/ABI.md`
//! for `roc-web-wasm` ABI v1).
use bevy_ecs::prelude::*;

use super::{Action, Body, QueryPlan, Row, Store, finish_dense_export, write_dense_row};

pub(super) fn open(
    name: &str,
    rows: &[Row],
    group_count: usize,
    query_plan: QueryPlan,
) -> Box<dyn Store> {
    match name {
        "shipyard" => Box::new(ship::Ship::new(rows)),
        "flecs" => Box::new(pair::Pairs::new(rows, group_count, query_plan)),
        "sparse" => Box::new(Bevy::<Sparse>::new(rows)),
        _ => Box::new(Bevy::<Table>::new(rows)),
    }
}

#[derive(Component, Default)]
struct Table;

#[derive(Component, Default)]
#[component(storage = "SparseSet")]
struct Sparse;

struct Bevy<T: Component> {
    world: World,
    index: Vec<Entity>,
    movement: QueryState<&'static mut Body>,
    members: QueryState<&'static Body, With<T>>,
    export: QueryState<(&'static Body, Has<T>)>,
}

impl<T: Component + Default> Bevy<T> {
    fn new(rows: &[Row]) -> Self {
        let mut world = World::new();
        let index = rows
            .iter()
            .map(|&(body, tag)| {
                let mut e = world.spawn(body);
                if tag {
                    e.insert(T::default());
                }
                e.id()
            })
            .collect();
        Self {
            index,
            movement: world.query(),
            members: world.query_filtered(),
            export: world.query(),
            world,
        }
    }
}

impl<T: Component + Default> Store for Bevy<T> {
    fn apply(&mut self, ops: &[Action]) {
        for &op in ops {
            match op {
                Action::Replace(body) => {
                    let id = &mut self.index[body.slot];
                    self.world.entity_mut(*id).despawn();
                    *id = self.world.spawn(body).id();
                }
                Action::Assign {
                    slot,
                    group,
                    tagged,
                } => {
                    let mut e = self.world.entity_mut(self.index[slot]);
                    if let Some(mut body) = e.get_mut::<Body>() {
                        body.group = group;
                    }
                    if tagged {
                        e.insert(T::default());
                    } else {
                        e.remove::<T>();
                    }
                }
            }
        }
    }
    fn update(&mut self) {
        for mut body in self.movement.iter_mut(&mut self.world) {
            body.step();
        }
    }
    fn query(&mut self, group: usize) -> Vec<(usize, u32)> {
        self.members
            .iter(&self.world)
            .filter(|b| b.group == group)
            .map(|b| (b.slot, b.generation))
            .collect()
    }
    fn export(&mut self) -> Vec<Row> {
        self.export
            .iter(&self.world)
            .map(|(b, tag)| (*b, tag))
            .collect()
    }
    fn export_dense(&mut self, slots: usize) -> Vec<Option<Row>> {
        let mut out = vec![None; slots];
        for (body, tagged) in self.export.iter(&self.world) {
            write_dense_row(&mut out, (*body, tagged));
        }
        finish_dense_export(out)
    }
}

mod ship {
    use shipyard::*;

    use super::{Action, Body, Row, Store, finish_dense_export, write_dense_row};

    #[derive(Component)]
    struct Tagged;

    pub(super) struct Ship {
        world: World,
        index: Vec<EntityId>,
    }

    impl Ship {
        pub(super) fn new(rows: &[Row]) -> Self {
            let mut world = World::new();
            let index = rows
                .iter()
                .map(|&(body, tag)| {
                    let id = world.add_entity((body,));
                    if tag {
                        world.add_component(id, (Tagged,));
                    }
                    id
                })
                .collect();
            Self { world, index }
        }
    }

    impl Store for Ship {
        fn apply(&mut self, ops: &[Action]) {
            for &op in ops {
                match op {
                    Action::Replace(body) => {
                        let id = &mut self.index[body.slot];
                        assert!(self.world.delete_entity(*id));
                        *id = self.world.add_entity((body,));
                    }
                    Action::Assign {
                        slot,
                        group,
                        tagged,
                    } => {
                        let id = self.index[slot];
                        self.world
                            .run(|mut bodies: ViewMut<Body>| bodies[id].group = group);
                        if tagged {
                            self.world.add_component(id, (Tagged,));
                        } else {
                            self.world.delete_component::<(Tagged,)>(id);
                        }
                    }
                }
            }
        }
        fn update(&mut self) {
            self.world.run(|mut bodies: ViewMut<Body>| {
                for b in (&mut bodies).iter() {
                    b.step();
                }
            });
        }
        fn query(&mut self, group: usize) -> Vec<(usize, u32)> {
            self.world.run(|bodies: View<Body>, tags: View<Tagged>| {
                (&bodies, &tags)
                    .iter()
                    .filter(|(b, _)| b.group == group)
                    .map(|(b, _)| (b.slot, b.generation))
                    .collect()
            })
        }
        fn export(&mut self) -> Vec<Row> {
            self.world.run(|bodies: View<Body>, tags: View<Tagged>| {
                (&bodies)
                    .iter()
                    .with_id()
                    .map(|(id, b)| (*b, tags.contains(id)))
                    .collect()
            })
        }
        fn export_dense(&mut self, slots: usize) -> Vec<Option<Row>> {
            self.world.run(|bodies: View<Body>, tags: View<Tagged>| {
                let mut out = vec![None; slots];
                for (id, body) in (&bodies).iter().with_id() {
                    write_dense_row(&mut out, (*body, tags.contains(id)));
                }
                finish_dense_export(out)
            })
        }
    }
}

mod pair {
    use flecs_ecs::core::c_types::QueryCacheKind;
    use flecs_ecs::prelude::*;

    use super::{Action, Body, QueryPlan, Row, Store, finish_dense_export, write_dense_row};
    use crate::{QueryCache, QueryLifetime};

    #[derive(Component, Clone, Copy)]
    struct Data(Body);

    pub(super) struct Pairs {
        world: World,
        index: Vec<(Entity, usize)>,
        relation: Entity,
        tagged: Entity,
        groups: Vec<Entity>,
        query_plan: QueryPlan,
        held_queries: Vec<Query<&'static Data>>,
        query_create_ns: u128,
        query_destroy_ns: u128,
    }

    impl Pairs {
        pub(super) fn new(rows: &[Row], group_count: usize, query_plan: QueryPlan) -> Self {
            let world = World::new();
            let relation = world.entity().id();
            let tagged = world.entity().id();
            let groups = (0..group_count)
                .map(|_| world.entity().id())
                .collect::<Vec<_>>();
            let index = rows
                .iter()
                .map(|&(b, tag)| {
                    let e = world.entity().set(Data(b)).add((relation, groups[b.group]));
                    if tag {
                        e.add(tagged);
                    }
                    (e.id(), b.group)
                })
                .collect();
            Self {
                world,
                index,
                relation,
                tagged,
                groups,
                query_plan,
                held_queries: Vec::new(),
                query_create_ns: 0,
                query_destroy_ns: 0,
            }
        }

        fn cache_kind(&self) -> QueryCacheKind {
            match self.query_plan.cache {
                QueryCache::None => QueryCacheKind::None,
                QueryCache::Auto => QueryCacheKind::Auto,
                QueryCache::All => QueryCacheKind::All,
            }
        }

        fn build_query(&self, group: usize) -> Query<&'static Data> {
            self.world
                .query::<&Data>()
                .with((self.relation, self.groups[group]))
                .with(self.tagged)
                .set_cache_kind(self.cache_kind())
                .build()
        }
    }

    impl Store for Pairs {
        fn apply(&mut self, ops: &[Action]) {
            for &op in ops {
                match op {
                    Action::Replace(body) => {
                        let entry = &mut self.index[body.slot];
                        self.world.entity_from_id(entry.0).destruct();
                        let e = self
                            .world
                            .entity()
                            .set(Data(body))
                            .add((self.relation, self.groups[body.group]));
                        *entry = (e.id(), body.group);
                    }
                    Action::Assign {
                        slot,
                        group,
                        tagged,
                    } => {
                        let (id, old) = &mut self.index[slot];
                        let e = self.world.entity_from_id(*id);
                        if *old != group {
                            e.remove((self.relation, self.groups[*old]))
                                .add((self.relation, self.groups[group]));
                            *old = group;
                        }
                        e.get::<&mut Data>(|d| d.0.group = group);
                        if tagged {
                            e.add(self.tagged);
                        } else {
                            e.remove(self.tagged);
                        }
                    }
                }
            }
        }

        fn update(&mut self) {
            self.world.query::<&mut Data>().build().each(|d| d.0.step());
        }

        fn query(&mut self, group: usize) -> Vec<(usize, u32)> {
            let mut hits = Vec::new();
            match self.query_plan.lifetime {
                QueryLifetime::PerCall => {
                    let start = std::time::Instant::now();
                    let query = self.build_query(group);
                    self.query_create_ns += start.elapsed().as_nanos();
                    query.each(|d| hits.push((d.0.slot, d.0.generation)));
                    let start = std::time::Instant::now();
                    drop(query);
                    self.query_destroy_ns += start.elapsed().as_nanos();
                }
                QueryLifetime::Held => {
                    self.held_queries[group].each(|d| hits.push((d.0.slot, d.0.generation)));
                }
            }
            hits
        }

        fn export(&mut self) -> Vec<Row> {
            let mut out = Vec::with_capacity(self.index.len());
            self.world.query::<&Data>().build().each_entity(|e, d| {
                assert!(e.has((self.relation, self.groups[d.0.group])));
                out.push((d.0, e.has(self.tagged)));
            });
            out
        }
        fn export_dense(&mut self, slots: usize) -> Vec<Option<Row>> {
            let mut out = vec![None; slots];
            self.world.query::<&Data>().build().each_entity(|e, data| {
                assert!(e.has((self.relation, self.groups[data.0.group])));
                write_dense_row(&mut out, (data.0, e.has(self.tagged)));
            });
            finish_dense_export(out)
        }

        fn prepare_queries(&mut self) -> u128 {
            if self.query_plan.lifetime != QueryLifetime::Held {
                return 0;
            }
            let start = std::time::Instant::now();
            let queries = (0..self.groups.len())
                .map(|group| self.build_query(group))
                .collect();
            self.held_queries = queries;
            start.elapsed().as_nanos()
        }

        fn query_lifecycle_ns(&self) -> (u128, u128) {
            (self.query_create_ns, self.query_destroy_ns)
        }

        fn reset_query_lifecycle(&mut self) {
            self.query_create_ns = 0;
            self.query_destroy_ns = 0;
        }

        fn finish_queries(&mut self) -> u128 {
            let start = std::time::Instant::now();
            self.held_queries.clear();
            start.elapsed().as_nanos()
        }
    }
}
