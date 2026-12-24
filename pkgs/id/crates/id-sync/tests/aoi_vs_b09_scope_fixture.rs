//! Area-of-interest exchange vs B09 anti-entropy, inside a permitted
//! scope only (IDEA-0504, refs #23072).
//!
//! The fixture runs one issuer world and a twin that differs from it
//! only outside the grant: extra objects, extra versions of objects the
//! grant does not cover, and an out-of-scope object that an in-scope
//! object references. A peer connects, receives what it may hold,
//! disconnects, an in-scope change happens on the issuer, and the peer
//! reconnects. On both sides of the reconnect it compares the fields a
//! peer can see:
//!
//! - **Area of interest** ([`id_core::partial_replication`]): the
//!   snapshot, its manifest and the scoped update. These must be
//!   identical for the two worlds.
//! - **B09 run within the scope**: the inventory summary built only
//!   from objects the grant covers, and the divergence it names. These
//!   must be identical too.
//! - **B09 run over everything the issuer holds**: the summary of every
//!   object. It names out-of-scope objects, so it tells the twins apart.
//!   This half of the fixture records why B09 may only run inside a
//!   permitted scope: its summary is a full inventory by design (S1.32).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::id_shape::{ContentId, HashProfile};
use id_core::partial_replication::{
    Change, Grant, IssuerStream, Lifetime, ObjectId, Operations, PlaceholderKey, Reference,
    Replica, SourceObject, Update, UpdateKind,
};
use id_sync::federation::slices::b09_anti_entropy::{Inventory, divergence};
use proptest::prelude::*;

/// One issuer world: objects with their references and B09 versions.
#[derive(Debug, Clone)]
struct World {
    objects: BTreeMap<ObjectId, SourceObject>,
    versions: BTreeMap<ObjectId, BTreeSet<[u8; 32]>>,
}

const SECRET: [u8; 32] = [11; 32];
const GRANT: [u8; 32] = [1; 32];

fn oid(n: u8) -> ObjectId {
    [n; 32]
}

/// The grant covers objects 1..=9; everything else is outside it.
fn covers(id: &ObjectId) -> bool {
    (1..=9).contains(&id[0])
}

fn source(n: u8, refs: &[u8], revision: u8) -> SourceObject {
    SourceObject {
        id: oid(n),
        content: ContentId::of_bytes(HashProfile::RawBlake3_256, &[n, revision]).unwrap(),
        refs: refs
            .iter()
            .map(|&target| Reference {
                field: format!("ref{target}"),
                target: oid(target),
                optional: false,
            })
            .collect(),
    }
}

fn version(n: u8, revision: u8) -> [u8; 32] {
    let mut id = [revision; 32];
    id[0] = n;
    id
}

impl World {
    /// The shared part: in-scope objects 1..=3, object 1 referencing
    /// object 2 (in scope) and object 40 (outside it).
    fn base() -> Self {
        let mut world = Self {
            objects: BTreeMap::new(),
            versions: BTreeMap::new(),
        };
        world.put(source(1, &[2, 40], 0));
        world.put(source(2, &[], 0));
        world.put(source(3, &[], 0));
        world
    }

    fn put(&mut self, object: SourceObject) {
        let n = object.id[0];
        let revision = u8::try_from(self.versions.get(&object.id).map_or(0, BTreeSet::len))
            .unwrap();
        self.versions
            .entry(object.id)
            .or_default()
            .insert(version(n, revision));
        self.objects.insert(object.id, object);
    }

    /// The twin: the same world plus objects and versions outside the
    /// grant, chosen by `extra` (ids 10..=60).
    fn twin(extra: &[(u8, u8)]) -> Self {
        let mut world = Self::base();
        for &(n, revisions) in extra {
            for _ in 0..=revisions {
                world.put(source(n, &[], 0));
            }
        }
        world
    }

    fn inventory(&self, scoped: bool) -> Inventory {
        Inventory::from_object_versions(
            self.versions
                .iter()
                .filter(|(id, _)| !scoped || covers(id))
                .map(|(id, set)| (*id, set.clone()))
                .collect(),
        )
    }
}

fn grant() -> Grant {
    let operations = Operations {
        read: true,
        subscribe: true,
        ..Operations::default()
    };
    Grant::new(GRANT, operations, Lifetime::Standing, false).unwrap()
}

/// Everything a peer sees on one connect, reconnect included.
#[derive(Debug, PartialEq, Eq)]
struct Transcript {
    snapshot: id_core::partial_replication::Snapshot,
    update: Update,
    resync: id_core::partial_replication::Snapshot,
    scoped_summary_before: BTreeMap<ObjectId, [u8; 32]>,
    scoped_summary_after: BTreeMap<ObjectId, [u8; 32]>,
    scoped_divergence: Vec<ObjectId>,
    replica: BTreeMap<ObjectId, id_core::partial_replication::SliceObject>,
}

fn run(mut world: World) -> (Transcript, BTreeMap<ObjectId, [u8; 32]>) {
    let mut stream = IssuerStream::new(grant(), PlaceholderKey::derive(&SECRET, &GRANT));
    let objects: Vec<SourceObject> = world.objects.values().cloned().collect();
    let snapshot = stream
        .snapshot(0, &objects, &covers, &|id| {
            objects.iter().find(|object| object.id == *id)
        })
        .unwrap();
    let mut replica = Replica::load(snapshot.clone(), 64);
    let peer_inventory = world.inventory(true);
    let scoped_summary_before = peer_inventory.summary();
    let full_summary = world.inventory(false).summary();

    // Disconnect; the issuer changes an in-scope object, then the peer
    // reconnects and takes the scoped update.
    let changed = source(3, &[2, 50], 1);
    world.put(changed.clone());
    let update = stream.emit(Change::Upsert(&changed), 1, &covers).unwrap();
    assert!(matches!(update.kind, UpdateKind::Upsert(_)));
    replica.apply(update.clone()).unwrap();

    let objects: Vec<SourceObject> = world.objects.values().cloned().collect();
    let resync = stream
        .snapshot(2, &objects, &covers, &|id| {
            objects.iter().find(|object| object.id == *id)
        })
        .unwrap();
    let scoped_after = world.inventory(true);
    let scoped_divergence = divergence(&peer_inventory, &scoped_after)
        .iter()
        .map(|diverged| diverged.object_id)
        .collect();
    (
        Transcript {
            snapshot,
            update,
            resync,
            scoped_summary_before,
            scoped_summary_after: scoped_after.summary(),
            scoped_divergence,
            replica: replica.objects().clone(),
        },
        full_summary,
    )
}

#[test]
fn twins_are_indistinguishable_inside_the_scope() {
    let (base, base_full) = run(World::base());
    let (twin, twin_full) = run(World::twin(&[(40, 0), (50, 2), (60, 1)]));
    assert_eq!(base, twin);
    assert_eq!(base.scoped_divergence, vec![oid(3)]);
    // The full B09 summary names objects outside the grant.
    assert_ne!(base_full, twin_full);
    assert!(twin_full.contains_key(&oid(40)));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn any_out_of_scope_difference_stays_invisible(
        extra in prop::collection::btree_map(10u8..=60, 0u8..3, 0..8)
    ) {
        let extra: Vec<(u8, u8)> = extra.into_iter().collect();
        let (base, _) = run(World::base());
        let (twin, twin_full) = run(World::twin(&extra));
        prop_assert_eq!(&base, &twin);
        let outside: BTreeSet<ObjectId> = twin_full
            .keys()
            .filter(|id| !covers(id))
            .copied()
            .collect();
        prop_assert_eq!(outside.len(), extra.len());
    }
}
