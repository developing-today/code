//! Pass-4 property-based tests for `collab_graph` descriptor validation,
//! canonical ProseMirror snapshot hashing, classification ceilings, and
//! `DocumentLog` fork/join durability invariants (Refs #32506).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes, snapshot_id};
use proptest::prelude::*;
use serde_json::{Map, Value, json};
use tempfile::tempdir;

fn hex64_strategy() -> BoxedStrategy<String> {
    proptest::collection::vec(0u8..=255u8, 32)
        .prop_map(|bytes| {
            let mut out = String::with_capacity(64);
            for byte in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "{byte:02x}");
            }
            out
        })
        .boxed()
}

fn graph_id_strategy() -> BoxedStrategy<String> {
    hex64_strategy()
        .prop_map(|hex| format!("content/raw-blake3-256.{hex}"))
        .boxed()
}

fn mode_strategy() -> BoxedStrategy<&'static str> {
    prop_oneof![Just("rich"), Just("markdown"), Just("plain"), Just("raw")].boxed()
}

fn classification_strategy() -> BoxedStrategy<&'static str> {
    prop_oneof![
        Just("public"),
        Just("internal"),
        Just("private"),
        Just("sensitive"),
    ]
    .boxed()
}

fn field_name_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z][a-zA-Z0-9_]{0,12}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("field_a".to_owned()).boxed())
}

