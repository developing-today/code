//! Property-based tests for `id_store::collab_graph`:
//! `Descriptor` validation & owner/classification matrix, `snapshot_bytes` /
//! `snapshot_id` key-order canonicalization & coordinate bounds, `DocumentLog`
//! create/checkpoint/fork/merge/reopen lifecycle, and classification ceiling
//! enforcement (Refs #32506, #32708).

use std::fmt;

use id_store::collab_graph::{Descriptor, DocumentLog, snapshot_bytes, snapshot_id};
use proptest::prelude::*;
use serde_json::{Map, Value, json};
use tempfile::tempdir;

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn hex64(seed_byte: u8) -> String {
    let pair = format!("{seed_byte:02x}");
    pair.repeat(32)
}

fn graph_id(seed_byte: u8) -> String {
    format!("content/raw-blake3-256.{}", hex64(seed_byte))
}

fn mode_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("rich"),
        Just("markdown"),
        Just("plain"),
        Just("raw"),
    ]
}

fn classification_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("public"),
        Just("internal"),
        Just("private"),
        Just("sensitive"),
    ]
}

fn class_rank(c: &str) -> usize {
    match c {
        "public" => 0,
        "internal" => 1,
        "private" => 2,
        "sensitive" => 3,
        _ => 99,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_descriptor_validation_and_owner_classification_matrix(
        origin_byte in 1u8..200u8,
        owner_byte in 1u8..200u8,
        build_byte in 1u8..200u8,
        is_group in any::<bool>(),
        mode in mode_strategy(),
        classification in classification_strategy(),
    ) {
        let origin = hex64(origin_byte);
        let owner_id = graph_id(owner_byte);
        let build = graph_id(build_byte);
        let owner_kind = if is_group { "group" } else { "namespace" };

        let res = Descriptor::new(&origin, owner_kind, &owner_id, mode, &build, classification);
        if !is_group && classification == "sensitive" {
            prop_assert!(res.is_err());
        } else {
            let desc = res.map_err(err_case)?;
            let expected_schema = if mode == "raw" { "rawSchema" } else { "richSchema" };
            prop_assert_eq!(desc.editor.schema.as_str(), expected_schema);
            let doc_id = desc.id().map_err(err_case)?;
            prop_assert!(doc_id.starts_with("content/raw-blake3-256."));
            prop_assert_eq!(doc_id.len(), "content/raw-blake3-256.".len() + 64);

            // DocumentLog::create refuses group docs with private/sensitive classification.
            let dir = tempdir().map_err(err_case)?;
            let log = DocumentLog::open(dir.path().join("collab.redb")).map_err(err_case)?;
            let pm = json!({"type": "doc", "content": []});
            let created = log.create(&desc, &pm);
            if is_group && class_rank(classification) >= 2 {
                prop_assert!(created.is_err());
            } else {
                prop_assert!(created.is_ok());
            }
        }
    }

    #[test]
    fn prop_snapshot_bytes_canonical_key_order_and_coordinate_bounds(
        text_a in "[a-zA-Z0-9 ]{0,24}",
        text_b in "[a-zA-Z0-9 ]{0,24}",
        safe_coord in -1_000_000i64..=1_000_000i64,
        overflow_delta in 1i64..=10_000i64,
    ) {
        let mut map1 = Map::new();
        map1.insert("type".to_owned(), Value::String("doc".to_owned()));
        map1.insert("alpha".to_owned(), Value::String(text_a.clone()));
        map1.insert("zeta".to_owned(), Value::String(text_b.clone()));
        map1.insert("pos".to_owned(), Value::from(safe_coord));

        let mut map2 = Map::new();
        map2.insert("pos".to_owned(), Value::from(safe_coord));
        map2.insert("zeta".to_owned(), Value::String(text_b));
        map2.insert("alpha".to_owned(), Value::String(text_a));
        map2.insert("type".to_owned(), Value::String("doc".to_owned()));

        let v1 = Value::Object(map1);
        let v2 = Value::Object(map2);
        prop_assert_eq!(snapshot_bytes(&v1).map_err(err_case)?, snapshot_bytes(&v2).map_err(err_case)?);
        prop_assert_eq!(snapshot_id(&v1).map_err(err_case)?, snapshot_id(&v2).map_err(err_case)?);

        // Non-doc root rejected.
        prop_assert!(snapshot_bytes(&json!({"type": "paragraph"})).is_err(), "assertion failed");
        // Invalid field name rejected (leading digit / hyphen).
        prop_assert!(snapshot_bytes(&json!({"type": "doc", "bad-key": 1})).is_err(), "assertion failed");
        prop_assert!(snapshot_bytes(&json!({"type": "doc", "1bad": 1})).is_err(), "assertion failed");
        // Coordinates beyond MAX_INDEX ((1 << 53) - 1) and floats rejected.
        let max_index: i64 = (1i64 << 53) - 1;
        let too_large = max_index.saturating_add(overflow_delta);
        prop_assert!(snapshot_bytes(&json!({"type": "doc", "pos": too_large})).is_err(), "assertion failed");
        prop_assert!(snapshot_bytes(&json!({"type": "doc", "pos": 1.5})).is_err(), "assertion failed");
    }

    #[test]
    fn prop_document_log_fork_merge_and_reopen_persistence(
        body_init in "[a-z]{1,12}",
        body_left in "[a-z]{1,12}",
        body_right in "[a-z]{1,12}",
        body_merge in "[a-z]{1,12}",
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db_path = dir.path().join("graph.redb");

        let origin = hex64(0x10);
        let head_left = hex64(0x21);
        let head_right = hex64(0x22);
        let head_merge = hex64(0x33);

        let desc = Descriptor::new(
            &origin,
            "namespace",
            &graph_id(0xA1),
            "rich",
            &graph_id(0xB2),
            "private",
        )
        .map_err(err_case)?;
        let doc_id = desc.id().map_err(err_case)?;

        let pm_init = json!({"type": "doc", "body": body_init});
        let pm_left = json!({"type": "doc", "body": body_left});
        let pm_right = json!({"type": "doc", "body": body_right});
        let pm_merge = json!({"type": "doc", "body": body_merge});

        {
            let log = DocumentLog::open(&db_path).map_err(err_case)?;
            let snap0 = log.create(&desc, &pm_init).map_err(err_case)?;
            prop_assert_eq!(snap0.head.as_str(), origin.as_str());

            // Fork into two concurrent heads from origin.
            let _ = log
                .checkpoint(&doc_id, &head_left, std::slice::from_ref(&origin), None, &pm_left)
                .map_err(err_case)?;
            let _ = log
                .checkpoint(&doc_id, &head_right, std::slice::from_ref(&origin), None, &pm_right)
                .map_err(err_case)?;

            // latest() must fail when 2 heads exist, while pinned snapshot() reads each branch.
            prop_assert!(log.latest(&doc_id, "private").is_err());
            let (_, left_bytes) = log.snapshot(&doc_id, &head_left, "private").map_err(err_case)?;
            let (_, right_bytes) = log.snapshot(&doc_id, &head_right, "private").map_err(err_case)?;
            prop_assert_eq!(left_bytes, snapshot_bytes(&pm_left).map_err(err_case)?);
            prop_assert_eq!(right_bytes, snapshot_bytes(&pm_right).map_err(err_case)?);

            // Explicit multi-parent merge restores unambiguous latest().
            let _ = log
                .checkpoint(
                    &doc_id,
                    &head_merge,
                    &[head_left.clone(), head_right.clone()],
                    None,
                    &pm_merge,
                )
                .map_err(err_case)?;
        }

        let reopened = DocumentLog::open_existing(&db_path).map_err(err_case)?;
        let (latest_snap, latest_bytes) = reopened.latest(&doc_id, "private").map_err(err_case)?;
        prop_assert_eq!(latest_snap.head, head_merge);
        prop_assert_eq!(latest_bytes, snapshot_bytes(&pm_merge).map_err(err_case)?);
    }

    #[test]
    fn prop_classification_ceiling_and_idempotent_retry(
        doc_class in prop_oneof![Just("public"), Just("internal"), Just("private")],
        ceiling in classification_strategy(),
        text_a in "[a-z]{1,10}",
        text_b in "[a-z]{1,10}",
    ) {
        prop_assume!(text_a != text_b);
        let dir = tempdir().map_err(err_case)?;
        let log = DocumentLog::open(dir.path().join("ceil.redb")).map_err(err_case)?;

        let origin = hex64(0x41);
        let head1 = hex64(0x42);
        let desc = Descriptor::new(
            &origin,
            "namespace",
            &graph_id(0xC1),
            "markdown",
            &graph_id(0xD2),
            doc_class,
        )
        .map_err(err_case)?;
        let doc_id = desc.id().map_err(err_case)?;
        let pm_a = json!({"type": "doc", "text": text_a});
        let pm_b = json!({"type": "doc", "text": text_b});

        log.create(&desc, &pm_a).map_err(err_case)?;
        // Idempotent retry with identical content succeeds.
        let s1 = log
            .checkpoint(&doc_id, &head1, std::slice::from_ref(&origin), None, &pm_a)
            .map_err(err_case)?;
        let s1_retry = log
            .checkpoint(&doc_id, &head1, std::slice::from_ref(&origin), None, &pm_a)
            .map_err(err_case)?;
        prop_assert_eq!(s1, s1_retry);

        // Reusing same head with different content fails.
        prop_assert!(
            log.checkpoint(&doc_id, &head1, std::slice::from_ref(&origin), None, &pm_b)
                .is_err()
        );

        let allowed = class_rank(doc_class) <= class_rank(ceiling);
        prop_assert_eq!(log.descriptor(&doc_id, ceiling).is_ok(), allowed);
        prop_assert_eq!(log.snapshot(&doc_id, &head1, ceiling).is_ok(), allowed);
        prop_assert_eq!(log.latest(&doc_id, ceiling).is_ok(), allowed);
    }
}
