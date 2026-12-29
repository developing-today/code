//! Property-based tests for `id_worlds::host_opener::HostedOpener`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/host_opener.rs`.
//! Covers metadata delegation, missing-world refusal without lifecycle
//! mutation, partition-scoped catalog filtering across `exists`/`list`/
//! `stored_bytes`/`pinned`/`open`, and `closed` propagation to storage and
//! host lifecycle state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use id_worlds::host::{HostLifecycle, LifecycleState};
use id_worlds::host_opener::HostedOpener;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use id_worlds::world_session::WorldService;
use id_worlds::world_storage::JOURNAL_FILE;
use id_worlds::world_store::FileJournal;
use proptest::prelude::*;

#[derive(Debug)]
struct StubOpener {
    partition: Option<String>,
    durable: bool,
    worlds: Mutex<BTreeSet<String>>,
    pinned_worlds: BTreeSet<String>,
    stored: u64,
    closed_log: Arc<Mutex<Vec<String>>>,
}

impl StubOpener {
    fn new(
        partition: Option<String>,
        durable: bool,
        worlds: impl IntoIterator<Item = String>,
        pinned_worlds: impl IntoIterator<Item = String>,
        stored: u64,
    ) -> (Self, Arc<Mutex<Vec<String>>>) {
        let closed_log = Arc::new(Mutex::new(Vec::new()));
        let opener = Self {
            partition,
            durable,
            worlds: Mutex::new(worlds.into_iter().collect()),
            pinned_worlds: pinned_worlds.into_iter().collect(),
            stored,
            closed_log: Arc::clone(&closed_log),
        };
        (opener, closed_log)
    }
}

impl WorldOpener for StubOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        let name_owned = name.to_owned();
        Box::pin(async move {
            let mut guard = self.worlds.lock().unwrap();
            if !guard.contains(&name_owned) {
                if !create {
                    return Ok(None);
                }
                guard.insert(name_owned.clone());
            }
            drop(guard);
            let core = WorldCore::new(&name_owned, WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            Ok(Some(WorldService::new(handle, None)))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.worlds.lock().unwrap().contains(name)
    }

    fn list(&self) -> Vec<String> {
        self.worlds.lock().unwrap().iter().cloned().collect()
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn durable(&self) -> bool {
        self.durable
    }

    fn closed(&self, name: &str) {
        self.closed_log.lock().unwrap().push(name.to_owned());
    }

    fn pinned(&self, name: &str) -> bool {
        self.pinned_worlds.contains(name)
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        self.exists(name).then_some(self.stored)
    }
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_partition() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn hosted_opener_delegates_metadata_and_hides_missing_worlds(
        missing in arb_world_name(),
        durable in any::<bool>(),
        stored in 0u64..1_000_000u64,
        partition in proptest::option::of(arb_partition()),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
            let (stub, _closed) = StubOpener::new(partition.clone(), durable, [], [], stored);
            let opener = HostedOpener::new(stub, Arc::clone(&host));

            assert!(format!("{opener:?}").contains("HostedOpener"));
            assert!(Arc::ptr_eq(opener.host(), &host));
            assert_eq!(opener.durable(), durable);
            assert_eq!(opener.partition(), partition.as_deref());
            assert_eq!(opener.storage().durable(), durable);
            assert!(!opener.exists(&missing));
            assert!(opener.list().is_empty());
            assert_eq!(opener.stored_bytes(&missing), None);
            assert!(!opener.pinned(&missing));

            let opened = opener.open(&missing, false).await.unwrap();
            assert!(opened.is_none());
            assert!(host.snapshot().worlds.is_empty());
        });
    }

    #[test]
    fn hosted_opener_filters_foreign_partition_worlds_across_all_methods(
        local_world in arb_world_name(),
        foreign_world in arb_world_name(),
        part_a in arb_partition(),
        part_b in arb_partition(),
        stored in 1u64..1_000_000u64,
        pin_local in any::<bool>(),
    ) {
        prop_assume!(local_world != foreign_world);
        prop_assume!(part_a != part_b);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            for w in [&local_world, &foreign_world] {
                let jpath = dir.path().join(w).join(JOURNAL_FILE);
                let (_j, _) = FileJournal::open(&jpath, w).unwrap();
            }
            let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
            host.adopt(&local_world, "admin").unwrap();
            host.adopt(&foreign_world, "admin").unwrap();
            host.bind_jurisdiction(&local_world, &part_a).unwrap();
            host.bind_jurisdiction(&foreign_world, &part_b).unwrap();
            host.set_pinned(&local_world, pin_local).unwrap();
            host.set_pinned(&foreign_world, true).unwrap();

            let (stub, _closed) = StubOpener::new(
                Some(part_a.clone()),
                true,
                [local_world.clone(), foreign_world.clone()],
                [foreign_world.clone()],
                stored,
            );
            let opener = HostedOpener::new(stub, Arc::clone(&host));

            assert!(opener.exists(&local_world));
            assert!(!opener.exists(&foreign_world));
            assert_eq!(opener.list(), vec![local_world.clone()]);
            assert_eq!(opener.stored_bytes(&local_world), Some(stored));
            assert_eq!(opener.stored_bytes(&foreign_world), None);
            assert_eq!(opener.pinned(&local_world), pin_local);
            assert!(!opener.pinned(&foreign_world));

            // Foreign partition world is hidden even on create=true.
            let foreign_open = opener.open(&foreign_world, true).await.unwrap();
            assert!(foreign_open.is_none());
        });
    }

    #[test]
    fn hosted_opener_open_create_and_closed_transition_lifecycle(
        world in arb_world_name(),
        stored in 0u64..500_000u64,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
            let (stub, closed_log) = StubOpener::new(None, true, [], [], stored);
            let opener = HostedOpener::new(stub, Arc::clone(&host));

            let opened = opener.open(&world, true).await.unwrap();
            assert!(opened.is_some());
            assert_eq!(
                host.snapshot().worlds.get(&world).map(|r| r.state),
                Some(LifecycleState::Live)
            );

            opener.closed(&world);
            assert_eq!(closed_log.lock().unwrap().as_slice(), &[world.clone()]);
            assert_eq!(
                host.snapshot().worlds.get(&world).map(|r| r.state),
                Some(LifecycleState::Asleep)
            );
        });
    }
}
