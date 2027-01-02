//! Property-based tests for `host_opener::HostedOpener` (Refs #20785).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::Mutex;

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
    worlds: BTreeMap<String, (u64, bool)>,
    closed_calls: Mutex<Vec<String>>,
}

impl StubOpener {
    fn new(
        partition: Option<String>,
        durable: bool,
        worlds: BTreeMap<String, (u64, bool)>,
    ) -> Self {
        Self {
            partition,
            durable,
            worlds,
            closed_calls: Mutex::new(Vec::new()),
        }
    }

    fn closed_names(&self) -> Vec<String> {
        self.closed_calls
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl WorldOpener for StubOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async move { Ok(None) })
    }

    fn exists(&self, name: &str) -> bool {
        self.worlds.contains_key(name)
    }

    fn list(&self) -> Vec<String> {
        self.worlds.keys().cloned().collect()
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn durable(&self) -> bool {
        self.durable
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        self.worlds.get(name).map(|(bytes, _)| *bytes)
    }

    fn closed(&self, name: &str) {
        if let Ok(mut guard) = self.closed_calls.lock() {
            guard.push(name.to_owned());
        }
    }

    fn pinned(&self, name: &str) -> bool {
        self.worlds.get(name).is_some_and(|(_, pinned)| *pinned)
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn partition_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

#[derive(Debug)]
struct LifecycleStubOpener {
    partition: Option<String>,
    durable: bool,
    worlds: Mutex<BTreeSet<String>>,
    pinned_worlds: BTreeSet<String>,
    stored: u64,
    closed_log: Arc<Mutex<Vec<String>>>,
}

impl LifecycleStubOpener {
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

impl WorldOpener for LifecycleStubOpener {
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_hosted_opener_filters_storage_views_by_catalog_and_partition(
        part_a in partition_label_strategy(),
        part_b_suffix in "[a-z0-9]{1,4}",
        durable in any::<bool>(),
        entries in prop::collection::btree_map(
            world_name_strategy(),
            (0u8..3u8, 0u64..1_000_000u64, any::<bool>()),
            1..=8,
        ),
    ) {
        let part_b = format!("{part_a}-{part_b_suffix}");
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(lifecycle) = HostLifecycle::open(dir.path()) else {
            return Err(TestCaseError::fail("failed to open HostLifecycle"));
        };
        let host = Arc::new(lifecycle);

        let mut storage_worlds = BTreeMap::new();
        let mut expected_visible = Vec::new();
        for (name, (bucket, bytes, in_storage)) in &entries {
            match bucket {
                0 => {
                    if let Err(err) = host.admit_open(name, true, Some(part_a.as_str())) {
                        return Err(TestCaseError::fail(format!("admit_open part_a failed: {err}")));
                    }
                    if *in_storage {
                        expected_visible.push(name.clone());
                    }
                }
                1 => {
                    if let Err(err) = host.admit_open(name, true, Some(part_b.as_str())) {
                        return Err(TestCaseError::fail(format!("admit_open part_b failed: {err}")));
                    }
                }
                _ => {
                    // Unadmitted in host catalog.
                }
            }
            if *in_storage {
                storage_worlds.insert(name.clone(), (*bytes, false));
            }
        }
        expected_visible.sort();

        let opener = HostedOpener::new(
            StubOpener::new(Some(part_a.clone()), durable, storage_worlds),
            Arc::clone(&host),
        );

        prop_assert_eq!(opener.partition(), Some(part_a.as_str()));
        prop_assert_eq!(opener.durable(), durable);
        prop_assert_eq!(opener.list(), expected_visible);

        for (name, (bucket, bytes, in_storage)) in &entries {
            let should_match = *bucket == 0 && *in_storage;
            prop_assert_eq!(opener.exists(name), should_match);
            let expected_bytes = if should_match { Some(*bytes) } else { None };
            prop_assert_eq!(opener.stored_bytes(name), expected_bytes);
        }
    }

    #[test]
    fn prop_hosted_opener_pinned_is_disjunction_gated_by_catalog_match(
        world in world_name_strategy(),
        foreign_world in world_name_strategy(),
        host_pinned in any::<bool>(),
        storage_pinned in any::<bool>(),
    ) {
        prop_assume!(world != foreign_world);
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(lifecycle) = HostLifecycle::open(dir.path()) else {
            return Err(TestCaseError::fail("failed to open HostLifecycle"));
        };
        let host = Arc::new(lifecycle);

        if let Err(err) = host.admit_open(&world, true, Some("us-east")) {
            return Err(TestCaseError::fail(format!("admit_open world failed: {err}")));
        }
        if let Err(err) = host.set_pinned(&world, host_pinned) {
            return Err(TestCaseError::fail(format!("set_pinned world failed: {err}")));
        }
        if let Err(err) = host.admit_open(&foreign_world, true, Some("eu-west")) {
            return Err(TestCaseError::fail(format!("admit_open foreign failed: {err}")));
        }
        if let Err(err) = host.set_pinned(&foreign_world, true) {
            return Err(TestCaseError::fail(format!("set_pinned foreign failed: {err}")));
        }

        let mut storage_worlds = BTreeMap::new();
        storage_worlds.insert(world.clone(), (128, storage_pinned));
        storage_worlds.insert(foreign_world.clone(), (256, true));

        let opener = HostedOpener::new(
            StubOpener::new(Some("us-east".to_owned()), true, storage_worlds),
            Arc::clone(&host),
        );

        prop_assert_eq!(opener.pinned(&world), host_pinned || storage_pinned);
        prop_assert!(!opener.pinned(&foreign_world));
    }

    #[test]
    fn prop_hosted_opener_accessors_debug_and_closed_delegation(
        admitted in world_name_strategy(),
        unknown in world_name_strategy(),
    ) {
        prop_assume!(admitted != unknown);
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(lifecycle) = HostLifecycle::open(dir.path()) else {
            return Err(TestCaseError::fail("failed to open HostLifecycle"));
        };
        let host = Arc::new(lifecycle);
        if let Err(err) = host.admit_create(&admitted) {
            return Err(TestCaseError::fail(format!("admit_create failed: {err}")));
        }

        let opener = HostedOpener::new(
            StubOpener::new(None, true, BTreeMap::new()),
            Arc::clone(&host),
        );

        prop_assert!(Arc::ptr_eq(opener.host(), &host));
        prop_assert!(format!("{opener:?}").contains("HostedOpener"), "expected the asserted condition to hold");

        opener.closed(&admitted);
        opener.closed(&unknown);
        prop_assert_eq!(opener.storage().closed_names(), vec![admitted, unknown]);
    }
}

// Union-merged divergent patch tests (id-worlds-host-opener-proptest-v2):
// real lifecycle open/create/closed transitions and partition filtering
// across all methods, beyond the stub catalog tests above.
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
            let (stub, _closed) = LifecycleStubOpener::new(partition.clone(), durable, [], [], stored);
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
            // Open the host before the journals exist: opening after would
            // rebuild the catalog from the journal directories, and adopt
            // would then refuse both worlds as already recorded.
            let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
            for w in [&local_world, &foreign_world] {
                let jpath = dir.path().join(w).join(JOURNAL_FILE);
                let (_j, _) = FileJournal::open(&jpath, w).unwrap();
            }
            host.adopt(&local_world, "admin").unwrap();
            host.adopt(&foreign_world, "admin").unwrap();
            host.bind_jurisdiction(&local_world, &part_a).unwrap();
            host.bind_jurisdiction(&foreign_world, &part_b).unwrap();
            host.set_pinned(&local_world, pin_local).unwrap();
            host.set_pinned(&foreign_world, true).unwrap();

            let (stub, _closed) = LifecycleStubOpener::new(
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
            let (stub, closed_log) = LifecycleStubOpener::new(None, true, [], [], stored);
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
