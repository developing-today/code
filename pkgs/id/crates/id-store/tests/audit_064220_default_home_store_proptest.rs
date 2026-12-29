//! Property-based tests for `id_store::default_home_store` (`DefaultHomeStore`).
//!
//! Covers hash-chained journal verification across QOTD, scoped-hash (`#176`),
//! TOFU pin, capability revocation, and route-state persistence/deletion
//! round-trips, plus fail-closed rejection of blank route-state namespaces.

use std::collections::{BTreeMap, BTreeSet};

use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DefaultHomeSnapshot, DefaultHomeStore, DefaultHomeStoreError,
    JournalOp,
};
use proptest::prelude::*;

/// Empty first-boot seed, the sibling audit_033024 `empty_seed` form:
/// every store operation requires the initialized marker that only
/// `load_or_seed` commits (journal entry #1, `SeedInitial`).
fn empty_seed() -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: [7_u8; 32],
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0_u8; 32],
    }
}

fn seeded_store() -> Result<DefaultHomeStore, TestCaseError> {
    let store = DefaultHomeStore::in_memory(None)
        .map_err(|err| TestCaseError::fail(format!("in_memory failed: {err}")))?;
    store
        .load_or_seed(empty_seed())
        .map_err(|err| TestCaseError::fail(format!("load_or_seed failed: {err}")))?;
    Ok(store)
}

fn safe_token_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=32,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "tok-0".to_owned()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_route_state_save_load_delete_roundtrip_and_journal_integrity(
        namespace in safe_token_strategy(),
        payload_a in prop::collection::vec(any::<u8>(), 0..=512),
        payload_b in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let store = seeded_store()?;
        prop_assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);

        if let Err(err) = store.save_route_state(&namespace, &payload_a) {
            return Err(TestCaseError::fail(format!("save_route_state(a) failed: {err}")));
        }
        let loaded_a = match store.load_route_state(&namespace) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load_route_state(a) failed: {err}"))),
        };
        prop_assert_eq!(loaded_a, Some(payload_a));

        if let Err(err) = store.save_route_state(&namespace, &payload_b) {
            return Err(TestCaseError::fail(format!("save_route_state(b) failed: {err}")));
        }
        let loaded_b = match store.load_route_state(&namespace) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load_route_state(b) failed: {err}"))),
        };
        prop_assert_eq!(loaded_b, Some(payload_b.clone()));

        let all = match store.load_all_route_states() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load_all_route_states failed: {err}"))),
        };
        prop_assert_eq!(all.get(&namespace), Some(&payload_b));

        let deleted = match store.delete_route_state(&namespace) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("delete_route_state failed: {err}"))),
        };
        prop_assert!(deleted);

        let deleted_again = match store.delete_route_state(&namespace) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("second delete_route_state failed: {err}"))),
        };
        prop_assert!(!deleted_again);

        let seq = match store.verify_journal() {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("verify_journal failed: {err}"))),
        };
        prop_assert!(seq >= 3);
    }

    #[test]
    fn prop_blank_route_state_namespace_rejected_fail_closed(
        spaces in prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..=8),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let blank: String = spaces.into_iter().collect();
        let store = seeded_store()?;

        let save_err = store.save_route_state(&blank, &payload);
        prop_assert!(matches!(save_err, Err(DefaultHomeStoreError::CorruptMeta(_))));

        let del_err = store.delete_route_state(&blank);
        prop_assert!(matches!(del_err, Err(DefaultHomeStoreError::CorruptMeta(_))));
    }

    #[test]
    fn prop_qotd_scoped_hash_tofu_and_revoke_advance_verified_journal(
        author in safe_token_strategy(),
        text in safe_token_strategy(),
        scope_id in safe_token_strategy(),
        alias in safe_token_strategy(),
        content in safe_token_strategy(),
        host in safe_token_strategy(),
        fingerprint in safe_token_strategy(),
        cap_ref in safe_token_strategy(),
    ) {
        let store = seeded_store()?;

        let q = match store.add_qotd(author.clone(), text.clone()) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("add_qotd failed: {err}"))),
        };
        prop_assert_eq!(q.author, author);
        prop_assert_eq!(q.text, text);

        let (key, rec) = match store.put_scoped_hash(&scope_id, &alias, &content) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("put_scoped_hash failed: {err}"))),
        };
        prop_assert!(!key.is_empty());
        prop_assert_eq!(rec.alias, alias);

        if let Err(err) = store.pin_tofu(&format!("{host}:1965"), &fingerprint) {
            return Err(TestCaseError::fail(format!("pin_tofu failed: {err}")));
        }
        if let Err(err) = store.revoke_cap(&cap_ref) {
            return Err(TestCaseError::fail(format!("revoke_cap failed: {err}")));
        }

        let seq = match store.verify_journal() {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("verify_journal failed: {err}"))),
        };
        // SeedInitial (#1) + AddQotd + PutScopedHash + PinTofu + RevokeCap.
        prop_assert_eq!(seq, 5);

        let blobs = match store.blob_count() {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("blob_count failed: {err}"))),
        };
        prop_assert!(blobs >= 4);
        prop_assert_eq!(JournalOp::SeedInitial.tag(), "seed_initial");
        prop_assert_eq!(JournalOp::AddQotd.tag(), "add_qotd");
    }
}
