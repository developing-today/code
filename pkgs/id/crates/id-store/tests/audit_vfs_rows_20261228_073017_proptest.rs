//! Property-based audit tests for `id_store::vfs_rows`.
//!
//! Strictly additive, file-disjoint integration suite produced during the
//! `id-store-audit-vfs-rows-20261228-073017-v1` audit pass.
//!
//! Refs: #18488, #14178, #10255, #18487, #4405

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::vfs_location::{self, SCHEMA_VERSION};
use id_store::location_index::{AccessClass, LocationState, decode_assertions};
use id_store::sidecar_snapshot::SnapshotId;
use id_store::vfs_rows::{
    BindingProblem, PresentationTable, ReadScope, VFS_METADATA_VIEW_KEY, VfsRow, core_record,
    in_prefix_range, prefix_successor, projection_digest,
};
use proptest::prelude::*;
use serde_json::Value as Json;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:audit-073017";
const SIGNER: &str = "audit-signer-073017";

fn cbor_text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn content_id_for(seed: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(PROFILE, seed)
        .map_err(|err| TestCaseError::fail(format!("ContentId::of_bytes failed: {err}")))
}

fn snapshot_id_for(seed: &[u8]) -> Result<SnapshotId, TestCaseError> {
    content_id_for(seed).map(SnapshotId::from_content_id)
}

fn arb_access_class() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn arb_location_state() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn assertion_cbor(
    content: &ContentId,
    locator: &str,
    access_class: AccessClass,
    observed_at: u64,
    occurrence_ref: Option<&str>,
    source_version_ref: Option<&str>,
) -> Value {
    let mut entries: Vec<(&str, Value)> = vec![
        ("access_class", cbor_text(access_class.token())),
        (
            "content_id",
            Value::Map(vec![
                (cbor_text("digest"), Value::Bytes(content.digest().to_vec())),
                (cbor_text("profile"), cbor_text(content.profile().token())),
            ]),
        ),
        ("locator", cbor_text(locator)),
        ("namespace", cbor_text(NAMESPACE)),
        ("observed_at", Value::UInt(observed_at)),
        ("signer", cbor_text(SIGNER)),
        ("tenant_scope", cbor_text(TENANT)),
    ];
    if let Some(occ) = occurrence_ref {
        entries.push(("occurrence_ref", cbor_text(occ)));
    }
    if let Some(src_ver) = source_version_ref {
        entries.push(("source_version_ref", cbor_text(src_ver)));
    }
    entries.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (cbor_text(k), v))
            .collect(),
    )
}

fn arb_vfs_row(idx: u16) -> impl Strategy<Value = VfsRow> {
    (
        prop_oneof![Just(NAMESPACE.to_owned()), Just("other-ns".to_owned())],
        prop_oneof![Just(TENANT.to_owned()), Just("tenant:other".to_owned())],
        prop::option::of("[a-z]{1,4}/[a-z]{1,6}\\.txt"),
        prop::option::of("[a-z]{1,6}\\.txt"),
        prop_oneof![Just("host-a".to_owned()), Just("host-b".to_owned())],
        prop::option::of("[a-z0-9_-]{1,8}"),
        any::<u64>(),
        arb_access_class(),
        arb_location_state(),
        any::<u64>(),
    )
        .prop_map(
            move |(
                namespace,
                tenant_scope,
                display_path,
                filename,
                host,
                produced_by,
                observed_at,
                access_class,
                state,
                asserted_generation,
            )| VfsRow {
                namespace,
                tenant_scope,
                content_id: format!("raw-blake3-256:{idx:064x}"),
                locator: format!("fs:host-a:/data/file-{idx}.txt"),
                locator_type: "fs".to_owned(),
                display_path,
                filename,
                host,
                produced_by,
                archive_member: None,
                observed_at,
                access_class,
                state,
                occurrence_ref: None,
                source_version_ref: None,
                signer: SIGNER.to_owned(),
                metadata_artifact_id: None,
                sidecar_ref: format!("raw-blake3-256:{:064x}", idx.saturating_add(1)),
                asserted_generation,
                tombstone_ref: None,
            },
        )
}

#[test]
fn prefix_successor_handles_empty_surrogate_boundary_and_max_scalar_exhaustion() {
    assert_eq!(prefix_successor(""), None);
    assert_eq!(prefix_successor("\u{10FFFF}"), None);
    assert_eq!(prefix_successor("\u{10FFFF}\u{10FFFF}\u{10FFFF}"), None);
    // Surrogate block U+D800..=U+DFFF must be skipped cleanly.
    assert_eq!(prefix_successor("\u{D7FF}"), Some("\u{E000}".to_owned()));
    assert_eq!(
        prefix_successor("dir/\u{D7FF}"),
        Some("dir/\u{E000}".to_owned())
    );
    // Trailing U+10FFFF drops and increments the preceding scalar.
    assert_eq!(prefix_successor("a\u{10FFFF}"), Some("b".to_owned()));
    assert_eq!(
        prefix_successor("x\u{D7FF}\u{10FFFF}"),
        Some("x\u{E000}".to_owned())
    );
}

