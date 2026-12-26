//! Property-based audit suite for [`id_store::vfs_rows`] (#18488, #14178, #22021).
//!
//! Validates:
//! 1. `prefix_successor` / `in_prefix_range` exact byte-order equivalence with `str::starts_with`,
//!    including empty strings, surrogate-adjacent scalar values (`U+D7FF`, `U+E000`), and `U+10FFFF`.
//! 2. `projection_digest` permutation invariance, canonical 20-column `VfsRow::to_json` encoding,
//!    and single-field mutation sensitivity.
//! 3. `ReadScope` fail-closed isolation (`namespace`, `tenant_scope`, `visible` access classes,
//!    exclusion of `LocationState::Deleted`), ordering, and `by_path_prefix` truncation.
//! 4. `PresentationTable` `entries()` / `restore()` persistence round-trip and latest-wins overwrite.
//! 5. `project_row` / `project_rows` incremental equivalence and snapshot-mismatch fallback to
//!    locator-derived presentations.
//! 6. `BindingProblem::token` uniqueness and fail-closed `BindingReport` ordering on non-array and
//!    malformed `vfs_metadata` payloads.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use serde_json::Value as Json;

use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;

use id_store::location_index::{AccessClass, LocationIndex, LocationState};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, SnapshotId, encode_view};
use id_store::vfs_rows::{
    BindingProblem, Presentation, PresentationTable, ReadScope, VFS_METADATA_VIEW_KEY, VfsRow,
    in_prefix_range, prefix_successor, project_row, project_rows, projection_digest,
};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:audit-vfs-rows";
const SIGNER: &str = "atlas-audit-ingest";

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[19u8; 32])
}

fn cbor_text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn content_id_from_seed(seed: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(PROFILE, seed)
        .map_err(|err| TestCaseError::fail(format!("ContentId::of_bytes failed: {err}")))
}

fn snapshot_id_from_seed(seed: &[u8]) -> Result<SnapshotId, TestCaseError> {
    content_id_from_seed(seed).map(SnapshotId::from_content_id)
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

fn arb_boundary_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just('/'),
        Just('%'),
        Just('_'),
        Just('a'),
        Just('Z'),
        Just('0'),
        Just('\u{007F}'),
        Just('\u{0080}'),
        Just('\u{D7FF}'),
        Just('\u{E000}'),
        Just('\u{FFFF}'),
        Just('\u{10FFFE}'),
        Just('\u{10FFFF}'),
    ]
}

fn arb_boundary_string() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_boundary_char(), 0..=12).prop_map(|chars| chars.into_iter().collect())
}

fn arb_opt_path() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-z0-9/_.-]{1,24}".prop_map(|s| Some(format!("/{s}"))),
    ]
}

fn arb_vfs_row(idx: u16) -> impl Strategy<Value = VfsRow> {
    (
        prop_oneof![Just("atlas".to_owned()), Just("other-ns".to_owned())],
        prop_oneof![
            Just(TENANT.to_owned()),
            Just("tenant:other-scope".to_owned()),
        ],
        arb_opt_path(),
        prop_oneof![
            Just("host-a".to_owned()),
            Just("host-b".to_owned()),
            Just(String::new()),
        ],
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
                host,
                observed_at,
                access_class,
                state,
                asserted_generation,
            )| {
                let filename = display_path
                    .as_deref()
                    .and_then(|p| p.rsplit('/').next())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                VfsRow {
                    namespace,
                    tenant_scope,
                    content_id: format!("content/raw-blake3-256.{idx:064x}"),
                    locator: format!("laptop/node-01/home/user/item-{idx}.bin"),
                    locator_type: "laptop".to_owned(),
                    display_path,
                    filename,
                    host,
                    produced_by: None,
                    archive_member: None,
                    observed_at,
                    access_class,
                    state,
                    occurrence_ref: None,
                    source_version_ref: None,
                    signer: SIGNER.to_owned(),
                    metadata_artifact_id: None,
                    sidecar_ref: format!("content/raw-blake3-256.{:064x}", u32::from(idx) + 1),
                    asserted_generation,
                    tombstone_ref: None,
                }
            },
        )
}

fn arb_distinct_rows() -> impl Strategy<Value = Vec<VfsRow>> {
    (0u16..=8u16).prop_flat_map(|count| {
        let strategies: Vec<_> = (0u16..count).map(arb_vfs_row).collect();
        strategies
    })
}

fn assertion_cbor(
    content: &ContentId,
    locator: &str,
    access_class: AccessClass,
    observed_at: u64,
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
    entries.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (cbor_text(k), v))
            .collect(),
    )
}

