//! Pass-5 Batch 23 (`005026`) property-based tests for `id_store::default_home_store` (`Refs #176`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot,
    DefaultHomeStore, DefaultHomeStoreError,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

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

proptest! {
    #![proptest_config(proptest_cfg(32))]

    #[test]
    fn prop_route_state_save_load_delete_and_journal_chain(
        key_bytes in any::<[u8; 32]>(),
        ns_a in "[a-z0-9._:-]{1,24}",
        ns_b in "[a-z0-9._:-]{1,24}",
        payload_a in proptest::collection::vec(any::<u8>(), 0..=256),
        payload_b in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assume!(ns_a != ns_b);
        prop_assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);
        prop_assert_eq!(DEFAULT_HOME_STORE_FILE_NAME, ".default-home.redb");

        let store = match DefaultHomeStore::in_memory(None) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        if let Err(err) = store.load_or_seed(empty_seed(key_bytes)) {
            return Err(TestCaseError::fail(format!("load_or_seed failed: {err}")));
        }

        // Blank namespace fails closed on both save and delete.
        prop_assert!(matches!(
            store.save_route_state("   ", &payload_a),
            Err(DefaultHomeStoreError::CorruptMeta(_))
        ));
        prop_assert!(matches!(
            store.delete_route_state(""),
            Err(DefaultHomeStoreError::CorruptMeta(_))
        ));

        if let Err(err) = store.save_route_state(&ns_a, &payload_a) {
            return Err(TestCaseError::fail(format!("save ns_a failed: {err}")));
        }
        if let Err(err) = store.save_route_state(&ns_b, &payload_b) {
            return Err(TestCaseError::fail(format!("save ns_b failed: {err}")));
        }

        let got_a = match store.load_route_state(&ns_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load ns_a failed: {err}"))),
        };
        prop_assert_eq!(got_a, Some(payload_a.clone()));

        let all = match store.load_all_route_states() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load_all failed: {err}"))),
        };
        prop_assert_eq!(all.get(&ns_a), Some(&payload_a));
        prop_assert_eq!(all.get(&ns_b), Some(&payload_b));

        // Delete existing returns Ok(true), second delete returns Ok(false).
        let del1 = match store.delete_route_state(&ns_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("delete1 failed: {err}"))),
        };
        prop_assert!(del1);
        let del2 = match store.delete_route_state(&ns_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("delete2 failed: {err}"))),
        };
        prop_assert!(!del2);

        let after_del = match store.load_route_state(&ns_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("load after del failed: {err}"))),
        };
        prop_assert_eq!(after_del, None);

        let journal_len = match store.verify_journal() {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("verify_journal failed: {err}"))),
        };
        prop_assert!(journal_len >= 3);
    }

    #[test]
    fn prop_scoped_hash_supersedes_same_alias_and_isolates_scopes(
        key_bytes in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,16}",
        scope_b in "[a-z0-9_-]{1,16}",
        alias in "[a-z0-9_-]{1,16}",
        content1 in "[a-zA-Z0-9 _-]{1,64}",
        content2 in "[a-zA-Z0-9 _-]{1,64}",
    ) {
        prop_assume!(scope_a != scope_b);
        prop_assume!(content1 != content2);

        let store = match DefaultHomeStore::in_memory(None) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        if let Err(err) = store.load_or_seed(empty_seed(key_bytes)) {
            return Err(TestCaseError::fail(format!("load_or_seed failed: {err}")));
        }

        let (hex1, rec1) = match store.put_scoped_hash(&scope_a, &alias, &content1) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("put1 failed: {err}"))),
        };
        prop_assert_eq!(rec1.content.as_str(), content1.as_str());
        let expected_digest1 = *blake3::hash(content1.as_bytes()).as_bytes();
        prop_assert_eq!(hex1, hex::encode(expected_digest1));

        // Same alias in scope_b is isolated.
        let (hex_b, _) = match store.put_scoped_hash(&scope_b, &alias, &content1) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("put_b failed: {err}"))),
        };
        prop_assert_eq!(hex_b, hex::encode(expected_digest1));

        // Updating same alias in scope_a supersedes the prior hash in scope_a only.
        let (hex2, rec2) = match store.put_scoped_hash(&scope_a, &alias, &content2) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("put2 failed: {err}"))),
        };
        prop_assert_eq!(rec2.content.as_str(), content2.as_str());
        let expected_digest2 = *blake3::hash(content2.as_bytes()).as_bytes();
        prop_assert_eq!(&hex2, &hex::encode(expected_digest2));

        let blob2 = match store.get_verified_blob(&expected_digest2) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_verified_blob failed: {err}"))),
        };
        prop_assert_eq!(blob2, Some(content2.as_bytes().to_vec()));

        let snap = match store.load_or_seed(empty_seed([0u8; 32])) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("reload failed: {err}"))),
        };
        let scope_a_map = snap.scoped_hashes.get(&scope_a);
        prop_assert!(scope_a_map.is_some_and(|m| m.len() == 1 && m.contains_key(&hex2)));
        let scope_b_map = snap.scoped_hashes.get(&scope_b);
        prop_assert!(scope_b_map.is_some_and(|m| m.len() == 1 && m.contains_key(&hex::encode(expected_digest1))));
        prop_assert!(store.verify_journal().is_ok());
    }

    #[test]
    fn prop_qotd_tofu_and_revoke_cap_survive_reload(
        key_bytes in any::<[u8; 32]>(),
        quotes in proptest::collection::vec(("[a-z]{1,12}", "[a-z ]{1,32}"), 1..=5),
        host_port in "[a-z]{2,10}:[0-9]{2,5}",
        fingerprint in "[a-f0-9]{16,32}",
        cap_ref in "[a-z0-9:/_-]{4,24}",
    ) {
        let store = match DefaultHomeStore::in_memory(None) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        if let Err(err) = store.load_or_seed(empty_seed(key_bytes)) {
            return Err(TestCaseError::fail(format!("load_or_seed failed: {err}")));
        }

        for (idx, (author, text)) in quotes.iter().enumerate() {
            let q = match store.add_qotd(author.clone(), text.clone()) {
                Ok(q) => q,
                Err(err) => return Err(TestCaseError::fail(format!("add_qotd failed: {err}"))),
            };
            prop_assert_eq!(q.id, format!("q-{}", idx + 1));
            prop_assert_eq!(&q.author, author);
            prop_assert_eq!(&q.text, text);
        }

        if let Err(err) = store.pin_tofu(&host_port, &fingerprint) {
            return Err(TestCaseError::fail(format!("pin_tofu failed: {err}")));
        }
        if let Err(err) = store.revoke_cap(&cap_ref) {
            return Err(TestCaseError::fail(format!("revoke_cap failed: {err}")));
        }

        let reloaded = match store.load_or_seed(empty_seed([0u8; 32])) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("reload failed: {err}"))),
        };
        prop_assert_eq!(reloaded.qotd_quotes.len(), quotes.len());
        prop_assert_eq!(reloaded.tofu_pins.get(&host_port), Some(&fingerprint));
        prop_assert!(reloaded.revoked_caps.contains(&cap_ref));
        prop_assert!(store.verify_journal().is_ok());
    }
}
