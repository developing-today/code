//! Host-mode admission around a hub's storage opener (#10693, #10698).
//!
//! `id serve --world-host` serves its worlds directory as a host data
//! root: every open a client asks for is first admitted by the host file
//! (an asleep world is recorded woken, an admin-authorised new world is
//! recorded created, an archived or operator-wake world is refused), and
//! taken back if the open then fails. An idle close is recorded asleep,
//! and the host's pins keep worlds open. [`HostedOpener`] puts that rule
//! around any [`WorldOpener`], so the serving node and the parity suite
//! run the same admission code.

use std::sync::Arc;

use crate::host::HostLifecycle;
use crate::world_hub::{OpenFuture, WorldOpener};

/// A storage opener under host-mode admission.
pub struct HostedOpener<O> {
    storage: O,
    host: Arc<HostLifecycle>,
    member_read_replica: Option<Arc<dyn WorldOpener>>,
}

impl<O: WorldOpener> HostedOpener<O> {
    /// Admit every open of `storage` through `host`.
    #[must_use]
    pub const fn new(storage: O, host: Arc<HostLifecycle>) -> Self {
        Self {
            storage,
            host,
            member_read_replica: None,
        }
    }

    /// Use `replicas` to open the configured read-only service for a hosted
    /// world's member joins. The opener must return a read-only service for
    /// the same world name; creation and admin traffic remain on `storage`.
    #[must_use]
    pub fn with_member_read_replica_opener(mut self, replicas: Arc<dyn WorldOpener>) -> Self {
        self.member_read_replica = Some(replicas);
        self
    }

    /// Unscoped storage keeps legacy admission; configured storage hides
    /// catalog mismatches without inferring authority from journal metadata.
    fn catalog_matches(&self, name: &str) -> Option<bool> {
        self.host
            .catalog_partition_matches(name, self.storage.partition())
    }

    /// The host file this opener records into.
    #[must_use]
    pub const fn host(&self) -> &Arc<HostLifecycle> {
        &self.host
    }

    /// The opener beneath the admission rule.
    #[must_use]
    pub const fn storage(&self) -> &O {
        &self.storage
    }
}

impl<O> std::fmt::Debug for HostedOpener<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostedOpener").finish_non_exhaustive()
    }
}

impl<O: WorldOpener> WorldOpener for HostedOpener<O> {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            // A foreign (or unassigned) catalog record is unknown even to
            // an admin create, before any lifecycle write or storage open.
            if self.catalog_matches(name) == Some(false)
                || (self.catalog_matches(name).is_none() && !create)
                || (!create && !self.storage.exists(name))
            {
                return Ok(None);
            }
            // Record the wake (or the create) before opening, and take it
            // back if the open fails, so the host file never shows a
            // world live that is not.
            let admission = self
                .host
                .admit_open(name, create, self.storage.partition())?;
            let opened = match self.storage.open(name, create).await {
                Ok(Some(service)) => match self.member_read_replica.as_ref() {
                    Some(replicas) => match replicas.open(name, false).await {
                        Ok(Some(replica)) => service.with_member_read_replica(replica).map(Some),
                        Ok(None) => Ok(Some(service)),
                        Err(error) => Err(error),
                    },
                    None => Ok(Some(service)),
                },
                other => other,
            };
            if !matches!(opened, Ok(Some(_)))
                && let Err(undo) = self.host.undo_wake(name, admission)
            {
                tracing::warn!(world = name, "host: could not undo wake: {undo:#}");
            }
            opened
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.catalog_matches(name) == Some(true) && self.storage.exists(name)
    }

    fn list(&self) -> Vec<String> {
        self.storage
            .list()
            .into_iter()
            .filter(|name| self.catalog_matches(name) == Some(true))
            .collect()
    }

    fn partition(&self) -> Option<&str> {
        self.storage.partition()
    }

    fn durable(&self) -> bool {
        self.storage.durable()
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        (self.catalog_matches(name) == Some(true))
            .then(|| self.storage.stored_bytes(name))
            .flatten()
    }

    fn closed(&self, name: &str) {
        if let Err(error) = self.host.record_closed(name) {
            tracing::warn!(world = name, "host: could not record idle close: {error:#}");
        }
        self.storage.closed(name);
    }

    fn pinned(&self, name: &str) -> bool {
        self.catalog_matches(name) == Some(true)
            && (self.host.pinned(name) || self.storage.pinned(name))
    }
}

