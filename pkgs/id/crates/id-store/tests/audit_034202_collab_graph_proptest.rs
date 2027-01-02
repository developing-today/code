//! Property-based audit tests for `id_store::collab_graph`.
//!
//! Run tag: `034202` (model: `Gemini`, generic runtime name).
//! Validates `Descriptor::new` and `Descriptor::id` classification/owner/mode
//! invariants, `snapshot_bytes` / `snapshot_id` canonical key-sorting and
//! coordinate bounds, and `DocumentLog` create/checkpoint/snapshot/latest
//! persistence and classification-ceiling enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes, snapshot_id};
use proptest::prelude::*;
use serde_json::json;

const MAX_SAFE_INT: i64 = (1i64 << 53) - 1;

fn hex64(bytes: [u8; 32]) -> String {
    hex::encode(bytes)
}

fn graph_id(bytes: [u8; 32]) -> String {
    format!("content/raw-blake3-256.{}", hex::encode(bytes))
}

fn arb_mode() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("rich"), Just("markdown"), Just("plain"), Just("raw")]
}

fn arb_ns_class() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("public"), Just("internal"), Just("private")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_descriptor_id_is_deterministic_and_enforces_mode_schema_and_classification(
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        mode in arb_mode(),
        class in arb_ns_class(),
    ) {
        let origin = hex64(origin_bytes);
        let owner = graph_id(owner_bytes);
        let build = graph_id(build_bytes);

        let desc = Descriptor::new(&origin, "namespace", &owner, mode, &build, class).unwrap();
        let expected_schema = if mode == "raw" { "rawSchema" } else { "richSchema" };
        prop_assert_eq!(desc.editor.schema.as_str(), expected_schema);

        let id1 = desc.id().unwrap();
        let id2 = desc.id().unwrap();
        prop_assert_eq!(id1.as_str(), id2.as_str());
        prop_assert!(id1.starts_with("content/raw-blake3-256."));
        prop_assert_eq!(id1.len(), "content/raw-blake3-256.".len() + 64);

        // Namespace owner cannot hold `sensitive` classification (stamp > 2)
        prop_assert!(
            Descriptor::new(&origin, "namespace", &owner, mode, &build, "sensitive").is_err()
        );
        // Group owner can hold `sensitive` descriptor (though DocumentLog::create refuses it)
        prop_assert!(
            Descriptor::new(&origin, "group", &owner, mode, &build, "sensitive").is_ok()
        );
    }

    #[test]
    fn prop_snapshot_bytes_is_key_order_independent_and_enforces_safe_coords(
        text in "[a-zA-Z0-9 _.-]{0,40}",
        coord in -MAX_SAFE_INT..=MAX_SAFE_INT,
    ) {
        let pm_a = json!({
            "type": "doc",
            "content": [{"type": "paragraph", "text": text, "pos": coord}],
        });
        let pm_b = json!({
            "content": [{"pos": coord, "text": text, "type": "paragraph"}],
            "type": "doc",
        });

        let bytes_a = snapshot_bytes(&pm_a).unwrap();
        let bytes_b = snapshot_bytes(&pm_b).unwrap();
        prop_assert_eq!(bytes_a, bytes_b);
        prop_assert_eq!(snapshot_id(&pm_a).unwrap(), snapshot_id(&pm_b).unwrap());

        // Unsafe coordinate above (1<<53)-1 must be rejected
        let bad_coord = json!({
            "type": "doc",
            "pos": MAX_SAFE_INT + 1,
        });
        prop_assert!(snapshot_bytes(&bad_coord).is_err());

        // Non-doc root type must be rejected
        let non_doc = json!({"type": "paragraph"});
        prop_assert!(snapshot_bytes(&non_doc).is_err());
    }

    #[test]
    fn prop_document_log_create_checkpoint_and_ceiling_roundtrip(
        origin_bytes in any::<[u8; 32]>(),
        next_head_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        mode in arb_mode(),
        body1 in "[a-zA-Z0-9 ]{1,32}",
        body2 in "[a-zA-Z0-9 ]{1,32}",
    ) {
        prop_assume!(origin_bytes != next_head_bytes);
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("collab.redb");
        let log = DocumentLog::open(&db_path).unwrap();

        let origin = hex64(origin_bytes);
        let next_head = hex64(next_head_bytes);
        let owner = graph_id(owner_bytes);
        let build = graph_id(build_bytes);

        let desc = Descriptor::new(&origin, "namespace", &owner, mode, &build, "private").unwrap();
        let doc_id = desc.id().unwrap();
        let pm1 = json!({"type": "doc", "body": body1});
        let pm2 = json!({"type": "doc", "body": body2});

        let snap1 = log.create(&desc, &pm1).unwrap();
        prop_assert_eq!(snap1.head.as_str(), origin.as_str());
        prop_assert!(snap1.parents.is_empty());

        // Ceiling enforcement: private doc is denied under "internal" ceiling
        prop_assert!(log.descriptor(&doc_id, "internal").is_err());
        prop_assert_eq!(log.descriptor(&doc_id, "private").unwrap(), desc);

        // Checkpoint advances the single head
        let snap2 = log
            .checkpoint(&doc_id, &next_head, &[origin.clone()], None, &pm2)
            .unwrap();
        prop_assert_eq!(snap2.head.as_str(), next_head.as_str());
        prop_assert_eq!(&snap2.parents, &vec![origin.clone()]);

        let (latest_snap, latest_bytes) = log.latest(&doc_id, "private").unwrap();
        prop_assert_eq!(latest_snap, snap2);
        prop_assert_eq!(latest_bytes, snapshot_bytes(&pm2).unwrap());

        let (pinned_snap, pinned_bytes) = log.snapshot(&doc_id, &origin, "private").unwrap();
        prop_assert_eq!(pinned_snap, snap1);
        prop_assert_eq!(pinned_bytes, snapshot_bytes(&pm1).unwrap());
    }
}
