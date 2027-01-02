//! Pass 7 Batch 4 (`104755`) integration property tests for
//! `id_store::default_home_store` (`Refs #4405`, `Refs #8750`).

use std::collections::{BTreeMap, BTreeSet};

use id_store::default_home_store::{
    DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot, DefaultHomeStore, DefaultHomeStoreError,
    JournalOp,
};
use proptest::prelude::*;

fn empty_seed(key_byte: u8) -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: [key_byte; 32],
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0u8; 32],
    }
}

#[derive(Debug, Clone)]
enum RouteOp {
    Save(String, Vec<u8>),
    Delete(String),
}

fn valid_ns_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("ns-alpha".to_owned()),
        Just("ns-beta".to_owned()),
        Just("ns-gamma".to_owned()),
        "[a-z][a-z0-9_-]{0,12}".prop_map(|s| s),
    ]
}

fn route_op_strategy() -> impl Strategy<Value = RouteOp> {
    prop_oneof![
        (
            valid_ns_strategy(),
            prop::collection::vec(any::<u8>(), 0..64)
        )
            .prop_map(|(ns, payload)| RouteOp::Save(ns, payload)),
        valid_ns_strategy().prop_map(RouteOp::Delete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn default_home_seed_is_idempotent_and_journal_chain_verifies(
        key_a in any::<u8>(),
        key_b in any::<u8>(),
        pins in prop::collection::btree_map("[a-z]{2,8}:[0-9]{2,4}", "[0-9a-f]{8,16}", 0..4),
        caps in prop::collection::btree_set("cap-[a-z0-9]{1,8}", 0..4),
        routes in prop::collection::btree_map("[a-z][a-z0-9_-]{0,8}", prop::collection::vec(any::<u8>(), 0..32), 0..4),
    ) {
        let store = DefaultHomeStore::in_memory(None)
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;

        let mut seed_a = empty_seed(key_a);
        seed_a.tofu_pins = pins.clone();
        seed_a.revoked_caps = caps.clone();
        seed_a.route_states = routes.clone();

        let first = store
            .load_or_seed(seed_a)
            .map_err(|e| TestCaseError::fail(format!("first load_or_seed failed: {e}")))?;
        prop_assert_eq!(first.journal_seq, 1);
        prop_assert_eq!(first.carrier_signing_key_bytes, [key_a; 32]);
        prop_assert_eq!(&first.tofu_pins, &pins);
        prop_assert_eq!(&first.revoked_caps, &caps);
        prop_assert_eq!(&first.route_states, &routes);

        let mut seed_b = empty_seed(key_b.wrapping_add(1));
        seed_b.revoked_caps.insert("cap-ignored".to_owned());

        let second = store
            .load_or_seed(seed_b)
            .map_err(|e| TestCaseError::fail(format!("second load_or_seed failed: {e}")))?;
        prop_assert_eq!(second, first);

        let verified_seq = store
            .verify_journal()
            .map_err(|e| TestCaseError::fail(format!("verify_journal failed: {e}")))?;
        prop_assert_eq!(verified_seq, 1);
    }

    #[test]
    fn default_home_route_state_crud_matches_btreemap_model_and_journal_seq(
        ops in prop::collection::vec(route_op_strategy(), 1..20),
    ) {
        let store = DefaultHomeStore::in_memory(None)
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;
        let seeded = store
            .load_or_seed(empty_seed(7))
            .map_err(|e| TestCaseError::fail(format!("load_or_seed failed: {e}")))?;
        let mut expected_seq = seeded.journal_seq;
        let mut model: BTreeMap<String, Vec<u8>> = BTreeMap::new();

        for op in ops {
            match op {
                RouteOp::Save(ns, payload) => {
                    store
                        .save_route_state(&ns, &payload)
                        .map_err(|e| TestCaseError::fail(format!("save_route_state failed: {e}")))?;
                    model.insert(ns.clone(), payload.clone());
                    expected_seq += 1;

                    let loaded = store
                        .load_route_state(&ns)
                        .map_err(|e| TestCaseError::fail(format!("load_route_state failed: {e}")))?;
                    prop_assert_eq!(loaded, Some(payload));
                }
                RouteOp::Delete(ns) => {
                    let removed = store
                        .delete_route_state(&ns)
                        .map_err(|e| TestCaseError::fail(format!("delete_route_state failed: {e}")))?;
                    let model_removed = model.remove(&ns).is_some();
                    prop_assert_eq!(removed, model_removed);
                    if model_removed {
                        expected_seq += 1;
                    }
                    let loaded = store
                        .load_route_state(&ns)
                        .map_err(|e| TestCaseError::fail(format!("load_route_state failed: {e}")))?;
                    prop_assert_eq!(loaded, None);
                }
            }
        }

        let all = store
            .load_all_route_states()
            .map_err(|e| TestCaseError::fail(format!("load_all_route_states failed: {e}")))?;
        prop_assert_eq!(all, model);

        let verified_seq = store
            .verify_journal()
            .map_err(|e| TestCaseError::fail(format!("verify_journal failed: {e}")))?;
        prop_assert_eq!(verified_seq, expected_seq);
    }

    #[test]
    fn default_home_whitespace_namespace_rejected_without_journal_mutation(
        ws in "[ \t\r\n]{0,6}",
        payload in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let store = DefaultHomeStore::in_memory(None)
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;
        let _ = store
            .load_or_seed(empty_seed(3))
            .map_err(|e| TestCaseError::fail(format!("load_or_seed failed: {e}")))?;

        let save_res = store.save_route_state(&ws, &payload);
        prop_assert!(matches!(save_res, Err(DefaultHomeStoreError::CorruptMeta(_))));

        let del_res = store.delete_route_state(&ws);
        prop_assert!(matches!(del_res, Err(DefaultHomeStoreError::CorruptMeta(_))));

        let verified_seq = store
            .verify_journal()
            .map_err(|e| TestCaseError::fail(format!("verify_journal failed: {e}")))?;
        prop_assert_eq!(verified_seq, 1);
    }

    #[test]
    fn default_home_scoped_hash_tofu_revoke_and_qotd_persist_across_reopen(
        author in "[a-zA-Z0-9 _-]{1,20}",
        quote_text in "[a-zA-Z0-9 .,!?_-]{1,48}",
        scope_id in "[a-z]{2,8}",
        alias in "[a-z]{2,8}\\.txt",
        content in "[a-zA-Z0-9 _-]{1,64}",
        host_port in "[a-z]{2,8}:[0-9]{2,4}",
        fingerprint in "[0-9a-f]{16}",
        cap_ref in "cap-[a-z0-9]{2,10}",
    ) {
        let tmp = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let db_path = tmp.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        let expected_digest = *blake3::hash(content.as_bytes()).as_bytes();
        let expected_hex = hex::encode(expected_digest);

        let (qotd, hash_hex, expected_seq, expected_blobs) = {
            let store = DefaultHomeStore::open(&db_path, None)
                .map_err(|e| TestCaseError::fail(format!("open failed: {e}")))?;
            let _ = store
                .load_or_seed(empty_seed(42))
                .map_err(|e| TestCaseError::fail(format!("load_or_seed failed: {e}")))?;

            let q = store
                .add_qotd(author.clone(), quote_text.clone())
                .map_err(|e| TestCaseError::fail(format!("add_qotd failed: {e}")))?;
            let (hex_id, rec) = store
                .put_scoped_hash(&scope_id, &alias, &content)
                .map_err(|e| TestCaseError::fail(format!("put_scoped_hash failed: {e}")))?;
            prop_assert_eq!(&hex_id, &expected_hex);
            prop_assert_eq!(&rec.scope_id, &scope_id);
            prop_assert_eq!(&rec.alias, &alias);
            prop_assert_eq!(&rec.content, &content);

            let verified_blob = store
                .get_verified_blob(&expected_digest)
                .map_err(|e| TestCaseError::fail(format!("get_verified_blob failed: {e}")))?;
            prop_assert_eq!(verified_blob, Some(content.as_bytes().to_vec()));

            store
                .pin_tofu(&host_port, &fingerprint)
                .map_err(|e| TestCaseError::fail(format!("pin_tofu failed: {e}")))?;
            store
                .revoke_cap(&cap_ref)
                .map_err(|e| TestCaseError::fail(format!("revoke_cap failed: {e}")))?;

            let seq = store
                .verify_journal()
                .map_err(|e| TestCaseError::fail(format!("verify_journal failed: {e}")))?;
            let blobs = store
                .blob_count()
                .map_err(|e| TestCaseError::fail(format!("blob_count failed: {e}")))?;
            (q, hex_id, seq, blobs)
        };

        let reopened = DefaultHomeStore::open(&db_path, None)
            .map_err(|e| TestCaseError::fail(format!("reopen failed: {e}")))?;
        let hydrated = reopened
            .load_or_seed(empty_seed(99))
            .map_err(|e| TestCaseError::fail(format!("reopened load_or_seed failed: {e}")))?;

        prop_assert_eq!(hydrated.carrier_signing_key_bytes, [42u8; 32]);
        prop_assert_eq!(hydrated.qotd_quotes, vec![qotd]);
        prop_assert_eq!(
            hydrated.tofu_pins.get(&host_port).map(String::as_str),
            Some(fingerprint.as_str())
        );
        prop_assert!(hydrated.revoked_caps.contains(&cap_ref));
        prop_assert_eq!(
            hydrated
                .scoped_hashes
                .get(&scope_id)
                .and_then(|m| m.get(&hash_hex))
                .map(|r| r.content.as_str()),
            Some(content.as_str())
        );

        let reopened_seq = reopened
            .verify_journal()
            .map_err(|e| TestCaseError::fail(format!("reopened verify_journal failed: {e}")))?;
        prop_assert_eq!(reopened_seq, expected_seq);

        let reopened_blobs = reopened
            .blob_count()
            .map_err(|e| TestCaseError::fail(format!("reopened blob_count failed: {e}")))?;
        prop_assert_eq!(reopened_blobs, expected_blobs);
    }
}

#[test]
fn default_home_journal_op_tags_unique_and_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    let all_ops = [
        JournalOp::SeedInitial,
        JournalOp::AddQotd,
        JournalOp::AppendStream,
        JournalOp::UpsertSession,
        JournalOp::PutScopedHash,
        JournalOp::PinTofu,
        JournalOp::RevokeCap,
        JournalOp::PutRecoEdge,
        JournalOp::SaveRouteState,
        JournalOp::DeleteRouteState,
    ];
    let mut tags = BTreeSet::new();
    for op in all_ops {
        let tag = op.tag();
        assert!(!tag.is_empty());
        assert!(tags.insert(tag), "duplicate tag: {tag}");
        let encoded = serde_json::to_string(&op)?;
        let decoded: JournalOp = serde_json::from_str(&encoded)?;
        assert_eq!(decoded, op);
    }
    assert_eq!(tags.len(), all_ops.len());
    Ok(())
}