/// A plain opener over a data root, as a local host opens worlds: each
/// world is `<root>/<name>`, opened by [`crate::host::open_in_root`]; an
/// admin-authorised create makes the directory first.
#[cfg(test)]
pub(crate) struct RootOpener {
    pub(crate) root: std::path::PathBuf,
}

#[cfg(test)]
impl WorldOpener for RootOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if !self.exists(name) {
                if !create {
                    return Ok(None);
                }
                std::fs::create_dir_all(self.root.join(name))?;
            }
            let (service, _) = crate::host::open_in_root(&self.root, name).await?;
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.root
            .join(name)
            .join(crate::world_storage::JOURNAL_FILE)
            .is_file()
    }

    fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| self.exists(&entry.file_name().to_string_lossy()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn durable(&self) -> bool {
        true
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        std::fs::metadata(
            self.root
                .join(name)
                .join(crate::world_storage::JOURNAL_FILE),
        )
        .ok()
        .map(|meta| meta.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::{
        directory::Directory,
        world::WorldJournal,
        world::{CapabilityBounds, EmptyWorldProgram, WorldCore, WorldHandle, WorldLimits},
        world_session::WorldService,
        world_store::FileJournal,
    };
    use std::collections::BTreeSet;

    struct FixedServiceOpener(WorldService);

    impl WorldOpener for FixedServiceOpener {
        fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
            Box::pin(async move { Ok(Some(self.0.clone())) })
        }

        fn exists(&self, _name: &str) -> bool {
            true
        }

        fn list(&self) -> Vec<String> {
            vec!["arena".to_owned()]
        }

        fn durable(&self) -> bool {
            false
        }
    }

    /// Oracle: opening a hosted world's configured replica source must
    /// install its read-only service on the primary returned to the hub;
    /// the primary retains its admin capability and write access.
    #[tokio::test]
    async fn hosted_opener_routes_join_to_configured_read_replica() {
        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
        host.admit_create("arena").unwrap();

        let world_id = "arena";
        let journal_path = root.path().join("replica-source.jsonl");
        let mut journal = FileJournal::open(&journal_path, world_id).unwrap().0;
        let mut core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (guest, _) = core
            .issue_capability(
                "guest",
                crate::world::WorldScopes::GUEST,
                CapabilityBounds::default(),
            )
            .unwrap();
        journal
            .append(&core.issued_entry(guest.id).unwrap())
            .unwrap();
        drop(journal);
        let verified = std::fs::read(&journal_path).unwrap();
        let restored = crate::world::restore_replica_journal(
            world_id,
            WorldLimits::default(),
            &verified,
            &Directory::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let (replica, _) =
            crate::world::serve_replica(restored, Box::<EmptyWorldProgram>::default()).unwrap();

        let primary = WorldService::new(
            WorldHandle::spawn_durable(
                WorldCore::new(world_id, WorldLimits::default()).unwrap(),
                Box::<EmptyWorldProgram>::default(),
                None,
            ),
            Some("admin-secret".to_owned()),
        );
        let replicas: Arc<dyn WorldOpener> =
            Arc::new(FixedServiceOpener(WorldService::new(replica, None)));
        let opener = HostedOpener::new(FixedServiceOpener(primary), host)
            .with_member_read_replica_opener(replicas);

        let opened = opener.open("arena", false).await.unwrap().unwrap();
        let join = opened
            .member_join_replica()
            .expect("configured replica is installed for member joins");
        assert!(join.world().is_read_only());
        assert!(join.admin_token.is_none());
        assert!(!opened.world().is_read_only());
        assert_eq!(opened.admin_token.as_deref(), Some("admin-secret"));
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;
        use std::collections::{BTreeMap, BTreeSet};
        use std::sync::Mutex;

        struct MemoryOpener {
            worlds: BTreeMap<String, (u64, bool)>,
            partition: Option<String>,
            durable: bool,
            closed: Arc<Mutex<Vec<String>>>,
        }

        impl WorldOpener for MemoryOpener {
            fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
                Box::pin(async { Ok(None) })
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
                self.closed.lock().unwrap().push(name.to_owned());
            }

            fn pinned(&self, name: &str) -> bool {
                self.worlds
                    .get(name)
                    .is_some_and(|(_, pinned)| *pinned)
            }
        }

        fn world_name_strategy() -> impl Strategy<Value = String> {
            "[a-z][a-z0-9-]{0,10}"
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(32))]

            #[test]
            fn prop_hosted_opener_filters_exists_list_and_stored_bytes_by_catalog_partition(
                entries in prop::collection::btree_map(
                    world_name_strategy(),
                    (any::<u64>(), any::<bool>(), any::<bool>()),
                    0..8,
                ),
                probe in world_name_strategy(),
                partitioned in any::<bool>(),
                durable in any::<bool>(),
            ) {
                let root = tempfile::tempdir().unwrap();
                let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
                let mut storage_worlds = BTreeMap::new();
                let mut admitted = BTreeSet::new();

                for (name, (bytes, storage_pinned, is_admitted)) in &entries {
                    storage_worlds.insert(name.clone(), (*bytes, *storage_pinned));
                    if *is_admitted {
                        host.admit_create(name).unwrap();
                        admitted.insert(name.clone());
                    }
                }

                let closed = Arc::new(Mutex::new(Vec::new()));
                let partition = partitioned.then(|| "region-a".to_owned());
                let opener = HostedOpener::new(
                    MemoryOpener {
                        worlds: storage_worlds.clone(),
                        partition: partition.clone(),
                        durable,
                        closed,
                    },
                    host,
                );

                prop_assert_eq!(opener.partition(), partition.as_deref());
                prop_assert_eq!(opener.durable(), durable);

                // Admitted worlds have jurisdiction() == None, so they match iff storage partition is None.
                let expected_visible: Vec<String> = if partitioned {
                    Vec::new()
                } else {
                    admitted.iter().cloned().collect()
                };
                prop_assert_eq!(opener.list(), expected_visible);

                for (name, (bytes, _)) in &storage_worlds {
                    let should_match = !partitioned && admitted.contains(name);
                    prop_assert_eq!(opener.exists(name), should_match);
                    prop_assert_eq!(
                        opener.stored_bytes(name),
                        should_match.then_some(*bytes)
                    );
                }

                if !storage_worlds.contains_key(&probe) {
                    prop_assert!(!opener.exists(&probe));
                    prop_assert_eq!(opener.stored_bytes(&probe), None);
                }
            }

            #[test]
            fn prop_hosted_opener_pinned_is_logical_or_gated_by_catalog_match(
                name in world_name_strategy(),
                admitted in any::<bool>(),
                host_pinned in any::<bool>(),
                storage_pinned in any::<bool>(),
                partitioned in any::<bool>(),
            ) {
                let root = tempfile::tempdir().unwrap();
                let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
                if admitted {
                    host.admit_create(&name).unwrap();
                    if host_pinned {
                        host.set_pinned(&name, true).unwrap();
                    }
                }

                let mut storage_worlds = BTreeMap::new();
                storage_worlds.insert(name.clone(), (128, storage_pinned));
                let opener = HostedOpener::new(
                    MemoryOpener {
                        worlds: storage_worlds,
                        partition: partitioned.then(|| "region-a".to_owned()),
                        durable: true,
                        closed: Arc::new(Mutex::new(Vec::new())),
                    },
                    host,
                );

                let catalog_matches = admitted && !partitioned;
                prop_assert_eq!(
                    opener.pinned(&name),
                    catalog_matches && (host_pinned || storage_pinned)
                );
            }

            #[test]
            fn prop_hosted_opener_closed_always_forwards_to_storage(
                name in world_name_strategy(),
                admitted in any::<bool>(),
            ) {
                let root = tempfile::tempdir().unwrap();
                let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
                if admitted {
                    host.admit_create(&name).unwrap();
                }

                let closed = Arc::new(Mutex::new(Vec::new()));
                let opener = HostedOpener::new(
                    MemoryOpener {
                        worlds: BTreeMap::new(),
                        partition: None,
                        durable: false,
                        closed: Arc::clone(&closed),
                    },
                    host,
                );

                opener.closed(&name);
                let closed_names = closed.lock().unwrap();
                prop_assert_eq!(closed_names.as_slice(), &[name]);
            }
        }
    }
}
