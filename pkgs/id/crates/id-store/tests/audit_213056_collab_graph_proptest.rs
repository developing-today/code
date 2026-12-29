//! Additive property-based audit suite for `id_store::collab_graph`
//! (run `213056`, Refs #32506, #32708, #4405, #20785).
//!
//! Covers `Descriptor::new`/`id` validation and determinism, `snapshot_bytes`
//! and `snapshot_id` key-order invariance and coordinate bounds, `DocumentLog`
//! create/checkpoint/latest/snapshot persistence round-trips, classification
//! ceiling enforcement, and `open_existing` refusal of non-existent paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;
use serde_json::{Map, Value, json};

use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes, snapshot_id};

const GRAPH_PREFIX: &str = "content/raw-blake3-256.";

fn hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn graph_id() -> impl Strategy<Value = String> {
    hex64().prop_map(|h| format!("{GRAPH_PREFIX}{h}"))
}

fn valid_mode() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("rich"), Just("markdown"), Just("plain"), Just("raw")]
}

fn namespace_classification() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("public"), Just("internal"), Just("private")]
}

fn safe_coord() -> impl Strategy<Value = i64> {
    -1_000_000i64..=1_000_000i64
}

fn pm_doc_with_keys(a: i64, b: &str) -> (Value, Value) {
    let mut m1 = Map::new();
    m1.insert("type".to_owned(), Value::String("doc".to_owned()));
    m1.insert("alpha".to_owned(), json!(a));
    m1.insert("zeta".to_owned(), Value::String(b.to_owned()));

    let mut m2 = Map::new();
    m2.insert("zeta".to_owned(), Value::String(b.to_owned()));
    m2.insert("alpha".to_owned(), json!(a));
    m2.insert("type".to_owned(), Value::String("doc".to_owned()));

    (Value::Object(m1), Value::Object(m2))
}

proptest! {
    #[test]
    fn descriptor_id_is_deterministic_and_graph_prefixed(
        origin in hex64(),
        owner_id in graph_id(),
        build in graph_id(),
        mode in valid_mode(),
        classification in namespace_classification(),
    ) {
        let d = Descriptor::new(&origin, "namespace", &owner_id, mode, &build, classification).unwrap();
        let id1 = d.id().unwrap();
        let id2 = d.id().unwrap();
        prop_assert_eq!(&id1, &id2);
        prop_assert!(id1.starts_with(GRAPH_PREFIX));
        prop_assert_eq!(id1.len(), GRAPH_PREFIX.len() + 64);

        let expected_schema = if mode == "raw" { "rawSchema" } else { "richSchema" };
        prop_assert_eq!(d.editor.schema.as_str(), expected_schema);
    }

    #[test]
    fn namespace_descriptor_rejects_sensitive_classification(
        origin in hex64(),
        owner_id in graph_id(),
        build in graph_id(),
        mode in valid_mode(),
    ) {
        let res = Descriptor::new(&origin, "namespace", &owner_id, mode, &build, "sensitive");
        prop_assert!(res.is_err());
    }

    #[test]
    fn snapshot_bytes_and_id_are_key_order_invariant(
        coord in safe_coord(),
        text in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let (doc_a, doc_b) = pm_doc_with_keys(coord, &text);
        let bytes_a = snapshot_bytes(&doc_a).unwrap();
        let bytes_b = snapshot_bytes(&doc_b).unwrap();
        prop_assert_eq!(&bytes_a, &bytes_b);
        prop_assert_eq!(snapshot_id(&doc_a).unwrap(), snapshot_id(&doc_b).unwrap());
    }

    #[test]
    fn snapshot_bytes_rejects_non_doc_or_invalid_field_names(
        bad_type in "[a-z]{1,8}",
    ) {
        prop_assume!(bad_type != "doc");
        let non_doc = json!({"type": bad_type});
        prop_assert!(snapshot_bytes(&non_doc).is_err());

        let bad_key = json!({"type": "doc", "1bad": 0});
        prop_assert!(snapshot_bytes(&bad_key).is_err());

        let float_coord = json!({"type": "doc", "x": 1.5});
        prop_assert!(snapshot_bytes(&float_coord).is_err());
    }

    #[test]
    fn document_log_create_checkpoint_and_ceiling_round_trip(
        origin in hex64(),
        rev2 in hex64(),
        owner_id in graph_id(),
        build in graph_id(),
        mode in valid_mode(),
        coord1 in safe_coord(),
        coord2 in safe_coord(),
    ) {
        prop_assume!(origin != rev2);
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("collab.redb");

        let log = DocumentLog::open(&db_path).unwrap();
        let desc = Descriptor::new(&origin, "namespace", &owner_id, mode, &build, "internal").unwrap();
        let doc_id = desc.id().unwrap();

        let (pm1, _) = pm_doc_with_keys(coord1, "v1");
        let snap1 = log.create(&desc, &pm1).unwrap();
        prop_assert_eq!(snap1.head.as_str(), origin.as_str());
        prop_assert!(snap1.parents.is_empty());

        // Reading below the document's classification ceiling must fail.
        prop_assert!(log.descriptor(&doc_id, "public").is_err());
        prop_assert_eq!(log.descriptor(&doc_id, "internal").unwrap(), desc);

        let (pm2, _) = pm_doc_with_keys(coord2, "v2");
        let snap2 = log
            .checkpoint(&doc_id, &rev2, std::slice::from_ref(&origin), None, &pm2)
            .unwrap();
        prop_assert_eq!(snap2.head.as_str(), rev2.as_str());

        // Reopen with open_existing and verify latest & pinned snapshot match.
        drop(log);
        let reopened = DocumentLog::open_existing(&db_path).unwrap();
        let (latest_snap, latest_bytes) = reopened.latest(&doc_id, "sensitive").unwrap();
        prop_assert_eq!(latest_snap, snap2);
        prop_assert_eq!(latest_bytes, snapshot_bytes(&pm2).unwrap());

        let (pinned_snap, pinned_bytes) = reopened.snapshot(&doc_id, &origin, "internal").unwrap();
        prop_assert_eq!(pinned_snap, snap1);
        prop_assert_eq!(pinned_bytes, snapshot_bytes(&pm1).unwrap());
    }
}

#[test]
fn open_existing_rejects_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist.redb");
    assert!(DocumentLog::open_existing(&missing).is_err());
}
