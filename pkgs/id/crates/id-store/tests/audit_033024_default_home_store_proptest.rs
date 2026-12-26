//! Property-based tests for `default_home_store` durable ACID invariants
//! (Refs #176, #4405, #20785).
//!
//! Validates:
//! - Deterministic `load_or_seed` idempotence and `verify_journal` chain integrity
//!   on both in-memory and reopened on-disk `redb` stores.
//! - Strictly monotonic `q-{N}` allocation in `add_qotd` and `st-{N}` allocation
//!   in `append_stream_entry`, with exact journal sequence progression.
//! - `#176` `put_scoped_hash` scope isolation, BLAKE3 content-addressed blob
//!   verification (`get_verified_blob`), and atomic alias supersession within a
//!   scope without disturbing other scopes.
//! - `pin_tofu` and `revoke_cap` persistence round-trips across `load_or_seed`.
//! - `save_route_state` / `load_route_state` / `load_all_route_states` /
//!   `delete_route_state` BLAKE3 envelope verification, whitespace-namespace
//!   rejection (`CorruptMeta`), and no-op journal preservation when deleting an
//!   absent namespace.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot,
    DefaultHomeStore, DefaultHomeStoreError, JournalOp, QotdQuote, StreamEntry,
};
use proptest::prelude::*;

fn empty_seed(key_bytes: [u8; 32]) -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: key_bytes,
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0u8; 32],
    }
}