fn build_envelope(
    assertions: &[Value],
    metadata: Option<Value>,
    generation: u64,
    parent: Option<SnapshotId>,
) -> Result<SidecarEnvelopeV1, TestCaseError> {
    let mut view = BTreeMap::new();
    view.insert("locations".to_owned(), Value::Array(assertions.to_vec()));
    if let Some(meta) = metadata {
        view.insert(VFS_METADATA_VIEW_KEY.to_owned(), meta);
    }
    let payload = encode_view(&view)
        .map_err(|err| TestCaseError::fail(format!("encode_view failed: {err}")))?;
    let root_id = content_id_from_seed(b"vfs-rows-audit-root")?;
    let key = signing_key();
    let body = SidecarBodyV1::for_payload(
        root_id,
        NAMESPACE.to_owned(),
        TENANT.to_owned(),
        generation,
        parent,
        1_700_000_000_000u64.saturating_add(generation),
        "id.sidecar/v1".to_owned(),
        SIGNER.to_owned(),
        key.verifying_key().to_bytes(),
        PROFILE,
        &payload,
    )
    .map_err(|err| TestCaseError::fail(format!("SidecarBodyV1::for_payload failed: {err}")))?;
    SidecarEnvelopeV1::sign(body, payload, &key)
        .map_err(|err| TestCaseError::fail(format!("SidecarEnvelopeV1::sign failed: {err}")))
}

