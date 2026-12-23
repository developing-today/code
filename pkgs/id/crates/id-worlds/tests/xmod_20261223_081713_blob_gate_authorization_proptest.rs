//! Cross-module property-based tests for `blob_gate` and `world_blob_authorization`
//! (audit run `20261223-081713`, pick #1 `[123da94e2ed3]`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, hashseq_children,
};
use id_worlds::groups::worlds::Worlds;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug)]
struct CountingOpener {
    partition: Option<&'static str>,
    service: WorldService,
    creates: AtomicUsize,
}

impl WorldOpener for CountingOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async move { Ok((name == "alias").then(|| self.service.clone())) })
    }

    fn exists(&self, name: &str) -> bool {
        name == "alias"
    }

    fn list(&self) -> Vec<String> {
        vec!["alias".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn hash_from_tag(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn arb_jurisdiction() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
    ]
}

fn arb_partition() -> impl Strategy<Value = Option<&'static str>> {
    prop_oneof![Just(None), Just(Some("us")), Just(Some("eu"))]
}

fn build_fixture(
    partition: Option<&'static str>,
) -> Result<(WorldHub, Arc<CountingOpener>, WorldHandle), TestCaseError> {
    let core = WorldCore::new("immutable-world-id", WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    let world = WorldHandle::spawn(core);
    let opener = Arc::new(CountingOpener {
        partition,
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        opener.clone(),
        Some("admin".to_owned()),
        "alias",
        HubLimits::default(),
    );
    Ok((hub, opener, world))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `hashseq_children` returns empty on empty or non-32-byte-aligned payloads,
    /// and is an exact 32-byte chunk bijection otherwise.
    #[test]
    fn hashseq_children_length_and_chunk_bijection(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let children = hashseq_children(&bytes);
        if bytes.is_empty() || !bytes.len().is_multiple_of(32) {
            prop_assert!(children.is_empty());
        } else {
            prop_assert_eq!(children.len(), bytes.len() / 32);
            let mut reconstructed = Vec::with_capacity(bytes.len());
            for child in &children {
                reconstructed.extend_from_slice(child.as_bytes());
            }
            prop_assert_eq!(reconstructed, bytes);
        }
    }

    /// `build_reference_index` terminates on arbitrary cyclic graphs and maps
    /// every transitively reachable node to the exact union of ancestor worlds.
    #[test]
    fn build_reference_index_transitive_and_cycle_safe(
        roots in prop::collection::vec((0u8..8, 0u8..4), 0..12),
        edges in prop::collection::vec((0u8..8, 0u8..8), 0..20),
    ) {
        let mut adj: BTreeMap<Hash, Vec<Hash>> = BTreeMap::new();
        for (src, dst) in &edges {
            adj.entry(hash_from_tag(*src))
                .or_default()
                .push(hash_from_tag(*dst));
        }

        let refs: Vec<(Hash, String)> = roots
            .iter()
            .map(|(node, world_idx)| (hash_from_tag(*node), format!("world-{world_idx}")))
            .collect();

        let index = build_reference_index(refs.clone(), |h| {
            adj.get(h).cloned().unwrap_or_default()
        });

        // Reference BFS oracle per root reference.
        let mut expected: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        for (root_hash, world_key) in &refs {
            let mut visited: BTreeSet<Hash> = BTreeSet::new();
            let mut queue: VecDeque<Hash> = VecDeque::new();
            visited.insert(*root_hash);
            queue.push_back(*root_hash);
            while let Some(curr) = queue.pop_front() {
                expected.entry(curr).or_default().insert(world_key.clone());
                if let Some(nexts) = adj.get(&curr) {
                    for nxt in nexts {
                        if visited.insert(*nxt) {
                            queue.push_back(*nxt);
                        }
                    }
                }
            }
        }

        prop_assert_eq!(index, expected);
    }

    /// `RefreshingWorlds::try_refresh` preserves the previous snapshot on error
    /// and atomically swaps `WorldAccess::worlds_referencing` on success.
    #[test]
    fn refreshing_worlds_try_refresh_atomicity_and_world_access_consistency(
        initial_tags in prop::collection::vec((0u8..6, 0u8..4), 0..8),
        next_tags in prop::collection::vec((0u8..6, 0u8..4), 0..8),
        query_tag in 0u8..6,
    ) {
        let initial_refs = build_reference_index(
            initial_tags
                .iter()
                .map(|(h, w)| (hash_from_tag(*h), format!("w-{w}"))),
            |_| Vec::new(),
        );
        let next_refs = build_reference_index(
            next_tags
                .iter()
                .map(|(h, w)| (hash_from_tag(*h), format!("w-{w}"))),
            |_| Vec::new(),
        );

        let refreshing = RefreshingWorlds::new(FoldedWorlds::new(Worlds::default(), initial_refs.clone()));
        let probe = hash_from_tag(query_tag);

        let expected_initial: Vec<String> = initial_refs
            .get(&probe)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        prop_assert_eq!(refreshing.worlds_referencing(&probe), expected_initial.clone());

        // Failed rebuild must leave snapshot untouched.
        let failed: Result<(), &str> = refreshing.try_refresh(Err("simulated rebuild failure"));
        prop_assert!(failed.is_err());
        prop_assert_eq!(refreshing.worlds_referencing(&probe), expected_initial);

        // Successful rebuild atomically updates the exposed WorldAccess view.
        let ok_res: Result<(), &str> =
            refreshing.try_refresh(Ok(FoldedWorlds::new(Worlds::default(), next_refs.clone())));
        prop_assert!(ok_res.is_ok());
        let expected_next: Vec<String> = next_refs
            .get(&probe)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        prop_assert_eq!(refreshing.worlds_referencing(&probe), expected_next);
    }

    /// `resolve_world_blob_authorization` fails closed on missing caller,
    /// unassigned hub partition, jurisdiction mismatch, unknown alias, or
    /// revoked capability, and never triggers world creation.
    #[test]
    fn resolve_world_blob_authorization_fail_closed_matrix(
        partition in arb_partition(),
        caller_jurisdiction in arb_jurisdiction(),
        caller_present in any::<bool>(),
        use_valid_alias in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        rt.block_on(async {
            let (hub, opener, world) = build_fixture(partition)?;
            let (participant, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;

            let verified = VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: caller_jurisdiction,
            };
            let caller_opt = caller_present.then_some(&verified);
            let target_name = if use_valid_alias { "alias" } else { "missing" };

            let outcome = resolve_world_blob_authorization(
                &hub,
                caller_opt,
                target_name,
                cap.clone(),
            )
            .await;

            let should_allow = caller_present
                && use_valid_alias
                && partition == Some(caller_jurisdiction.as_str());

            if should_allow {
                let auth = outcome.map_err(|_| {
                    TestCaseError::fail("expected authorization success for matching partition")
                })?;
                prop_assert_eq!(auth.world_id(), "immutable-world-id");
                prop_assert_ne!(auth.world_id(), verified.binding_id.as_str());
                prop_assert_eq!(auth.jurisdiction(), caller_jurisdiction);
                prop_assert_eq!(auth.participant_id(), participant.id);

                // Live revocation must immediately deny the same capability.
                world
                    .revoke(participant.id)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;
                let after_revoke = resolve_world_blob_authorization(
                    &hub,
                    caller_opt,
                    target_name,
                    cap,
                )
                .await;
                prop_assert_eq!(after_revoke, Err(WorldBlobAccessDenied));
            } else {
                prop_assert_eq!(outcome, Err(WorldBlobAccessDenied));
            }

            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            let _ = world.shutdown().await;
            Ok(())
        })?;
    }
}