fn non_empty_token() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._:/-]{1,32}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("alpha".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `load_or_seed` must be idempotent on repeated calls, preserve the carrier
    /// signing key, and commit exactly journal entry #1 (`SeedInitial`).
    #[test]
    fn prop_load_or_seed_idempotent_and_journal_verified(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);
        prop_assert!(!DEFAULT_HOME_STORE_FILE_NAME.is_empty());
        prop_assert_eq!(JournalOp::SeedInitial.tag(), "seed_initial");

        let store = DefaultHomeStore::in_memory(None).unwrap();
        let first = store.load_or_seed(empty_seed(key_a)).unwrap();
        let second = store.load_or_seed(empty_seed(key_b)).unwrap();

        prop_assert_eq!(first.journal_seq, 1);
        prop_assert_eq!(second.journal_seq, 1);
        prop_assert_eq!(first.journal_head_hash, second.journal_head_hash);
        prop_assert_eq!(second.carrier_signing_key_bytes, key_a);
        prop_assert_eq!(second.carrier_signing_key().to_bytes(), key_a);
        prop_assert_eq!(store.verify_journal().unwrap(), 1);
    }

    /// `add_qotd` and `append_stream_entry` must allocate strictly monotonic
    /// `q-{N}` and `st-{N}` identifiers, keep `verify_journal()` consistent, and
    /// round-trip through `load_or_seed`.
    #[test]
    fn prop_monotonic_qotd_and_stream_allocations(
        key_bytes in any::<[u8; 32]>(),
        quotes in prop::collection::vec((non_empty_token(), non_empty_token()), 1..=6),
        bodies in prop::collection::vec(non_empty_token(), 1..=6),
    ) {
        let store = DefaultHomeStore::in_memory(None).unwrap();
        let _ = store.load_or_seed(empty_seed(key_bytes)).unwrap();

        let mut expected_quotes = Vec::with_capacity(quotes.len());
        for (idx, (author, text)) in quotes.into_iter().enumerate() {
            let q = store.add_qotd(author.clone(), text.clone()).unwrap();
            let expected_id = format!("q-{}", idx + 1);
            prop_assert_eq!(q.id.as_str(), expected_id.as_str());
            prop_assert_eq!(
                q.clone(),
                QotdQuote {
                    id: expected_id,
                    author,
                    text,
                }
            );
            expected_quotes.push(q);
        }

        let mut expected_entries = Vec::with_capacity(bodies.len());
        for (idx, body) in bodies.into_iter().enumerate() {
            let entry = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "tester".to_owned(),
                    body: body.clone(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            let expected_id = format!("st-{}", idx + 1);
            prop_assert_eq!(entry.id.as_str(), expected_id.as_str());
            expected_entries.push(entry);
        }

        let expected_seq = 1u64 + expected_quotes.len() as u64 + expected_entries.len() as u64;
        prop_assert_eq!(store.verify_journal().unwrap(), expected_seq);

        let snap = store.load_or_seed(empty_seed([0u8; 32])).unwrap();
        prop_assert_eq!(snap.qotd_quotes, expected_quotes);
        prop_assert_eq!(snap.stream_entries, expected_entries.clone());
        prop_assert_eq!(snap.next_stream_id, expected_entries.len() as u64 + 1);
        prop_assert_eq!(snap.journal_seq, expected_seq);
    }

    /// `#176` `put_scoped_hash` must isolate scopes, supersede prior hashes for
    /// the same `(scope_id, alias)`, store content under its BLAKE3 digest in
    /// `dh_blobs_v1`, and verify via `get_verified_blob`.
    #[test]
    fn prop_scoped_hash_isolation_supersession_and_blob_verification(
        key_bytes in any::<[u8; 32]>(),
        scope_a in non_empty_token(),
        scope_b_suffix in non_empty_token(),
        alias in non_empty_token(),
        content_1 in non_empty_token(),
        content_2 in non_empty_token(),
        content_b in non_empty_token(),
    ) {
        let scope_b = format!("{scope_a}-other-{scope_b_suffix}");
        let store = DefaultHomeStore::in_memory(None).unwrap();
        let _ = store.load_or_seed(empty_seed(key_bytes)).unwrap();

        let (hex_1, rec_1) = store.put_scoped_hash(&scope_a, &alias, &content_1).unwrap();
        let (hex_2, rec_2) = store.put_scoped_hash(&scope_a, &alias, &content_2).unwrap();
        let (hex_b, rec_b) = store.put_scoped_hash(&scope_b, &alias, &content_b).unwrap();

        prop_assert_eq!(rec_1.content.as_str(), content_1.as_str());
        prop_assert_eq!(rec_2.content.as_str(), content_2.as_str());
        prop_assert_eq!(rec_b.content.as_str(), content_b.as_str());

        let digest_2 = *blake3::hash(content_2.as_bytes()).as_bytes();
        let digest_2_hex = hex::encode(digest_2);
        prop_assert_eq!(hex_2.as_str(), digest_2_hex.as_str());
        prop_assert_eq!(
            store.get_verified_blob(&digest_2).unwrap(),
            Some(content_2.as_bytes().to_vec())
        );

        let snap = store.load_or_seed(empty_seed([0u8; 32])).unwrap();
        let map_a = snap.scoped_hashes.get(&scope_a).unwrap();
        prop_assert_eq!(map_a.len(), 1);
        prop_assert_eq!(map_a.get(&hex_2), Some(&rec_2));
        if hex_1 != hex_2 {
            prop_assert!(!map_a.contains_key(&hex_1));
        }

        let map_b = snap.scoped_hashes.get(&scope_b).unwrap();
        prop_assert_eq!(map_b.len(), 1);
        prop_assert_eq!(map_b.get(&hex_b), Some(&rec_b));
        prop_assert!(store.blob_count().unwrap() >= 1);
        prop_assert_eq!(store.verify_journal().unwrap(), 4);
    }

    /// `save_route_state`, `load_route_state`, `load_all_route_states`, and
    /// `delete_route_state` must round-trip arbitrary binary payloads, reject
    /// whitespace namespaces, and leave the journal unchanged when deleting an
    /// absent namespace.
    #[test]
    fn prop_route_state_roundtrip_delete_and_validation(
        key_bytes in any::<[u8; 32]>(),
        ns in non_empty_token(),
        payload_1 in prop::collection::vec(any::<u8>(), 0..=256),
        payload_2 in prop::collection::vec(any::<u8>(), 0..=256),
        host in non_empty_token(),
        fp in non_empty_token(),
        cap in non_empty_token(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);
        let store = DefaultHomeStore::open(&db_path, None).unwrap();
        let _ = store.load_or_seed(empty_seed(key_bytes)).unwrap();

        // Whitespace namespaces must be rejected without mutating the journal.
        prop_assert!(matches!(
            store.save_route_state("   ", &payload_1),
            Err(DefaultHomeStoreError::CorruptMeta(_))
        ));
        prop_assert!(matches!(
            store.delete_route_state("\t\n"),
            Err(DefaultHomeStoreError::CorruptMeta(_))
        ));
        prop_assert_eq!(store.verify_journal().unwrap(), 1);

        // Deleting an absent namespace returns Ok(false) with zero journal growth.
        prop_assert!(!store.delete_route_state(&ns).unwrap());
        prop_assert_eq!(store.verify_journal().unwrap(), 1);

        // Save, overwrite, pin TOFU, revoke cap, and verify reopen durability.
        store.save_route_state(&ns, &payload_1).unwrap();
        prop_assert_eq!(store.load_route_state(&ns).unwrap(), Some(payload_1));
        store.save_route_state(&ns, &payload_2).unwrap();
        prop_assert_eq!(store.load_route_state(&ns).unwrap(), Some(payload_2.clone()));
        store.pin_tofu(&host, &fp).unwrap();
        store.revoke_cap(&cap).unwrap();
        drop(store);

        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        prop_assert_eq!(reopened.verify_journal().unwrap(), 5);
        prop_assert_eq!(reopened.load_route_state(&ns).unwrap(), Some(payload_2.clone()));
        let all = reopened.load_all_route_states().unwrap();
        prop_assert_eq!(all.get(&ns), Some(&payload_2));

        let snap = reopened.load_or_seed(empty_seed([0u8; 32])).unwrap();
        prop_assert_eq!(snap.tofu_pins.get(&host).map(String::as_str), Some(fp.as_str()));
        prop_assert!(snap.revoked_caps.contains(&cap));

        // Deleting the existing namespace returns Ok(true) and advances journal.
        prop_assert!(reopened.delete_route_state(&ns).unwrap());
        prop_assert_eq!(reopened.load_route_state(&ns).unwrap(), None);
        prop_assert_eq!(reopened.verify_journal().unwrap(), 6);
    }
}