#[test]
fn projection_digest_empty_is_deterministic_sha256_hex() {
    let summary = projection_digest(&[]);
    assert_eq!(summary.rows, 0);
    assert!(summary.digest.starts_with("sha256:"));
    assert_eq!(summary.digest.len(), "sha256:".len() + 64);
    assert!(
        summary.digest["sha256:".len()..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert_eq!(summary, projection_digest(&[]));
}

proptest! {
    #[test]
    fn core_record_preserves_schema_and_optional_field_presence(
        seed in prop::collection::vec(any::<u8>(), 1..=24),
        file_slug in "[a-z0-9_-]{1,12}",
        access_class in arb_access_class(),
        observed_at in 1u64..10_000_000u64,
        occ_ref in prop::option::of("[a-z0-9_-]{1,12}"),
        src_ver in prop::option::of("[a-z0-9._-]{1,12}"),
    ) {
        let cid = content_id_for(&seed)?;
        let locator = format!("laptop/node-a/vault/{file_slug}.md");
        let item = assertion_cbor(
            &cid,
            &locator,
            access_class,
            observed_at,
            occ_ref.as_deref(),
            src_ver.as_deref(),
        );
        let mut view = BTreeMap::new();
        view.insert("locations".to_owned(), Value::Array(vec![item]));
        let Ok(assertions) = decode_assertions(&view) else {
            return Err(TestCaseError::fail("decode_assertions failed for valid CBOR"));
        };
        prop_assert_eq!(assertions.len(), 1);

        let record = core_record(&assertions[0]);
        let Some(obj) = record.as_object() else {
            return Err(TestCaseError::fail("core_record must return a JSON object"));
        };
        prop_assert_eq!(obj.get("schema_version"), Some(&Json::from(SCHEMA_VERSION)));
        prop_assert_eq!(obj.get("extras"), Some(&Json::Object(serde_json::Map::new())));

        let Some(fields) = obj.get("fields").and_then(Json::as_object) else {
            return Err(TestCaseError::fail("core_record.fields must be an object"));
        };
        prop_assert_eq!(fields.get("namespace"), Some(&Json::from(NAMESPACE)));
        prop_assert_eq!(fields.get("tenant_scope"), Some(&Json::from(TENANT)));
        prop_assert_eq!(fields.get("observed_at"), Some(&Json::from(observed_at)));
        prop_assert_eq!(fields.get("access_class"), Some(&Json::from(access_class.token())));
        prop_assert_eq!(fields.get("signer"), Some(&Json::from(SIGNER)));
        prop_assert_eq!(fields.contains_key("occurrence_ref"), occ_ref.is_some());
        prop_assert_eq!(fields.contains_key("source_version_ref"), src_ver.is_some());
    }

    #[test]
    fn binding_problem_matrix_handles_valid_duplicate_mismatch_ambiguous_and_malformed(
        seed in prop::collection::vec(any::<u8>(), 1..=16),
        other_seed in prop::collection::vec(any::<u8>(), 1..=16),
        file_slug in "[a-z0-9_-]{1,10}",
        observed_at in 10u64..1_000_000u64,
    ) {
        prop_assume!(seed != other_seed);

        let cid = content_id_for(&seed)?;
        let other_cid = content_id_for(&other_seed)?;
        let snap_id = snapshot_id_for(b"snap-bind-matrix")?;
        let locator = format!("laptop/host-1/docs/{file_slug}.txt");

        let assertion_val = assertion_cbor(&cid, &locator, AccessClass::Public, observed_at, None, None);
        let mut base_view = BTreeMap::new();
        base_view.insert("locations".to_owned(), Value::Array(vec![assertion_val.clone()]));
        let Ok(assertions) = decode_assertions(&base_view) else {
            return Err(TestCaseError::fail("decode_assertions failed"));
        };
        let valid_record = core_record(&assertions[0]);
        let valid_canon_bytes = vfs_location::canonical_json(&valid_record).into_bytes();
        let expected_artifact_id = vfs_location::artifact_id(&valid_record);

        // 1. Single valid canonical H1 object attaches cleanly with zero reports.
        let mut ok_view = base_view.clone();
        ok_view.insert(
            VFS_METADATA_VIEW_KEY.to_owned(),
            Value::Array(vec![Value::Bytes(valid_canon_bytes.clone())]),
        );
        let mut table_ok = PresentationTable::new();
        let Ok(ok_reports) = table_ok.apply_view(snap_id, &ok_view) else {
            return Err(TestCaseError::fail("apply_view failed on valid metadata"));
        };
        prop_assert!(ok_reports.is_empty());
        prop_assert_eq!(table_ok.len(), 1);
        let attached_pres = table_ok.entries().next().map(|(_, p)| p);
        prop_assert_eq!(
            attached_pres.and_then(|p| p.metadata_artifact_id.as_deref()),
            Some(expected_artifact_id.as_str())
        );

        // 2. DuplicateObject: two canonical objects for the same assertion disqualify BOTH.
        let mut dup_view = base_view.clone();
        dup_view.insert(
            VFS_METADATA_VIEW_KEY.to_owned(),
            Value::Array(vec![
                Value::Bytes(valid_canon_bytes.clone()),
                Value::Bytes(valid_canon_bytes.clone()),
            ]),
        );
        let mut table_dup = PresentationTable::new();
        let Ok(dup_reports) = table_dup.apply_view(snap_id, &dup_view) else {
            return Err(TestCaseError::fail("apply_view failed on duplicate metadata"));
        };
        prop_assert_eq!(dup_reports.len(), 2);
        prop_assert!(
            dup_reports
                .iter()
                .all(|r| r.problem == BindingProblem::DuplicateObject)
        );
        let dup_pres = table_dup.entries().next().map(|(_, p)| p);
        prop_assert_eq!(dup_pres.and_then(|p| p.metadata_artifact_id.as_ref()), None);

        // 3. CoreMismatch (altered observed_at), NotCanonical (leading space), NotJson, NotBytes.
        let mut mismatch_rec = valid_record.clone();
        if let Some(fields) = mismatch_rec.get_mut("fields").and_then(Json::as_object_mut) {
            fields.insert("observed_at".to_owned(), Json::from(observed_at + 1));
        }
        let mismatch_bytes = vfs_location::canonical_json(&mismatch_rec).into_bytes();
        let mut non_canon_bytes = vec![b' '];
        non_canon_bytes.extend_from_slice(&valid_canon_bytes);

        let other_assertion_val =
            assertion_cbor(&other_cid, &locator, AccessClass::Public, observed_at, None, None);
        let mut other_view = BTreeMap::new();
        other_view.insert("locations".to_owned(), Value::Array(vec![other_assertion_val]));
        let Ok(other_assertions) = decode_assertions(&other_view) else {
            return Err(TestCaseError::fail("decode_assertions failed for other"));
        };
        let no_assertion_bytes =
            vfs_location::canonical_json(&core_record(&other_assertions[0])).into_bytes();

        let mut mixed_view = base_view;
        mixed_view.insert(
            VFS_METADATA_VIEW_KEY.to_owned(),
            Value::Array(vec![
                Value::UInt(1),
                Value::Bytes(b"not-json".to_vec()),
                Value::Bytes(non_canon_bytes),
                Value::Bytes(no_assertion_bytes),
                Value::Bytes(mismatch_bytes),
            ]),
        );
        let mut table_mixed = PresentationTable::new();
        let Ok(mixed_reports) = table_mixed.apply_view(snap_id, &mixed_view) else {
            return Err(TestCaseError::fail("apply_view failed on mixed bad metadata"));
        };
        let problems: Vec<BindingProblem> = mixed_reports.iter().map(|r| r.problem).collect();
        prop_assert_eq!(
            problems,
            vec![
                BindingProblem::NotBytes,
                BindingProblem::NotJson,
                BindingProblem::NotCanonical,
                BindingProblem::NoAssertion,
                BindingProblem::CoreMismatch,
            ]
        );

        // 4. Ambiguous: two assertions sharing identity in the same view.
        let mut ambig_view = BTreeMap::new();
        ambig_view.insert(
            "locations".to_owned(),
            Value::Array(vec![assertion_val.clone(), assertion_val]),
        );
        ambig_view.insert(
            VFS_METADATA_VIEW_KEY.to_owned(),
            Value::Array(vec![Value::Bytes(valid_canon_bytes)]),
        );
        let mut table_ambig = PresentationTable::new();
        let Ok(ambig_reports) = table_ambig.apply_view(snap_id, &ambig_view) else {
            return Err(TestCaseError::fail("apply_view failed on ambiguous view"));
        };
        prop_assert_eq!(ambig_reports.len(), 1);
        prop_assert_eq!(ambig_reports[0].problem, BindingProblem::Ambiguous);
    }

    #[test]
    fn prefix_successor_is_strict_exclusive_upper_bound(
        prefix in "[a-z/\u{D7FF}\u{E000}\u{10FFFF}]{1,8}",
    ) {
        prop_assert!(in_prefix_range(&prefix, &prefix));
        if let Some(upper) = prefix_successor(&prefix) {
            prop_assert!(prefix.as_str() < upper.as_str());
            prop_assert!(!in_prefix_range(&upper, &prefix));
            let extended = format!("{prefix}z");
            prop_assert!(in_prefix_range(&extended, &prefix));
        } else {
            prop_assert!(prefix.chars().all(|c| c == '\u{10FFFF}'), "expected the asserted condition to hold");
        }
    }

    #[test]
    fn read_scope_enforces_empty_visible_fail_closed_and_prefix_limit_monotonicity(
        r0 in arb_vfs_row(0),
        r1 in arb_vfs_row(1),
        r2 in arb_vfs_row(2),
        r3 in arb_vfs_row(3),
        r4 in arb_vfs_row(4),
        prefix in "[a-z]{0,2}",
        limit_a in 0usize..=5usize,
        limit_b in 0usize..=5usize,
    ) {
        let rows = vec![r0, r1, r2, r3, r4];
        let (lo, hi) = if limit_a <= limit_b {
            (limit_a, limit_b)
        } else {
            (limit_b, limit_a)
        };

        // Empty visible slice must fail closed for all lookup methods.
        let empty_scope = ReadScope {
            namespace: NAMESPACE,
            tenant_scope: TENANT,
            visible: &[],
        };
        prop_assert!(empty_scope.by_content(&rows, &rows[0].content_id).is_empty());
        prop_assert!(empty_scope.by_filename(&rows, "a.txt").is_empty());
        prop_assert!(empty_scope.by_host(&rows, "host-a").is_empty());
        prop_assert!(empty_scope.by_path_prefix(&rows, &prefix, 10).is_empty());

        // Non-empty visible scope: limit == 0 is always empty, and lo <= hi is a strict prefix slice.
        let visible = [AccessClass::Public, AccessClass::Scope];
        let scope = ReadScope {
            namespace: NAMESPACE,
            tenant_scope: TENANT,
            visible: &visible,
        };
        prop_assert!(scope.by_path_prefix(&rows, &prefix, 0).is_empty());

        let res_lo = scope.by_path_prefix(&rows, &prefix, lo);
        let res_hi = scope.by_path_prefix(&rows, &prefix, hi);
        prop_assert!(res_lo.len() <= lo);
        prop_assert!(res_hi.len() <= hi);
        prop_assert!(res_lo.len() <= res_hi.len());
        prop_assert_eq!(&res_hi[..res_lo.len()], &res_lo[..]);

        for row in &res_hi {
            prop_assert_eq!(row.namespace.as_str(), NAMESPACE);
            prop_assert_eq!(row.tenant_scope.as_str(), TENANT);
            prop_assert!(visible.contains(&row.access_class));
            prop_assert_ne!(row.state, LocationState::Deleted);
        }
    }

    #[test]
    fn vfs_row_to_json_has_exact_twenty_columns_and_sql_null_encoding(
        row in arb_vfs_row(7),
    ) {
        let json = row.to_json();
        let Some(obj) = json.as_object() else {
            return Err(TestCaseError::fail("VfsRow::to_json must return JSON object"));
        };
        prop_assert_eq!(obj.len(), 20);
        prop_assert_eq!(obj.get("display_path").map(Json::is_null), Some(row.display_path.is_none()));
        prop_assert_eq!(obj.get("filename").map(Json::is_null), Some(row.filename.is_none()));
        prop_assert_eq!(obj.get("produced_by").map(Json::is_null), Some(row.produced_by.is_none()));
        prop_assert_eq!(obj.get("archive_member").map(Json::is_null), Some(row.archive_member.is_none()));
        prop_assert_eq!(obj.get("occurrence_ref").map(Json::is_null), Some(row.occurrence_ref.is_none()));
        prop_assert_eq!(obj.get("source_version_ref").map(Json::is_null), Some(row.source_version_ref.is_none()));
        prop_assert_eq!(obj.get("metadata_artifact_id").map(Json::is_null), Some(row.metadata_artifact_id.is_none()));
        prop_assert_eq!(obj.get("tombstone_ref").map(Json::is_null), Some(row.tombstone_ref.is_none()));
        prop_assert_eq!(obj.get("access_class"), Some(&Json::from(row.access_class.token())));
        prop_assert_eq!(obj.get("state"), Some(&Json::from(row.state.token())));

        let digest = projection_digest(std::slice::from_ref(&row));
        prop_assert_eq!(digest.rows, 1);
        prop_assert!(digest.digest.starts_with("sha256:"));
        prop_assert_eq!(digest.digest.len(), "sha256:".len() + 64);
    }
}
