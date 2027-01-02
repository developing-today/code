//! Property-based audit suite for `id_store::vfs_rows` (Pass 5 Batch 13, 2026-12-31T14:50:50Z).
//!
//! Covers:
//! - `prefix_successor` and `in_prefix_range` exact equivalence to `str::starts_with` across Unicode & boundaries.
//! - `projection_digest` permutation invariance and `VfsRow::to_json` 20-column schema completeness.
//! - `ReadScope` isolation (`namespace`, `tenant_scope`, `visible` access classes, and `Deleted` exclusion).
//! - `ReadScope` deterministic ordering (`primary_key` / `(display_path, content_id, locator)`) and `by_path_prefix` limit.
//! - `BindingProblem::token` uniqueness and `PresentationTable::restore`/`entries` round-trip.

use std::collections::BTreeSet;

use id_core::id_shape::{ContentId, HashProfile};
use id_store::location_index::{AccessClass, LocationState};
use id_store::sidecar_snapshot::SnapshotId;
use id_store::vfs_rows::{
    BindingProblem, Presentation, PresentationTable, ReadScope, VfsRow, in_prefix_range,
    prefix_successor, projection_digest,
};
use proptest::prelude::*;
use serde_json::Value as Json;

fn arb_unicode_path() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9/_.-]{0,16}",
        prop::collection::vec(
            prop_oneof![
                Just('a'),
                Just('/'),
                Just('z'),
                Just('\u{00E9}'),
                Just('\u{D7FF}'),
                Just('\u{E000}'),
                Just('\u{10FFFF}'),
            ],
            0..8,
        )
        .prop_map(|chars| chars.into_iter().collect::<String>()),
    ]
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

fn arb_vfs_row() -> impl Strategy<Value = VfsRow> {
    (
        prop_oneof![Just("ns-a".to_owned()), Just("ns-b".to_owned())],
        prop_oneof![Just("ten-1".to_owned()), Just("ten-2".to_owned())],
        prop_oneof![
            Just("cid-0".to_owned()),
            Just("cid-1".to_owned()),
            Just("cid-2".to_owned()),
        ],
        prop_oneof![
            Just("fs://h0/docs/a.txt".to_owned()),
            Just("fs://h0/docs/b.txt".to_owned()),
            Just("fs://h1/notes/c.md".to_owned()),
            Just("drive://file-9".to_owned()),
        ],
        prop_oneof![
            Just(Some("/docs/a.txt".to_owned())),
            Just(Some("/docs/b.txt".to_owned())),
            Just(Some("/notes/c.md".to_owned())),
            Just(None),
        ],
        prop_oneof![Just("h0".to_owned()), Just("h1".to_owned())],
        arb_access_class(),
        arb_location_state(),
        0u64..10_000u64,
        prop::option::of(Just("art-1".to_owned())),
    )
        .prop_map(
            |(
                namespace,
                tenant_scope,
                content_id,
                locator,
                display_path,
                host,
                access_class,
                state,
                observed_at,
                metadata_artifact_id,
            )| {
                let filename = display_path
                    .as_deref()
                    .and_then(|p| p.rsplit('/').next())
                    .map(str::to_owned);
                let locator_type = if locator.starts_with("drive://") {
                    "drive".to_owned()
                } else {
                    "fs".to_owned()
                };
                VfsRow {
                    namespace,
                    tenant_scope,
                    content_id,
                    locator,
                    locator_type,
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
                    signer: "signer-1".to_owned(),
                    metadata_artifact_id,
                    sidecar_ref: "sidecar-1".to_owned(),
                    asserted_generation: 1,
                    tombstone_ref: None,
                }
            },
        )
}

