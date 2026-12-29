//! Property-based tests for `id_store::collab_graph::audit` (`Recording`,
//! `Operation`) and PM snapshot canonicalization (`snapshot_bytes`, `snapshot_id`).
//!
//! Covers fail-closed `Recording::decode` on arbitrary corrupt/truncated byte
//! buffers, `Operation` JSON round-trips with and without frames, and
//! deterministic `snapshot_bytes` / `snapshot_id` validation on valid vs.
//! non-`"doc"` JSON payloads.

use id_store::collab_graph::audit::{Operation, Recording};
use id_store::collab_graph::{snapshot_bytes, snapshot_id};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_recording_decode_rejects_arbitrary_corrupt_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        // Arbitrary random bytes must never panic and must fail closed.
        prop_assert!(Recording::decode(&bytes).is_err());
    }

    #[test]
    fn prop_operation_serde_json_roundtrip(
        header in prop::collection::vec(any::<u8>(), 0..=128),
        frame in prop::option::of(prop::collection::vec(any::<u8>(), 0..=128)),
    ) {
        let op = Operation {
            header: header.clone(),
            frame: frame.clone(),
        };
        let encoded = match serde_json::to_vec(&op) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("to_vec failed: {err}"))),
        };
        let decoded: Operation = match serde_json::from_slice(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("from_slice failed: {err}"))),
        };
        prop_assert_eq!(decoded.header, header);
        prop_assert_eq!(decoded.frame, frame);
    }

    #[test]
    fn prop_snapshot_bytes_and_id_determinism_and_non_doc_rejection(
        text in "[a-zA-Z0-9 _-]{0,64}",
        bad_type in "(paragraph|heading|text|node|block)",
    ) {
        let valid_pm = json!({
            "type": "doc",
            "content": [{ "type": "paragraph", "text": text }]
        });
        let b1 = match snapshot_bytes(&valid_pm) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot_bytes(1) failed: {err}"))),
        };
        let b2 = match snapshot_bytes(&valid_pm) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot_bytes(2) failed: {err}"))),
        };
        prop_assert_eq!(b1, b2);

        let id1 = match snapshot_id(&valid_pm) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot_id(1) failed: {err}"))),
        };
        let id2 = match snapshot_id(&valid_pm) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot_id(2) failed: {err}"))),
        };
        prop_assert_eq!(id1.as_str(), id2.as_str());
        prop_assert!(id1.starts_with("content/raw-blake3-256."));

        let invalid_pm = json!({ "type": bad_type });
        prop_assert!(snapshot_bytes(&invalid_pm).is_err());
        prop_assert!(snapshot_id(&invalid_pm).is_err());
    }
}