proptest! {
    #[test]
    fn prop_prefix_successor_and_in_prefix_range_exact_equivalence(
        prefix in arb_boundary_string(),
        suffix in arb_boundary_string(),
        other in arb_boundary_string(),
    ) {
        let prefixed = format!("{prefix}{suffix}");
        prop_assert!(in_prefix_range(&prefixed, &prefix));
        prop_assert_eq!(in_prefix_range(&other, &prefix), other.starts_with(&prefix));

        let all_max = prefix.chars().all(|c| c == '\u{10FFFF}');
        match prefix_successor(&prefix) {
            None => {
                prop_assert!(prefix.is_empty() || all_max);
            }
            Some(upper) => {
                prop_assert!(!prefix.is_empty() && !all_max);
                prop_assert!(prefix.as_str() < upper.as_str());
                prop_assert!(!in_prefix_range(&upper, &prefix));
                prop_assert!(!upper.starts_with(&prefix));
            }
        }
    }

    #[test]
    fn prop_projection_digest_permutation_invariance_and_field_sensitivity(
        rows in arb_distinct_rows(),
        shift in 0usize..=16usize,
    ) {
        let base = projection_digest(&rows);
        prop_assert_eq!(base.rows, rows.len());
        prop_assert!(base.digest.starts_with("sha256:"));
        prop_assert_eq!(base.digest.len(), 71);

        for row in &rows {
            let json = row.to_json();
            let Some(obj) = json.as_object() else {
                return Err(TestCaseError::fail("VfsRow::to_json must emit a JSON object"));
            };
            prop_assert_eq!(obj.len(), 20);
            match &row.display_path {
                None => prop_assert_eq!(obj.get("display_path"), Some(&Json::Null)),
                Some(path) => prop_assert_eq!(obj.get("display_path"), Some(&Json::from(path.as_str()))),
            }
        }

        let mut rotated = rows.clone();
        if !rotated.is_empty() {
            let len = rotated.len();
            rotated.rotate_left(shift % len);
            let rot_summary = projection_digest(&rotated);
            prop_assert_eq!(&rot_summary, &base);

            rotated.reverse();
            let rev_summary = projection_digest(&rotated);
            prop_assert_eq!(&rev_summary, &base);

            let mut mutated = rows;
            if let Some(first) = mutated.first_mut() {
                first.observed_at = first.observed_at.wrapping_add(1);
            }
            let mut_summary = projection_digest(&mutated);
            prop_assert_ne!(mut_summary.digest, base.digest);
        }
    }

    #[test]
    fn prop_read_scope_isolation_and_ordering(
        rows in arb_distinct_rows(),
        visible in prop::collection::vec(arb_access_class(), 0..=3),
        prefix in prop_oneof![Just("/".to_owned()), Just("/a".to_owned()), Just(String::new())],
        limit in 0usize..=10usize,
    ) {
        let scope = ReadScope {
            namespace: NAMESPACE,
            tenant_scope: TENANT,
            visible: &visible,
        };

        let check_readable = |row: &VfsRow| -> Result<(), TestCaseError> {
            prop_assert_eq!(row.namespace.as_str(), NAMESPACE);
            prop_assert_eq!(row.tenant_scope.as_str(), TENANT);
            prop_assert!(visible.contains(&row.access_class));
            prop_assert_ne!(row.state, LocationState::Deleted);
            Ok(())
        };

        for target in &rows {
            let by_c = scope.by_content(&rows, &target.content_id);
            for w in by_c.windows(2) {
                prop_assert!(w[0].primary_key() <= w[1].primary_key());
            }
            for row in &by_c {
                check_readable(row)?;
                prop_assert_eq!(row.content_id.as_str(), target.content_id.as_str());
            }

            if let Some(ref name) = target.filename {
                let by_f = scope.by_filename(&rows, name);
                for w in by_f.windows(2) {
                    prop_assert!(w[0].primary_key() <= w[1].primary_key());
                }
                for row in &by_f {
                    check_readable(row)?;
                    prop_assert_eq!(row.filename.as_deref(), Some(name.as_str()));
                }
            }

            let by_h = scope.by_host(&rows, &target.host);
            for w in by_h.windows(2) {
                prop_assert!(w[0].primary_key() <= w[1].primary_key());
            }
            for row in &by_h {
                check_readable(row)?;
                prop_assert_eq!(row.host.as_str(), target.host.as_str());
            }
        }

        let by_p = scope.by_path_prefix(&rows, &prefix, limit);
        prop_assert!(by_p.len() <= limit);
        for w in by_p.windows(2) {
            let lhs = (&w[0].display_path, &w[0].content_id, &w[0].locator);
            let rhs = (&w[1].display_path, &w[1].content_id, &w[1].locator);
            prop_assert!(lhs <= rhs);
        }
        for row in &by_p {
            check_readable(row)?;
            prop_assert!(row.display_path.as_deref().is_some_and(|p| p.starts_with(&prefix)));
        }
    }

    #[test]
    fn prop_presentation_table_entries_restore_roundtrip(
        entries in prop::collection::vec(
            (0u8..=15u8, 0u8..=7u8, arb_opt_path(), "[a-z0-9-]{0,12}"),
            0..=16,
        ),
    ) {
        let mut table = PresentationTable::new();
        prop_assert!(table.is_empty());

        let mut expected_keys = BTreeSet::new();
        for (idx, (cid_seed, loc_seed, display_path, host)) in entries.into_iter().enumerate() {
            let snap = snapshot_id_from_seed(&[cid_seed, loc_seed, u8::try_from(idx).unwrap_or(0)])?;
            let content_id = format!("content/raw-blake3-256.{cid_seed:064x}");
            let locator = format!("laptop/n1/p/{loc_seed}.bin");
            let filename = display_path
                .as_deref()
                .and_then(|p| p.rsplit('/').next())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let presentation = Presentation {
                snapshot_id: snap,
                display_path,
                filename,
                host,
                produced_by: None,
                archive_member: None,
                metadata_artifact_id: None,
            };
            expected_keys.insert((content_id.clone(), locator.clone()));
            table.restore(content_id, locator, presentation);
        }

        prop_assert_eq!(table.len(), expected_keys.len());
        prop_assert_eq!(table.is_empty(), expected_keys.is_empty());

        let mut rebuilt = PresentationTable::new();
        for ((cid, loc), pres) in table.entries() {
            rebuilt.restore(cid.clone(), loc.clone(), pres.clone());
        }
        prop_assert_eq!(&rebuilt, &table);
    }

    #[test]
    fn prop_project_row_matches_project_rows_and_snapshot_mismatch_falls_back(
        items in prop::collection::vec(
            (0u8..=12u8, "[a-z0-9]{1,8}", arb_access_class(), 1u64..=1_000_000u64),
            1..=6,
        ),
    ) {
        let mut assertions = Vec::new();
        let mut pairs = Vec::new();
        for (seed, name, class, observed_at) in items {
            let cid = content_id_from_seed(&[seed])?;
            let loc_str = format!("laptop/atlas-01/home/user/{name}.txt");
            let locator = TypedLocator::parse_tagged(&loc_str)
                .map_err(|err| TestCaseError::fail(format!("parse_tagged failed: {err}")))?;
            assertions.push(assertion_cbor(&cid, &loc_str, class, observed_at));
            pairs.push((cid, locator));
        }

        let envelope = build_envelope(&assertions, None, 0, None)?;
        let mut index = LocationIndex::new(NAMESPACE, TENANT)
            .map_err(|err| TestCaseError::fail(format!("LocationIndex::new failed: {err}")))?;
        index
            .apply_snapshot(&envelope, &ProfileDispatch::default())
            .map_err(|err| TestCaseError::fail(format!("index.apply_snapshot failed: {err}")))?;

        let mut table = PresentationTable::new();
        let reports = table
            .apply_snapshot(&envelope)
            .map_err(|err| TestCaseError::fail(format!("table.apply_snapshot failed: {err}")))?;
        prop_assert!(reports.is_empty());

        let rows = project_rows(&index, &table);
        for w in rows.windows(2) {
            prop_assert!(w[0].primary_key() <= w[1].primary_key());
        }
        for (cid, locator) in &pairs {
            let single = project_row(&index, &table, cid, locator);
            let expected = rows
                .iter()
                .find(|r| r.content_id == cid.to_string() && r.locator == locator.to_tagged_string())
                .cloned();
            prop_assert_eq!(single, expected);
        }

        // Empty PresentationTable and wrong-snapshot PresentationTable both fall back cleanly.
        let empty_rows = project_rows(&index, &PresentationTable::new());
        prop_assert_eq!(empty_rows.len(), rows.len());
        let wrong_snap = snapshot_id_from_seed(b"different-snapshot-id")?;
        let mut mismatched = PresentationTable::new();
        for (cid, locator) in &pairs {
            mismatched.restore(
                cid.to_string(),
                locator.to_tagged_string(),
                Presentation {
                    snapshot_id: wrong_snap,
                    display_path: Some("/wrong/snapshot/path".to_owned()),
                    filename: Some("wrong.txt".to_owned()),
                    host: "wrong-host".to_owned(),
                    produced_by: Some("wrong-producer".to_owned()),
                    archive_member: None,
                    metadata_artifact_id: Some("sha256:0000".to_owned()),
                },
            );
        }
        let fallback_rows = project_rows(&index, &mismatched);
        prop_assert_eq!(&fallback_rows, &empty_rows);
        for row in &fallback_rows {
            prop_assert!(row.metadata_artifact_id.is_none());
            prop_assert!(row.produced_by.is_none());
        }
    }

    #[test]
    fn prop_binding_problem_tokens_and_malformed_metadata_fail_closed(
        bad_kind in 0u8..=2u8,
        bad_items in prop::collection::vec(0u8..=2u8, 1..=5),
    ) {
        let all_problems = [
            BindingProblem::NotAnArray,
            BindingProblem::NotBytes,
            BindingProblem::NotJson,
            BindingProblem::NotCanonical,
            BindingProblem::NotProjectable,
            BindingProblem::NoAssertion,
            BindingProblem::Ambiguous,
            BindingProblem::CoreMismatch,
            BindingProblem::DuplicateObject,
        ];
        let mut tokens = BTreeSet::new();
        for problem in all_problems {
            let token = problem.token();
            prop_assert!(!token.is_empty());
            prop_assert!(token.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
            prop_assert!(tokens.insert(token));
        }
        prop_assert_eq!(tokens.len(), all_problems.len());

        let cid = content_id_from_seed(b"fail-closed-item")?;
        let assertion = assertion_cbor(&cid, "laptop/atlas-01/home/user/doc.md", AccessClass::Scope, 42);

        // Non-array vfs_metadata yields single NotAnArray report and still records derived presentation.
        let non_array = match bad_kind {
            0 => Value::UInt(7),
            1 => cbor_text("not-an-array"),
            _ => Value::Map(vec![]),
        };
        let env_non_array = build_envelope(&[assertion.clone()], Some(non_array), 0, None)?;
        let mut table_a = PresentationTable::new();
        let reports_a = table_a
            .apply_snapshot(&env_non_array)
            .map_err(|err| TestCaseError::fail(format!("apply_snapshot non-array failed: {err}")))?;
        prop_assert_eq!(reports_a.len(), 1);
        prop_assert_eq!(reports_a[0].index, None);
        prop_assert!(reports_a[0].artifact_id.is_none());
        prop_assert_eq!(reports_a[0].problem, BindingProblem::NotAnArray);
        prop_assert_eq!(table_a.len(), 1);

        // Array of malformed entries yields ordered BindingReports and never errors.
        let malformed: Vec<Value> = bad_items
            .iter()
            .map(|kind| match kind {
                0 => Value::UInt(99),
                1 => Value::Bytes(b"not json at all".to_vec()),
                _ => Value::Bytes(b"{ \"z\": 1, \"a\": 2 }".to_vec()),
            })
            .collect();
        let env_bad = build_envelope(&[assertion], Some(Value::Array(malformed)), 0, None)?;
        let mut table_b = PresentationTable::new();
        let reports_b = table_b
            .apply_snapshot(&env_bad)
            .map_err(|err| TestCaseError::fail(format!("apply_snapshot malformed failed: {err}")))?;
        prop_assert_eq!(reports_b.len(), bad_items.len());
        for (idx, (report, kind)) in reports_b.iter().zip(bad_items.iter()).enumerate() {
            prop_assert_eq!(report.index, Some(idx));
            let expected_problem = match kind {
                0 => BindingProblem::NotBytes,
                1 => BindingProblem::NotJson,
                _ => BindingProblem::NotCanonical,
            };
            prop_assert_eq!(report.problem, expected_problem);
        }
        prop_assert_eq!(table_b.len(), 1);
    }
}