proptest! {
    #[test]
    fn prefix_range_matches_starts_with_across_unicode(
        path in arb_unicode_path(),
        prefix in arb_unicode_path(),
    ) {
        prop_assert_eq!(in_prefix_range(&path, &prefix), path.starts_with(&prefix));
        if let Some(upper) = prefix_successor(&prefix) {
            prop_assert!(prefix < upper);
            prop_assert!(!in_prefix_range(&upper, &prefix));
        }
        prop_assert_eq!(prefix_successor(""), None);
        prop_assert_eq!(prefix_successor("\u{10FFFF}\u{10FFFF}"), None);
        prop_assert_eq!(prefix_successor("\u{D7FF}"), Some("\u{E000}".to_owned()));
    }

    #[test]
    fn projection_digest_is_permutation_invariant_and_json_has_all_columns(
        rows in prop::collection::vec(arb_vfs_row(), 0..24),
        shift in 0usize..32usize,
    ) {
        // Projection rows are unique by primary key; production
        // projection_digest sorts by primary_key only (stable), so
        // duplicate keys with differing fields are order-sensitive by
        // design and outside the projection invariant.
        let mut seen_keys = BTreeSet::new();
        let rows: Vec<VfsRow> = rows
            .into_iter()
            .filter(|row| {
                seen_keys.insert((
                    row.namespace.clone(),
                    row.tenant_scope.clone(),
                    row.content_id.clone(),
                    row.locator.clone(),
                ))
            })
            .collect();
        let mut permuted = rows.clone();
        if !permuted.is_empty() {
            let rot = shift % permuted.len();
            permuted.rotate_left(rot);
            permuted.reverse();
        }

        let sum_a = projection_digest(&rows);
        let sum_b = projection_digest(&permuted);
        prop_assert_eq!(&sum_a, &sum_b);
        prop_assert_eq!(sum_a.rows, rows.len());
        prop_assert!(sum_a.digest.starts_with("sha256:"));
        prop_assert_eq!(sum_a.digest.len(), "sha256:".len() + 64);

        for row in &rows {
            let json = row.to_json();
            let obj = json
                .as_object()
                .ok_or_else(|| TestCaseError::fail("VfsRow::to_json must return a JSON object"))?;
            prop_assert_eq!(obj.len(), 20);
            prop_assert_eq!(
                obj.get("display_path"),
                Some(&row.display_path.as_deref().map_or(Json::Null, Json::from))
            );
            prop_assert_eq!(
                obj.get("state"),
                Some(&Json::from(row.state.token()))
            );
            prop_assert_eq!(
                obj.get("access_class"),
                Some(&Json::from(row.access_class.token()))
            );
        }
    }

    #[test]
    fn read_scope_enforces_isolation_ordering_and_prefix_limit(
        rows in prop::collection::vec(arb_vfs_row(), 0..32),
        ns in prop_oneof![Just("ns-a"), Just("ns-b")],
        tenant in prop_oneof![Just("ten-1"), Just("ten-2")],
        allow_public in any::<bool>(),
        allow_scope in any::<bool>(),
        allow_unverified in any::<bool>(),
        prefix in prop_oneof![Just(""), Just("/docs/"), Just("/notes/"), Just("/missing/")],
        limit in 0usize..10usize,
    ) {
        let mut visible = Vec::new();
        if allow_public {
            visible.push(AccessClass::Public);
        }
        if allow_scope {
            visible.push(AccessClass::Scope);
        }
        if allow_unverified {
            visible.push(AccessClass::StoredUnverified);
        }
        let scope = ReadScope {
            namespace: ns,
            tenant_scope: tenant,
            visible: &visible,
        };

        let check_isolated = |found: &[&VfsRow]| -> Result<(), TestCaseError> {
            for row in found {
                prop_assert_eq!(row.namespace.as_str(), ns);
                prop_assert_eq!(row.tenant_scope.as_str(), tenant);
                prop_assert!(visible.contains(&row.access_class));
                prop_assert_ne!(row.state, LocationState::Deleted);
            }
            Ok(())
        };

        let by_c = scope.by_content(&rows, "cid-0");
        check_isolated(&by_c)?;
        prop_assert!(by_c.windows(2).all(|w| w[0].primary_key() <= w[1].primary_key()));
        prop_assert!(by_c.iter().all(|r| r.content_id == "cid-0"));

        let by_f = scope.by_filename(&rows, "a.txt");
        check_isolated(&by_f)?;
        prop_assert!(by_f.windows(2).all(|w| w[0].primary_key() <= w[1].primary_key()));
        prop_assert!(by_f.iter().all(|r| r.filename.as_deref() == Some("a.txt")));

        let by_h = scope.by_host(&rows, "h0");
        check_isolated(&by_h)?;
        prop_assert!(by_h.windows(2).all(|w| w[0].primary_key() <= w[1].primary_key()));
        prop_assert!(by_h.iter().all(|r| r.host == "h0"));

        let by_p_limited = scope.by_path_prefix(&rows, prefix, limit);
        let by_p_all = scope.by_path_prefix(&rows, prefix, usize::MAX);
        check_isolated(&by_p_limited)?;
        prop_assert!(by_p_limited.len() <= limit);
        prop_assert_eq!(by_p_limited.len(), by_p_all.len().min(limit));
        prop_assert_eq!(&by_p_limited[..], &by_p_all[..by_p_limited.len()]);
        prop_assert!(by_p_all.iter().all(|r| {
            r.display_path
                .as_deref()
                .is_some_and(|p| p.starts_with(prefix))
        }), "assertion failed");
        prop_assert!(by_p_all.windows(2).all(|w| {
            (&w[0].display_path, &w[0].content_id, &w[0].locator)
                <= (&w[1].display_path, &w[1].content_id, &w[1].locator)
        }), "assertion failed");
    }

    #[test]
    fn binding_problem_tokens_unique_and_presentation_table_restore_roundtrip(
        items in prop::collection::vec(("[a-z0-9]{1,8}", "[a-z0-9:/]{1,12}", any::<u8>()), 0..16),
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
        let tokens: BTreeSet<&str> = all_problems.iter().map(|p| p.token()).collect();
        prop_assert_eq!(tokens.len(), all_problems.len());
        prop_assert!(tokens.iter().all(|t| !t.is_empty()));

        let mut table = PresentationTable::new();
        prop_assert!(table.is_empty());

        let mut unique_keys = BTreeSet::new();
        for (cid, loc, snap_byte) in &items {
            unique_keys.insert((cid.clone(), loc.clone()));
            let pres = Presentation {
                snapshot_id: SnapshotId::from_content_id(
                    ContentId::new(HashProfile::RawBlake3_256, [*snap_byte; 32]),
                ),
                display_path: Some(format!("/{cid}")),
                filename: Some(cid.clone()),
                host: "h0".to_owned(),
                produced_by: None,
                archive_member: None,
                metadata_artifact_id: None,
            };
            table.restore(cid.clone(), loc.clone(), pres);
        }

        prop_assert_eq!(table.len(), unique_keys.len());
        prop_assert_eq!(table.is_empty(), unique_keys.is_empty());
        let collected_keys: Vec<(String, String)> =
            table.entries().map(|(k, _)| k.clone()).collect();
        let expected_keys: Vec<(String, String)> = unique_keys.into_iter().collect();
        prop_assert_eq!(collected_keys, expected_keys);
    }
}
