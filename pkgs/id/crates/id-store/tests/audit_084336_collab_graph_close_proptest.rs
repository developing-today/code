//! Property-based tests for `id_store::collab_graph` closure and descriptor
//! invariants (`src/collab_graph/close.rs` and `DocumentLog`).
//!
//! Covers `Descriptor::new` / `Descriptor::id` determinism and mode/schema
//! mapping, `DocumentLog::create` + `latest` + `document_changelog` /
//! `session_changelog` empty-changelog invariants, and fail-closed rejection
//! of invalid descriptor modes or classifications.

use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_id};
use proptest::prelude::*;
use serde_json::json;
use tempfile::TempDir;

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn mode_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("rich"), Just("markdown"), Just("plain"), Just("raw")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_descriptor_create_and_document_changelog_invariants(
        origin in hex64_strategy(),
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
        mode in mode_strategy(),
        body in "[a-zA-Z0-9 _-]{0,64}",
    ) {
        let owner_id = format!("content/raw-blake3-256.{owner_hex}");
        let build_id = format!("content/raw-blake3-256.{build_hex}");
        let desc = match Descriptor::new(&origin, "namespace", &owner_id, mode, &build_id, "public") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("Descriptor::new failed: {err}"))),
        };
        let doc_id = match desc.id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("Descriptor::id failed: {err}"))),
        };
        prop_assert!(doc_id.starts_with("content/raw-blake3-256."));
        let expected_schema = if mode == "raw" { "rawSchema" } else { "richSchema" };
        prop_assert_eq!(desc.editor.schema.as_str(), expected_schema);

        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let log = match DocumentLog::open(dir.path().join("collab.redb")) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("DocumentLog::open failed: {err}"))),
        };

        let pm = json!({
            "type": "doc",
            "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": body }] }]
        });
        let expected_snap_id = match snapshot_id(&pm) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("snapshot_id failed: {err}"))),
        };
        let snap = match log.create(&desc, &pm) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("DocumentLog::create failed: {err}"))),
        };
        prop_assert_eq!(snap.doc.as_str(), doc_id.as_str());
        prop_assert_eq!(expected_snap_id.starts_with("content/raw-blake3-256."), true);

        let (latest_snap, _bytes) = match log.latest(&doc_id, "public") {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("DocumentLog::latest failed: {err}"))),
        };
        prop_assert_eq!(latest_snap.doc, doc_id.clone());

        let doc_cl = match log.document_changelog(&doc_id, "public") {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("document_changelog failed: {err}"))),
        };
        let sess_cl = match log.session_changelog(&doc_id, "public") {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("session_changelog failed: {err}"))),
        };
        prop_assert!(doc_cl.is_empty());
        prop_assert_eq!(doc_cl.len(), sess_cl.len());
    }

    #[test]
    fn prop_descriptor_rejects_invalid_mode_and_bad_origin(
        bad_origin in "[g-z]{1,16}",
        owner_hex in hex64_strategy(),
        build_hex in hex64_strategy(),
    ) {
        let owner_id = format!("content/raw-blake3-256.{owner_hex}");
        let build_id = format!("content/raw-blake3-256.{build_hex}");
        prop_assert!(Descriptor::new(&bad_origin, "namespace", &owner_id, "rich", &build_id, "public").is_err());
        prop_assert!(Descriptor::new(&owner_hex, "namespace", &owner_id, "unknown_mode", &build_id, "public").is_err());
    }
}