fn pm_doc_with_fields(entries: &[(String, i64)], text: &str) -> Value {
    let mut attrs = Map::new();
    for (k, v) in entries {
        attrs.insert(k.clone(), Value::from(*v));
    }
    json!({
        "type": "doc",
        "attrs": Value::Object(attrs),
        "content": [
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": text
                    }
                ]
            }
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Descriptor::new` must map `"raw"` to `"rawSchema"` and all other modes
    /// to `"richSchema"`, produce deterministic `content/raw-blake3-256.<64hex>`
    /// IDs, enforce namespace classification <= `private`, and fail closed on
    /// malformed inputs or post-construction schema tampering.
    #[test]
    fn prop_descriptor_validation_and_id_determinism(
        origin in hex64_strategy(),
        owner_id in graph_id_strategy(),
        build in graph_id_strategy(),
        mode in mode_strategy(),
        classification in classification_strategy(),
        is_namespace in any::<bool>(),
    ) {
        let owner_kind = if is_namespace { "namespace" } else { "group" };
        let res = Descriptor::new(&origin, owner_kind, &owner_id, mode, &build, classification);

        if is_namespace && classification == "sensitive" {
            prop_assert!(res.is_err(), "namespace owner must reject sensitive classification");
        } else {
            let mut desc = res.expect("valid descriptor must construct");
            let expected_editor_schema = if mode == "raw" {
                "rawSchema"
            } else {
                "richSchema"
            };
            prop_assert_eq!(desc.editor.schema.as_str(), expected_editor_schema);
            let id_first = desc.id().expect("descriptor id must succeed");
            let id_second = desc.id().expect("descriptor id must be deterministic");
            prop_assert_eq!(&id_first, &id_second);
            let hex_part = id_first
                .strip_prefix("content/raw-blake3-256.")
                .expect("descriptor id must carry graph prefix");
            prop_assert_eq!(hex_part.len(), 64);
            prop_assert!(
                hex_part
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );

            // Tampering with editor.schema after construction must fail closed.
            desc.editor.schema = if mode == "raw" {
                "richSchema".to_owned()
            } else {
                "rawSchema".to_owned()
            };
            prop_assert!(desc.id().is_err(), "mismatched editor.schema must fail closed");
        }

        // Invalid mode, classification, and origin must always fail closed.
        prop_assert!(
            Descriptor::new(&origin, "group", &owner_id, "unsupported", &build, "public").is_err()
        );
        prop_assert!(
            Descriptor::new(&origin, "group", &owner_id, mode, &build, "top-secret").is_err()
        );
        prop_assert!(
            Descriptor::new("not-a-64-hex-origin", "group", &owner_id, mode, &build, "public")
                .is_err()
        );
    }

    /// `snapshot_bytes` and `snapshot_id` must be invariant to JSON object key
    /// insertion order and must reject non-doc values, invalid field names, and
    /// coordinates outside the safe 53-bit integer range.
    #[test]
    fn prop_snapshot_bytes_canonical_key_order_and_validation(
        entries in proptest::collection::vec((field_name_strategy(), -10_000i64..=10_000i64), 0..=8),
        text in "[a-zA-Z0-9 _.-]{0,40}",
    ) {
        let mut reversed = entries.clone();
        reversed.reverse();

        // Keep unique keys with identical final values by deduplicating after sorting.
        let mut dedup_forward: Vec<(String, i64)> = Vec::new();
        for (k, v) in &entries {
            if !dedup_forward.iter().any(|(existing, _)| existing == k) {
                dedup_forward.push((k.clone(), *v));
            }
        }
        let mut dedup_reversed = dedup_forward.clone();
        dedup_reversed.reverse();

        let doc_a = pm_doc_with_fields(&dedup_forward, &text);
        let doc_b = pm_doc_with_fields(&dedup_reversed, &text);

        let bytes_a = snapshot_bytes(&doc_a).expect("valid PM doc must serialize");
        let bytes_b = snapshot_bytes(&doc_b).expect("reordered PM doc must serialize");
        prop_assert_eq!(&bytes_a, &bytes_b);
        prop_assert_eq!(
            snapshot_id(&doc_a).expect("id a"),
            snapshot_id(&doc_b).expect("id b")
        );

        // Non-doc root must fail closed.
        let non_doc = json!({"type": "paragraph", "text": text});
        prop_assert!(snapshot_bytes(&non_doc).is_err());

        // Invalid field name (leading digit / hyphen) must fail closed.
        let bad_field = json!({"type": "doc", "1bad-key": 1});
        prop_assert!(snapshot_bytes(&bad_field).is_err());

        // Coordinate exceeding (1 << 53) - 1 must fail closed.
        let unsafe_coord = json!({"type": "doc", "coord": 9_007_199_254_740_992_i64});
        prop_assert!(snapshot_bytes(&unsafe_coord).is_err());
    }

    /// `DocumentLog` must enforce group encryption rules on `create`, enforce
    /// classification ceilings on `descriptor`/`snapshot`/`latest`, reject
    /// ambiguous `latest` on forked heads while keeping pinned `snapshot`
    /// readable, restore unambiguous `latest` after a multi-parent join
    /// checkpoint, and reopen cleanly via `open_existing`.
    #[test]
    fn prop_document_log_create_checkpoint_fork_join_and_ceiling(
        origin in hex64_strategy(),
        head_a in hex64_strategy(),
        head_b in hex64_strategy(),
        head_join in hex64_strategy(),
        owner_id in graph_id_strategy(),
        build in graph_id_strategy(),
        mode in mode_strategy(),
        body_v0 in "[a-z0-9 ]{1,24}",
        body_v1 in "[a-z0-9 ]{1,24}",
        body_v2 in "[a-z0-9 ]{1,24}",
        body_join in "[a-z0-9 ]{1,24}",
    ) {
        prop_assume!(
            origin != head_a
                && origin != head_b
                && origin != head_join
                && head_a != head_b
                && head_a != head_join
                && head_b != head_join
        );

        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("collab.redb");
        let log = DocumentLog::open(&db_path).expect("open DocumentLog");

        // Group document with `private` classification must be refused by `create`.
        let group_private = Descriptor::new(&origin, "group", &owner_id, mode, &build, "private")
            .expect("group private descriptor constructs");
        let pm0 = pm_doc_with_fields(&[], &body_v0);
        prop_assert!(log.create(&group_private, &pm0).is_err());

        // Namespace document with `internal` classification succeeds.
        let desc = Descriptor::new(&origin, "namespace", &owner_id, mode, &build, "internal")
            .expect("namespace internal descriptor");
        let doc_id = desc.id().expect("doc id");
        let snap0 = log.create(&desc, &pm0).expect("create initial snapshot");
        prop_assert_eq!(snap0.doc.as_str(), doc_id.as_str());
        prop_assert_eq!(snap0.head.as_str(), origin.as_str());
        prop_assert!(snap0.parents.is_empty());

        // Lower ceiling (`public` < `internal`) must fail closed across reads.
        prop_assert!(log.descriptor(&doc_id, "public").is_err());
        prop_assert!(log.latest(&doc_id, "public").is_err());
        prop_assert!(log.snapshot(&doc_id, &origin, "public").is_err());

        // Equal/higher ceiling succeeds and returns exact canonical bytes.
        let (latest0, bytes0) = log.latest(&doc_id, "internal").expect("latest at internal");
        prop_assert_eq!(latest0, snap0);
        prop_assert_eq!(bytes0, snapshot_bytes(&pm0).expect("canonical pm0"));

        // Fork two distinct heads from `origin`.
        let pm1 = pm_doc_with_fields(&[], &body_v1);
        let pm2 = pm_doc_with_fields(&[], &body_v2);
        let snap_a = log
            .checkpoint(&doc_id, &head_a, std::slice::from_ref(&origin), None, &pm1)
            .expect("checkpoint branch A");
        let snap_b = log
            .checkpoint(&doc_id, &head_b, std::slice::from_ref(&origin), None, &pm2)
            .expect("checkpoint branch B");

        // With 2 heads, `latest` must fail closed, while pinned `snapshot` works for both.
        prop_assert!(log.latest(&doc_id, "private").is_err());
        let (read_a, bytes_a) = log.snapshot(&doc_id, &head_a, "private").expect("pinned A");
        let (read_b, bytes_b) = log.snapshot(&doc_id, &head_b, "private").expect("pinned B");
        prop_assert_eq!(read_a, snap_a);
        prop_assert_eq!(read_b, snap_b);
        prop_assert_eq!(bytes_a, snapshot_bytes(&pm1).expect("canonical pm1"));
        prop_assert_eq!(bytes_b, snapshot_bytes(&pm2).expect("canonical pm2"));

        // Multi-parent join checkpoint restores a single unambiguous head.
        let pm_join = pm_doc_with_fields(&[], &body_join);
        let join_parents = vec![head_a, head_b];
        let snap_join = log
            .checkpoint(&doc_id, &head_join, &join_parents, None, &pm_join)
            .expect("join checkpoint");
        let (latest_joined, bytes_joined) =
            log.latest(&doc_id, "sensitive").expect("latest after join");
        prop_assert_eq!(&latest_joined, &snap_join);
        prop_assert_eq!(&bytes_joined, &snapshot_bytes(&pm_join).expect("canonical join"));

        drop(log);
        let reopened = DocumentLog::open_existing(&db_path).expect("open_existing");
        let (reopened_snap, reopened_bytes) = reopened
            .latest(&doc_id, "internal")
            .expect("latest after reopen");
        prop_assert_eq!(reopened_snap, latest_joined);
        prop_assert_eq!(reopened_bytes, bytes_joined);
    }
}
