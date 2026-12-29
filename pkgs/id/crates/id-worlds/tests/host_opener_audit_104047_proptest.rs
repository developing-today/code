//! Property-based audit tests for `id_worlds::host_opener`.
//!
//! Run `20261228-104047` — covers `HostedOpener` catalog partition filtering,
//! `exists`/`list`/`stored_bytes`/`pinned` invariants, `closed` forwarding,
//! and failed-open wake rollback.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use id_worlds::host::{HostLifecycle, LifecycleState};
use id_worlds::host_opener::HostedOpener;
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use proptest::prelude::*;

struct MockOpener {
    worlds: BTreeMap<String, u64>,
    partition: Option<String>,
    durable: bool,
    storage_pinned: BTreeSet<String>,
    closed_calls: Arc<Mutex<Vec<String>>>,
    fail_open: bool,
}

impl MockOpener {
    fn new(
        worlds: BTreeMap<String, u64>,
        partition: Option<String>,
        durable: bool,
        storage_pinned: BTreeSet<String>,
        fail_open: bool,
    ) -> Self {
        Self {
            worlds,
            partition,
            durable,
            storage_pinned,
            closed_calls: Arc::new(Mutex::new(Vec::new())),
            fail_open,
        }
    }
}

impl WorldOpener for MockOpener {
    fn open<'a>(&'a self, name: &'a str, _create: bool) -> OpenFuture<'a> {
        let fail = self.fail_open;
        let name_owned = name.to_owned();
        Box::pin(async move {
            if fail {
                Err(anyhow::anyhow!(
                    "simulated storage open failure for {name_owned}"
                ))
            } else {
                Ok(None)
            }
        })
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

    fn closed(&self, name: &str) {
        if let Ok(mut guard) = self.closed_calls.lock() {
            guard.push(name.to_owned());
        }
    }

    fn pinned(&self, name: &str) -> bool {
        self.storage_pinned.contains(name)
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        self.worlds.get(name).copied()
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,10}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `HostedOpener` hides worlds absent from the host catalog from `exists`,
    /// `list`, `stored_bytes`, and `pinned`, while surfacing admitted worlds
    /// and forwarding `durable()` / `partition()`.
    #[test]
    fn catalog_filtering_gates_exists_list_stored_bytes_and_pinned(
        admitted_name in world_name_strategy(),
        unadmitted_suffix in "[a-z]{2,5}",
        bytes_admitted in 0u64..1_000_000u64,
        bytes_unadmitted in 0u64..1_000_000u64,
        durable in any::<bool>(),
        host_pin in any::<bool>(),
        storage_pin in any::<bool>(),
    ) {
        let unadmitted_name = format!("{admitted_name}-{unadmitted_suffix}");
        let Ok(root) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(host) = HostLifecycle::open(root.path()) else {
            return Err(TestCaseError::fail("HostLifecycle::open failed"));
        };
        let host = Arc::new(host);
        if host.admit_create(&admitted_name).is_err() {
            return Err(TestCaseError::fail("admit_create failed"));
        }
        if host_pin && host.set_pinned(&admitted_name, true).is_err() {
            return Err(TestCaseError::fail("set_pinned failed"));
        }

        let mut worlds = BTreeMap::new();
        worlds.insert(admitted_name.clone(), bytes_admitted);
        worlds.insert(unadmitted_name.clone(), bytes_unadmitted);

        let mut storage_pinned = BTreeSet::new();
        if storage_pin {
            storage_pinned.insert(admitted_name.clone());
            storage_pinned.insert(unadmitted_name.clone());
        }

        let storage = MockOpener::new(worlds, None, durable, storage_pinned, false);
        let opener = HostedOpener::new(storage, Arc::clone(&host));

        prop_assert_eq!(opener.durable(), durable);
        prop_assert_eq!(opener.partition(), None);

        // Admitted world is visible and combines host/storage pins.
        prop_assert!(opener.exists(&admitted_name));
        prop_assert_eq!(opener.stored_bytes(&admitted_name), Some(bytes_admitted));
        prop_assert_eq!(opener.pinned(&admitted_name), host_pin || storage_pin);

        // Unadmitted world is hidden even when present and pinned in storage.
        prop_assert!(!opener.exists(&unadmitted_name));
        prop_assert_eq!(opener.stored_bytes(&unadmitted_name), None);
        prop_assert!(!opener.pinned(&unadmitted_name));

        let listed = opener.list();
        prop_assert!(listed.contains(&admitted_name));
        prop_assert!(!listed.contains(&unadmitted_name));
    }

    /// `HostedOpener::closed` transitions an admitted world to `Asleep` and
    /// forwards the close notification to the underlying storage opener.
    #[test]
    fn closed_transitions_to_asleep_and_forwards_to_storage(
        world_name in world_name_strategy(),
    ) {
        let Ok(root) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(host) = HostLifecycle::open(root.path()) else {
            return Err(TestCaseError::fail("HostLifecycle::open failed"));
        };
        let host = Arc::new(host);
        if host.admit_create(&world_name).is_err() {
            return Err(TestCaseError::fail("admit_create failed"));
        }
        prop_assert_eq!(host.state(&world_name), Some(LifecycleState::Live));

        let mut worlds = BTreeMap::new();
        worlds.insert(world_name.clone(), 4096);
        let storage = MockOpener::new(worlds, None, true, BTreeSet::new(), false);
        let closed_log = Arc::clone(&storage.closed_calls);
        let opener = HostedOpener::new(storage, Arc::clone(&host));

        opener.closed(&world_name);
        prop_assert_eq!(host.state(&world_name), Some(LifecycleState::Asleep));

        let Ok(guard) = closed_log.lock() else {
            return Err(TestCaseError::fail("closed_log mutex poisoned"));
        };
        prop_assert_eq!(guard.as_slice(), &[world_name]);
    }

    /// If the underlying storage open fails after wake admission, `HostedOpener`
    /// rolls back the lifecycle state so the host file does not show the world
    /// as live.
    #[test]
    fn failed_storage_open_rolls_back_wake_state(
        world_name in world_name_strategy(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        let Ok(root) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let Ok(host) = HostLifecycle::open(root.path()) else {
            return Err(TestCaseError::fail("HostLifecycle::open failed"));
        };
        let host = Arc::new(host);
        if host.admit_create(&world_name).is_err() {
            return Err(TestCaseError::fail("admit_create failed"));
        }

        let mut worlds = BTreeMap::new();
        worlds.insert(world_name.clone(), 128);
        let storage = MockOpener::new(worlds, None, true, BTreeSet::new(), true);
        let opener = HostedOpener::new(storage, Arc::clone(&host));

        // Put world to sleep first, then attempt an open that fails in storage.
        opener.closed(&world_name);
        prop_assert_eq!(host.state(&world_name), Some(LifecycleState::Asleep));

        let open_res = rt.block_on(opener.open(&world_name, false));
        prop_assert!(open_res.is_err());
        prop_assert_eq!(host.state(&world_name), Some(LifecycleState::Asleep));

        // Unregistered world with create=false returns Ok(None) without error.
        let missing = rt.block_on(opener.open("never-registered", false));
        prop_assert!(matches!(missing, Ok(None)));
    }
}
