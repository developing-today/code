//! Cross-module property-based integration tests for `store`,
//! `default_home_store`, `content_store`, and `port_adapter` (Phase 4, Run 31).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

use id_core::id_shape::{ContentId, HashProfile, ParsePolicy};
use id_core::port::PortError;
use id_store::content_store::{BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError};
use id_store::default_home_store::{DefaultHomeSnapshot, DefaultHomeStore};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, redb_profile, turso_profile,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Default)]
struct MemBlobBackend {
    blobs: Mutex<HashMap<Hash, Vec<u8>>>,
}

impl BlobBackend for MemBlobBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?;
        Ok(guard.contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?;
        Ok(guard.get(&hash).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?;
        guard.insert(hash, bytes);
        Ok(hash)
    }
}

fn empty_snapshot(seed: [u8; 32]) -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: seed,
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0u8; 32],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn port_adapter_profiles_enforce_scope_policy_and_outcome_rules(
        policy_name in "[a-z][a-z0-9._-]{1,20}",
        other_policy in "[a-z][a-z0-9._-]{1,20}",
        condition_met in any::<bool>(),
        readback in any::<Option<bool>>(),
    ) {
        let local = redb_profile().with_enforced_write_policies([policy_name.clone()]);
        let hosted = turso_profile();

        prop_assert!(local.is_local(), "assertion failed");
        prop_assert!(!hosted.is_local(), "assertion failed");
        prop_assert_eq!(local.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(hosted.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(local.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert_eq!(hosted.retry_rule(), RetryRule::ReadbackBeforeRetry);

        prop_assert!(local.check_write_policy(&policy_name).is_ok(), "assertion failed");
        if other_policy != policy_name {
            prop_assert!(matches!(
                local.check_write_policy(&other_policy),
                Err(PortError::UnenforceableWritePolicy { .. })
            ), "assertion failed");
        }
        prop_assert!(hosted.check_write_policy(&other_policy).is_ok(), "assertion failed");

        prop_assert!(local.check_commit(AtomicScope::WholeDatabase, condition_met).is_ok(), "assertion failed");
        prop_assert!(hosted.check_commit(AtomicScope::SingleNamespace, condition_met).is_ok(), "assertion failed");
        let hosted_whole = hosted.check_commit(AtomicScope::WholeDatabase, condition_met);
        if condition_met {
            prop_assert!(hosted_whole.is_ok(), "assertion failed");
        } else {
            prop_assert!(matches!(hosted_whole, Err(PortError::Conditional { .. })), "assertion failed");
        }

        let resolved_hosted = hosted.resolve_outcome(CommitOutcome::Unknown, readback);
        match readback {
            Some(true) => prop_assert_eq!(resolved_hosted, CommitOutcome::Committed),
            Some(false) => prop_assert_eq!(resolved_hosted, CommitOutcome::NotCommitted),
            None => prop_assert_eq!(resolved_hosted, CommitOutcome::Unknown),
        }
    }

    #[test]
    fn content_store_ingest_idempotence_and_limit_enforcement(
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        rt.block_on(async move {
            let store = ContentStore::new(
                MemBlobBackend::default(),
                ContentStoreConfig {
                    policy: ParsePolicy::ALL,
                    max_object_bytes: 128,
                },
            );
            let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload)?;
            let first = store
                .ingest(&cid, payload.len() as u64, payload.as_slice())
                .await?;
            assert!(first.newly_stored);
            assert_eq!(first.bytes, payload.len() as u64);

            let second = store
                .ingest(&cid, payload.len() as u64, payload.as_slice())
                .await?;
            assert!(!second.newly_stored);
            assert!(store.contains(&cid).await?);
            assert_eq!(store.get(&cid).await?, Some(payload.clone()));

            let tiny_store = ContentStore::new(
                MemBlobBackend::default(),
                ContentStoreConfig {
                    policy: ParsePolicy::ALL,
                    max_object_bytes: 0,
                },
            );
            if !payload.is_empty() {
                let err = tiny_store
                    .ingest(&cid, payload.len() as u64, payload.as_slice())
                    .await;
                assert!(matches!(err, Err(ContentStoreError::Rejected(_))));
            }
            Ok::<(), anyhow::Error>(())
        })
        .map_err(|err: anyhow::Error| TestCaseError::fail(format!("{err}")))?;
    }

    #[test]
    fn default_home_store_seed_idempotence_and_qotd_monotonicity(
        seed in any::<[u8; 32]>(),
        author in "[A-Za-z ]{1,24}",
        text_a in "[A-Za-z0-9 .,]{1,48}",
        text_b in "[A-Za-z0-9 .,]{1,48}",
    ) {
        let store = DefaultHomeStore::in_memory(None)?;
        let snap1 = store.load_or_seed(empty_snapshot(seed))?;
        let snap2 = store.load_or_seed(empty_snapshot(seed))?;
        prop_assert_eq!(snap1.journal_seq, snap2.journal_seq);
        prop_assert_eq!(snap1.journal_head_hash, snap2.journal_head_hash);

        let q1 = store.add_qotd(author.clone(), text_a)?;
        let q2 = store.add_qotd(author, text_b)?;
        prop_assert_eq!(q1.id, "q-1");
        prop_assert_eq!(q2.id, "q-2");
    }
}
