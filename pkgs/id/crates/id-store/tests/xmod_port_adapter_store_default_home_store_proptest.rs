//! Cross-module property-based integration tests spanning `port_adapter`,
//! `store`, and `default_home_store` in `id-store` (Refs #4405).
//!
//! Validates:
//! 1. `port_adapter` atomic-scope gating and local vs. hosted write-policy enforcement.
//! 2. `port_adapter` definitive vs. readback-gated commit outcome resolution.
//! 3. `store` ephemeral `MemStore` ingest, `blob_size`, `open_reader`, and Bao range parity.
//! 4. `default_home_store` disk-backed `redb` route-state persistence, delete idempotence,
//!    whitespace rejection, and BLAKE3 journal chain integrity across reopen cycles.
//! 5. `default_home_store` scoped-hash tenant isolation, alias superseding, TOFU pins,
//!    and capability revocation invariants.
//! 6. End-to-end cross-module composition: `redb_profile` policy gating `DefaultHomeStore`
//!    writes and `store::open_store(true)` backing `mirror_blob_to_iroh` / `read_mirrored_blob`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use futures_lite::StreamExt as _;
use id_core::port::{Port as _, PortError, PortKind};
use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot,
    DefaultHomeStore, DefaultHomeStoreError,
};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::store::open_store;
use iroh_blobs::Hash;
use proptest::prelude::*;
use tokio::io::AsyncReadExt as _;

fn minimal_seed() -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: [7u8; 32],
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0u8; 32],
    }
}

fn arb_atomic_scope() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn arb_commit_outcome() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

fn arb_token() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..512)
}

fn run_async<F, T>(fut: F) -> Result<T, TestCaseError>
where
    F: std::future::Future<Output = Result<T, TestCaseError>>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("failed to build tokio runtime: {err}")))?;
    rt.block_on(fut)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Property 1: `redb_profile` vs `turso_profile` atomic-scope gating and
    /// local vs. hosted write-policy enforcement invariants.
    #[test]
    fn prop_port_adapter_scope_check_and_write_policy_enforcement(
        scope in arb_atomic_scope(),
        condition_met in any::<bool>(),
        declared_policies in prop::collection::vec(arb_token(), 0..5),
        query_policy in arb_token(),
    ) {
        let redb = redb_profile().with_enforced_write_policies(declared_policies.clone());
        let turso = turso_profile().with_enforced_write_policies(declared_policies.clone());

        prop_assert!(redb.is_local(), "assertion failed");
        prop_assert!(!turso.is_local(), "assertion failed");
        prop_assert_eq!(redb.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(turso.descriptor().kind, PortKind::RecordStore);

        // Deduplication invariant on `with_enforced_write_policies`.
        let unique_count: BTreeSet<&String> = declared_policies.iter().collect();
        prop_assert_eq!(redb.enforced_write_policies().len(), unique_count.len());
        prop_assert_eq!(turso.enforced_write_policies().len(), unique_count.len());

        // Scope capability mapping is monotonic and exact.
        let expected_cap = match scope {
            AtomicScope::SingleRecord => None,
            AtomicScope::SingleNamespace => Some(TXN_MULTI_RECORD),
            AtomicScope::WholeDatabase => Some(TXN_WHOLE_DATABASE),
        };
        prop_assert_eq!(scope.required_capability(), expected_cap);

        // redb unconditionally supports every scope up to WholeDatabase.
        prop_assert!(redb.declares_scope(scope, condition_met), "assertion failed");
        prop_assert!(redb.check_commit(scope, condition_met).is_ok(), "assertion failed");

        // turso unconditionally supports SingleRecord & SingleNamespace, and
        // conditionally supports WholeDatabase only when `condition_met` is true.
        let turso_expected_ok = scope <= AtomicScope::SingleNamespace || condition_met;
        prop_assert_eq!(turso.declares_scope(scope, condition_met), turso_expected_ok);
        match turso.check_commit(scope, condition_met) {
            Ok(()) => prop_assert!(turso_expected_ok, "assertion failed"),
            Err(PortError::Conditional { capability, condition }) => {
                prop_assert!(!turso_expected_ok, "assertion failed");
                prop_assert_eq!(capability, TXN_WHOLE_DATABASE);
                prop_assert!(!condition.is_empty(), "assertion failed");
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!(
                    "unexpected turso check_commit error: {other:?}"
                )));
            }
        }

        // Write-policy enforcement binds local adapters only; hosted adapters pass through.
        prop_assert!(turso.check_write_policy(&query_policy).is_ok(), "assertion failed");
        let is_declared = declared_policies.iter().any(|p| p == &query_policy);
        prop_assert_eq!(redb.enforces_write_policy(&query_policy), is_declared);
        match redb.check_write_policy(&query_policy) {
            Ok(()) => prop_assert!(is_declared, "assertion failed"),
            Err(PortError::UnenforceableWritePolicy { policy, port }) => {
                prop_assert!(!is_declared, "assertion failed");
                prop_assert_eq!(policy, query_policy);
                prop_assert_eq!(port, PortKind::RecordStore);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!(
                    "unexpected redb check_write_policy error: {other:?}"
                )));
            }
        }
    }

    /// Property 2: Definitive (`redb_profile`) vs. readback-gated (`turso_profile`)
    /// commit outcome resolution and retry-rule contracts.
    #[test]
    fn prop_port_adapter_outcome_resolution_contract(
        reported in arb_commit_outcome(),
        readback in prop::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        let turso = turso_profile();

        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);

        // Definitive profile preserves reported outcome regardless of readback.
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        // Ambiguous profile resolves `Unknown` strictly from readback evidence.
        let expected_turso = match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => CommitOutcome::Committed,
            (CommitOutcome::Unknown, Some(false)) => CommitOutcome::NotCommitted,
            (CommitOutcome::Unknown, None) => CommitOutcome::Unknown,
            (definitive, _) => definitive,
        };
        prop_assert_eq!(turso.resolve_outcome(reported, readback), expected_turso);
    }

    /// Property 3: Ephemeral `store::open_store(true)` ingest via `add_reader_temp`,
    /// `blob_size`, `open_reader`, and `export_bao_range_stream` byte-slice parity.
    #[test]
    fn prop_store_ephemeral_blob_ingest_size_and_bao_range_parity(
        payload in arb_payload(),
        raw_start in 0usize..600,
        raw_end in 0usize..600,
    ) {
        run_async(async move {
            let store = open_store(true)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_store(true) failed: {err}")))?;
            let expected_len = u64::try_from(payload.len())
                .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
            let expected_hash = Hash::from_bytes(*blake3::hash(&payload).as_bytes());

            let tag = store
                .add_reader_temp(Cursor::new(payload.clone()))
                .await
                .map_err(|err| TestCaseError::fail(format!("add_reader_temp failed: {err}")))?;
            let hash = tag.hash();
            prop_assert_eq!(hash, expected_hash);

            let reported_size = store
                .blob_size(hash)
                .await
                .map_err(|err| TestCaseError::fail(format!("blob_size failed: {err}")))?;
            prop_assert_eq!(reported_size, Some(expected_len));

            // Full readback via `open_reader`.
            let opened = store
                .open_reader(hash)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_reader failed: {err}")))?;
            let Some((reader_len, mut reader)) = opened else {
                return Err(TestCaseError::fail("open_reader returned None for present blob"));
            };
            prop_assert_eq!(reader_len, expected_len);
            let mut full_read = Vec::new();
            reader
                .read_to_end(&mut full_read)
                .await
                .map_err(|err| TestCaseError::fail(format!("reader read_to_end failed: {err}")))?;
            prop_assert_eq!(&full_read, &payload);

            // Bao range stream parity for arbitrary `[start, end)` bounds,
            // including inverted (`start >= end`) and clamped end ranges.
            let len = payload.len();
            let start = raw_start.min(len);
            let end = raw_end.min(len);
            let start_u64 = u64::try_from(start)
                .map_err(|err| TestCaseError::fail(format!("start conversion failed: {err}")))?;
            let end_u64 = u64::try_from(end)
                .map_err(|err| TestCaseError::fail(format!("end conversion failed: {err}")))?;

            let mut stream = store.export_bao_range_stream(hash, start_u64, end_u64);
            let mut ranged = Vec::new();
            while let Some(chunk) = stream.next().await {
                let bytes = chunk
                    .map_err(|err| TestCaseError::fail(format!("bao range chunk error: {err}")))?;
                ranged.extend_from_slice(&bytes);
            }

            if start >= end {
                prop_assert!(ranged.is_empty(), "assertion failed");
            } else {
                prop_assert_eq!(&ranged[..], &payload[start..end]);
            }

            drop(tag);
            store
                .shutdown()
                .await
                .map_err(|err| TestCaseError::fail(format!("store shutdown failed: {err}")))?;
            Ok(())
        })?;
    }

    /// Property 4: Disk-backed `DefaultHomeStore::open` route-state persistence,
    /// whitespace namespace rejection, idempotent delete, and reopen journal verification.
    #[test]
    fn prop_default_home_store_route_state_and_journal_persistence_roundtrip(
        ns_a in arb_token(),
        ns_b in arb_token(),
        payload_a in arb_payload(),
        payload_b in arb_payload(),
    ) {
        prop_assume!(ns_a != ns_b);
        prop_assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        {
            let store = DefaultHomeStore::open(&db_path, None)
                .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
            let snap = store
                .load_or_seed(minimal_seed())
                .map_err(|err| TestCaseError::fail(format!("load_or_seed failed: {err}")))?;
            prop_assert_eq!(snap.journal_seq, 1);

            // Empty / whitespace namespaces must be rejected without mutating journal.
            let empty_err = store.save_route_state("   ", &payload_a);
            prop_assert!(matches!(
                empty_err,
                Err(DefaultHomeStoreError::CorruptMeta(_))
            ), "assertion failed");
            let del_empty_err = store.delete_route_state("\t ");
            prop_assert!(matches!(
                del_empty_err,
                Err(DefaultHomeStoreError::CorruptMeta(_))
            ), "assertion failed");
            let seq_after_reject = store
                .verify_journal()
                .map_err(|err| TestCaseError::fail(format!("verify_journal failed: {err}")))?;
            prop_assert_eq!(seq_after_reject, 1);

            // Persist two distinct route-state namespaces.
            store
                .save_route_state(&ns_a, &payload_a)
                .map_err(|err| TestCaseError::fail(format!("save_route_state a failed: {err}")))?;
            store
                .save_route_state(&ns_b, &payload_b)
                .map_err(|err| TestCaseError::fail(format!("save_route_state b failed: {err}")))?;

            let loaded_a = store
                .load_route_state(&ns_a)
                .map_err(|err| TestCaseError::fail(format!("load_route_state a failed: {err}")))?;
            prop_assert_eq!(loaded_a.as_deref(), Some(payload_a.as_slice()));

            let all = store
                .load_all_route_states()
                .map_err(|err| TestCaseError::fail(format!("load_all_route_states failed: {err}")))?;
            prop_assert_eq!(all.len(), 2);
            prop_assert_eq!(all.get(&ns_a).map(Vec::as_slice), Some(payload_a.as_slice()));
            prop_assert_eq!(all.get(&ns_b).map(Vec::as_slice), Some(payload_b.as_slice()));

            // Delete `ns_a` once (returns true, appends journal) then again (returns false, no-op).
            let deleted_first = store
                .delete_route_state(&ns_a)
                .map_err(|err| TestCaseError::fail(format!("delete_route_state 1 failed: {err}")))?;
            prop_assert!(deleted_first, "assertion failed");
            let seq_after_del = store
                .verify_journal()
                .map_err(|err| TestCaseError::fail(format!("verify_journal failed: {err}")))?;
            prop_assert_eq!(seq_after_del, 4);

            let deleted_second = store
                .delete_route_state(&ns_a)
                .map_err(|err| TestCaseError::fail(format!("delete_route_state 2 failed: {err}")))?;
            prop_assert!(!deleted_second, "assertion failed");
            let seq_after_noop = store
                .verify_journal()
                .map_err(|err| TestCaseError::fail(format!("verify_journal failed: {err}")))?;
            prop_assert_eq!(seq_after_noop, 4);
        }

        // Reopen from disk and confirm persistence + full BLAKE3 journal chain integrity.
        let reopened = DefaultHomeStore::open(&db_path, None)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        let reopened_seq = reopened
            .verify_journal()
            .map_err(|err| TestCaseError::fail(format!("reopen verify_journal failed: {err}")))?;
        prop_assert_eq!(reopened_seq, 4);

        let snap = reopened
            .load_or_seed(minimal_seed())
            .map_err(|err| TestCaseError::fail(format!("reopen load_or_seed failed: {err}")))?;
        prop_assert_eq!(snap.journal_seq, 4);
        prop_assert!(!snap.route_states.contains_key(&ns_a), "assertion failed");
        prop_assert_eq!(
            snap.route_states.get(&ns_b).map(Vec::as_slice),
            Some(payload_b.as_slice())
        );
    }

    /// Property 5: Scoped-hash isolation across tenants, atomic alias superseding,
    /// BLAKE3 blob verification, TOFU pins, and capability revocations.
    #[test]
    fn prop_default_home_store_scoped_hash_supersede_and_tofu_revocation(
        scope_a in arb_token(),
        scope_b in arb_token(),
        alias in arb_token(),
        content_v1 in "[a-zA-Z0-9 _-]{1,64}",
        content_v2 in "[a-zA-Z0-9 _-]{1,64}",
        content_other in "[a-zA-Z0-9 _-]{1,64}",
        host_port in "[a-z]{3,10}:[0-9]{4}",
        fingerprint in "[0-9a-f]{16,32}",
        cap_ref in arb_token(),
    ) {
        prop_assume!(scope_a != scope_b);
        prop_assume!(content_v1 != content_v2);

        let store = DefaultHomeStore::in_memory(None)
            .map_err(|err| TestCaseError::fail(format!("in_memory failed: {err}")))?;
        store
            .load_or_seed(minimal_seed())
            .map_err(|err| TestCaseError::fail(format!("load_or_seed failed: {err}")))?;

        let (hash_v1, rec_v1) = store
            .put_scoped_hash(&scope_a, &alias, &content_v1)
            .map_err(|err| TestCaseError::fail(format!("put_scoped_hash v1 failed: {err}")))?;
        prop_assert_eq!(rec_v1.content, content_v1);

        let (hash_other, _) = store
            .put_scoped_hash(&scope_b, &alias, &content_other)
            .map_err(|err| TestCaseError::fail(format!("put_scoped_hash other failed: {err}")))?;

        // Supersede `(scope_a, alias)` with `content_v2`.
        let (hash_v2, rec_v2) = store
            .put_scoped_hash(&scope_a, &alias, &content_v2)
            .map_err(|err| TestCaseError::fail(format!("put_scoped_hash v2 failed: {err}")))?;
        prop_assert_eq!(rec_v2.content, content_v2.clone());
        prop_assert_ne!(&hash_v1, &hash_v2);

        // Verified blob lookup by BLAKE3 digest matches `content_v2`.
        let digest_v2 = *blake3::hash(content_v2.as_bytes()).as_bytes();
        let verified = store
            .get_verified_blob(&digest_v2)
            .map_err(|err| TestCaseError::fail(format!("get_verified_blob failed: {err}")))?;
        prop_assert_eq!(verified.as_deref(), Some(content_v2.as_bytes()));
        let blobs = store
            .blob_count()
            .map_err(|err| TestCaseError::fail(format!("blob_count failed: {err}")))?;
        prop_assert!(blobs >= 3, "assertion failed");

        // Pin TOFU and revoke a capability reference.
        store
            .pin_tofu(&host_port, &fingerprint)
            .map_err(|err| TestCaseError::fail(format!("pin_tofu failed: {err}")))?;
        store
            .revoke_cap(&cap_ref)
            .map_err(|err| TestCaseError::fail(format!("revoke_cap failed: {err}")))?;

        // Reload snapshot and assert scoped isolation, alias superseding, TOFU, and revocation.
        let snap = store
            .load_or_seed(minimal_seed())
            .map_err(|err| TestCaseError::fail(format!("reload snapshot failed: {err}")))?;
        let a_map = snap
            .scoped_hashes
            .get(&scope_a)
            .ok_or_else(|| TestCaseError::fail("missing scope_a in snapshot"))?;
        prop_assert!(!a_map.contains_key(&hash_v1), "assertion failed");
        prop_assert_eq!(
            a_map.get(&hash_v2).map(|r| r.content.as_str()),
            Some(content_v2.as_str())
        );

        let b_map = snap
            .scoped_hashes
            .get(&scope_b)
            .ok_or_else(|| TestCaseError::fail("missing scope_b in snapshot"))?;
        prop_assert_eq!(
            b_map.get(&hash_other).map(|r| r.content.as_str()),
            Some(content_other.as_str())
        );

        prop_assert_eq!(
            snap.tofu_pins.get(&host_port).map(String::as_str),
            Some(fingerprint.as_str())
        );
        prop_assert!(snap.revoked_caps.contains(&cap_ref), "assertion failed");
        prop_assert_eq!(snap.journal_seq, 6);
    }

    /// Property 6: End-to-end cross-module composition linking `port_adapter::redb_profile`
    /// write-policy gating, `DefaultHomeStore` atomic mutations, and `store::open_store(true)`
    /// blob mirroring (`mirror_blob_to_iroh` / `read_mirrored_blob` / `blob_size`).
    #[test]
    fn prop_cross_module_port_policy_gates_home_store_and_iroh_blob_mirror(
        enforced_policy in arb_token(),
        denied_policy in arb_token(),
        namespace in arb_token(),
        payload in arb_payload(),
    ) {
        prop_assume!(enforced_policy != denied_policy);

        run_async(async move {
            let profile = redb_profile().with_enforced_write_policies([enforced_policy.clone()]);
            let blob_store = open_store(true)
                .await
                .map_err(|err| TestCaseError::fail(format!("open_store(true) failed: {err}")))?;
            let home_store = DefaultHomeStore::in_memory(Some(blob_store.as_store()))
                .map_err(|err| TestCaseError::fail(format!("in_memory failed: {err}")))?;
            home_store
                .load_or_seed(minimal_seed())
                .map_err(|err| TestCaseError::fail(format!("load_or_seed failed: {err}")))?;

            // Undeclared policy must be refused by the local redb profile before any write.
            let refused = profile.check_write_policy(&denied_policy);
            prop_assert!(matches!(
                refused,
                Err(PortError::UnenforceableWritePolicy { .. })
            ), "assertion failed");
            let seq_before = home_store
                .verify_journal()
                .map_err(|err| TestCaseError::fail(format!("verify_journal failed: {err}")))?;
            prop_assert_eq!(seq_before, 1);

            // Declared policy + WholeDatabase atomic scope permits local commit.
            prop_assert!(profile.check_write_policy(&enforced_policy).is_ok(), "assertion failed");
            prop_assert!(profile.check_commit(AtomicScope::WholeDatabase, false).is_ok(), "assertion failed");
            home_store
                .save_route_state(&namespace, &payload)
                .map_err(|err| TestCaseError::fail(format!("save_route_state failed: {err}")))?;
            let outcome = profile.resolve_outcome(CommitOutcome::Committed, None);
            prop_assert_eq!(outcome, CommitOutcome::Committed);

            // Mirror the exact payload into the attached `iroh-blobs` store and verify parity.
            let digest = *blake3::hash(&payload).as_bytes();
            let expected_len = u64::try_from(payload.len())
                .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;

            let mirrored = home_store
                .mirror_blob_to_iroh(payload.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("mirror_blob_to_iroh failed: {err}")))?;
            prop_assert!(mirrored.is_some(), "assertion failed");

            let read_back = home_store
                .read_mirrored_blob(&digest)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_mirrored_blob failed: {err}")))?;
            prop_assert_eq!(read_back.as_deref(), Some(payload.as_slice()));

            // Verify the underlying `store::StoreType` reports exact size for the mirrored hash.
            let iroh_size = blob_store
                .blob_size(Hash::from_bytes(digest))
                .await
                .map_err(|err| TestCaseError::fail(format!("blob_size failed: {err}")))?;
            prop_assert_eq!(iroh_size, Some(expected_len));

            let seq_after = home_store
                .verify_journal()
                .map_err(|err| TestCaseError::fail(format!("verify_journal failed: {err}")))?;
            prop_assert_eq!(seq_after, 2);

            blob_store
                .shutdown()
                .await
                .map_err(|err| TestCaseError::fail(format!("blob_store shutdown failed: {err}")))?;
            Ok(())
        })?;
    }
}
