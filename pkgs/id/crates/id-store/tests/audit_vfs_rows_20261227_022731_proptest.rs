//! Property-based audit tests for `id_store::vfs_rows`.
//!
//! Producer batch: `id-store-audit-vfs-rows-20261227-022731-v1` (Refs #27695).
//! Covers Unicode `prefix_successor` and `in_prefix_range` boundary invariants,
//! `projection_digest` permutation invariance and 20-column JSON shape,
//! `ReadScope` tenant/namespace/access-class isolation and deleted exclusion,
//! `by_path_prefix` ordering and limit truncation, `PresentationTable` restore
//! overwrite invariants, and `BindingProblem::token` uniqueness.

use std::collections::BTreeSet;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_rows::{
    BindingProblem, Presentation, PresentationTable, ReadScope, VfsRow, in_prefix_range,
    prefix_successor, projection_digest,
};
use proptest::prelude::*;
use serde_json::Value as Json;

fn make_snapshot_id(tag: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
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

fn arb_unicode_segment() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            any::<char>(),
            Just('\u{0000}'),
            Just('\u{D7FF}'),
            Just('\u{E000}'),
            Just('\u{FFFF}'),
            Just('\u{10FFFF}'),
            Just('/'),
            Just('a'),
        ],
        0..=8,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn make_row(
    namespace: &str,
    tenant_scope: &str,
    idx: usize,
    host: &str,
    display_path: Option<String>,
    filename: Option<String>,
    access_class: AccessClass,
    state: LocationState,
    observed_at: u64,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id: format!("cid-{idx:04}"),
        locator: format!("file://{host}/loc-{idx:04}"),
        locator_type: "file".to_owned(),
        display_path,
        filename,
        host: host.to_owned(),
        produced_by: None,
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-1".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: format!("snap-{idx:04}"),
        asserted_generation: 1,
        tombstone_ref: if state == LocationState::Deleted {
            Some(format!("tomb-{idx:04}"))
        } else {
            None
        },
    }
}

proptest! {
    /// `in_prefix_range(path, prefix)` is byte-for-byte equivalent to
    /// `path.starts_with(prefix)` across arbitrary Unicode strings including
    /// surrogate-adjacent (`U+D7FF`, `U+E000`) and max (`U+10FFFF`) code points.
    #[test]
    fn prop_in_prefix_range_exact_unicode_equivalence(
        path in arb_unicode_segment(),
        prefix in arb_unicode_segment(),
    ) {
        prop_assert_eq!(in_prefix_range(&path, &prefix), path.starts_with(&prefix));
        if let Some(upper) = prefix_successor(&prefix) {
            prop_assert!(prefix.as_str() < upper.as_str());
            prop_assert!(!upper.starts_with(&prefix));
        }
    }

    /// `prefix_successor` handles empty strings, all-`U+10FFFF` strings,
    /// UTF-16 surrogate gap jumps (`U+D7FF` -> `U+E000`), and trailing
    /// `U+10FFFF` carry propagation cleanly.
    #[test]
    fn prop_prefix_successor_surrogate_and_max_char_boundaries(
        base in "[a-z0-9/]{0,8}",
        max_run in 1usize..=4usize,
    ) {
        prop_assert_eq!(prefix_successor(""), None);

        let all_max: String = std::iter::repeat_n('\u{10FFFF}', max_run).collect();
        prop_assert_eq!(prefix_successor(&all_max), None);

        let before_surrogate = format!("{base}\u{D7FF}");
        let after_surrogate = format!("{base}\u{E000}");
        prop_assert_eq!(prefix_successor(&before_surrogate), Some(after_surrogate));

        let carry_in = format!("{base}a{all_max}");
        let carry_out = format!("{base}b");
        prop_assert_eq!(prefix_successor(&carry_in), Some(carry_out));
    }

    /// `projection_digest` is invariant to row ordering for distinct primary
    /// keys, emits a 71-char `"sha256:"` hex digest, reflects every §3 column
    /// in `VfsRow::to_json()`, and detects single-field mutations.
    #[test]
    fn prop_projection_digest_permutation_invariance_and_json_schema(
        specs in prop::collection::vec(
            (
                "[a-z]{1,6}",
                prop::option::of("/[a-z]{1,6}/[a-z]{1,6}"),
                arb_access_class(),
                arb_location_state(),
                any::<u64>(),
            ),
            1..=10,
        )
    ) {
        let rows: Vec<VfsRow> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (host, path, access, state, observed_at))| {
                let filename = path.as_deref().and_then(|p| p.rsplit('/').next()).map(str::to_owned);
                make_row("ns-a", "tenant-1", idx, &host, path, filename, access, state, observed_at)
            })
            .collect();

        let mut reversed = rows.clone();
        reversed.reverse();

        let sum_fwd = projection_digest(&rows);
        let sum_rev = projection_digest(&reversed);
        prop_assert_eq!(&sum_fwd, &sum_rev);
        prop_assert_eq!(sum_fwd.rows, rows.len());
        prop_assert!(sum_fwd.digest.starts_with("sha256:"));
        prop_assert_eq!(sum_fwd.digest.len(), "sha256:".len() + 64);

        // Verify all 20 §3 columns are present on `to_json()`.
        if let Some(first) = rows.first() {
            let json = first.to_json();
            let Json::Object(map) = json else {
                return Err(TestCaseError::fail("to_json must return a JSON object"));
            };
            prop_assert_eq!(map.len(), 20);
            prop_assert_eq!(map.get("namespace"), Some(&Json::from(first.namespace.as_str())));
            prop_assert_eq!(
                map.get("display_path"),
                Some(&first.display_path.as_deref().map_or(Json::Null, Json::from))
            );
        }

        // Mutating one row's observed_at changes the projection digest.
        let mut mutated = rows;
        if let Some(first) = mutated.first_mut() {
            first.observed_at = first.observed_at.wrapping_add(1);
        }
        let sum_mut = projection_digest(&mutated);
        prop_assert_ne!(sum_fwd.digest, sum_mut.digest);
    }

    /// `ReadScope` enforces namespace, tenant_scope, visible access classes,
    /// and `state != Deleted` before every lookup (`by_content`, `by_filename`,
    /// `by_host`, `by_path_prefix`).
    #[test]
    fn prop_read_scope_isolation_access_class_and_deleted_exclusion(
        specs in prop::collection::vec(
            (
                prop_oneof![Just("ns-a"), Just("ns-b")],
                prop_oneof![Just("t-1"), Just("t-2")],
                prop_oneof![Just("host-x"), Just("host-y")],
                prop_oneof![Just("/docs/a.txt"), Just("/docs/b.txt"), Just("/img/c.png")],
                arb_access_class(),
                arb_location_state(),
            ),
            1..=16,
        ),
        allow_public in any::<bool>(),
        allow_scope in any::<bool>(),
        allow_unverified in any::<bool>(),
    ) {
        let rows: Vec<VfsRow> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (ns, tenant, host, path, access, state))| {
                let filename = path.rsplit('/').next().map(str::to_owned);
                make_row(ns, tenant, idx, host, Some(path.to_owned()), filename, access, state, 100)
            })
            .collect();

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
            namespace: "ns-a",
            tenant_scope: "t-1",
            visible: &visible,
        };

        let check_invariants = |results: &[&VfsRow]| -> Result<(), TestCaseError> {
            for row in results {
                prop_assert_eq!(row.namespace.as_str(), "ns-a");
                prop_assert_eq!(row.tenant_scope.as_str(), "t-1");
                prop_assert!(visible.contains(&row.access_class));
                prop_assert_ne!(row.state, LocationState::Deleted);
            }
            Ok(())
        };

        let by_h = scope.by_host(&rows, "host-x");
        check_invariants(&by_h)?;
        let by_f = scope.by_filename(&rows, "a.txt");
        check_invariants(&by_f)?;
        let by_p = scope.by_path_prefix(&rows, "/docs/", usize::MAX);
        check_invariants(&by_p)?;
        if let Some(first) = rows.first() {
            let by_c = scope.by_content(&rows, &first.content_id);
            check_invariants(&by_c)?;
        }

        // Empty visible slice always returns zero rows across all lookups.
        let empty_scope = ReadScope {
            namespace: "ns-a",
            tenant_scope: "t-1",
            visible: &[],
        };
        prop_assert!(empty_scope.by_host(&rows, "host-x").is_empty());
        prop_assert!(empty_scope.by_filename(&rows, "a.txt").is_empty());
        prop_assert!(empty_scope.by_path_prefix(&rows, "", usize::MAX).is_empty());
    }

    /// `ReadScope::by_path_prefix` sorts deterministically by
    /// `(display_path, content_id, locator)`, truncates cleanly at `limit`,
    /// and is invariant to input row permutation.
    #[test]
    fn prop_read_scope_by_path_prefix_ordering_and_limit_truncation(
        paths in prop::collection::vec(
            prop_oneof![
                Just(Some("/a/1".to_owned())),
                Just(Some("/a/2".to_owned())),
                Just(Some("/a/10".to_owned())),
                Just(Some("/b/1".to_owned())),
                Just(None),
            ],
            1..=14,
        ),
        prefix in prop_oneof![Just(""), Just("/a/"), Just("/b/"), Just("/z/")],
        limit in 0usize..=16usize,
    ) {
        let rows: Vec<VfsRow> = paths
            .into_iter()
            .enumerate()
            .map(|(idx, path)| {
                let filename = path.as_deref().and_then(|p| p.rsplit('/').next()).map(str::to_owned);
                make_row("ns-a", "t-1", idx, "h1", path, filename, AccessClass::Public, LocationState::Fresh, 1)
            })
            .collect();

        let mut reversed = rows.clone();
        reversed.reverse();

        let scope = ReadScope {
            namespace: "ns-a",
            tenant_scope: "t-1",
            visible: &[AccessClass::Public],
        };

        let unlimited = scope.by_path_prefix(&rows, prefix, usize::MAX);
        let limited = scope.by_path_prefix(&rows, prefix, limit);
        let limited_rev = scope.by_path_prefix(&reversed, prefix, limit);

        prop_assert_eq!(&limited, &limited_rev);
        prop_assert!(limited.len() <= limit);
        prop_assert_eq!(limited.len(), unlimited.len().min(limit));
        prop_assert_eq!(limited.as_slice(), &unlimited[..limited.len()]);

        for pair in unlimited.windows(2) {
            let k0 = (&pair[0].display_path, &pair[0].content_id, &pair[0].locator);
            let k1 = (&pair[1].display_path, &pair[1].content_id, &pair[1].locator);
            prop_assert!(k0 <= k1);
        }
    }

    /// `PresentationTable::restore` maintains deterministic key order and
    /// latest-wins overwrite semantics, and all 9 `BindingProblem` variants
    /// expose distinct non-empty kebab-case tokens.
    #[test]
    fn prop_presentation_table_restore_overwrite_and_binding_problem_tokens(
        keys in prop::collection::btree_set(("[a-z]{1,6}", "file://[a-z]{1,6}"), 1..=8),
        snap_a in any::<u8>(),
        snap_b in any::<u8>(),
    ) {
        let mut table = PresentationTable::new();
        prop_assert!(table.is_empty());
        prop_assert_eq!(table.len(), 0);

        for (cid, loc) in &keys {
            table.restore(
                cid.clone(),
                loc.clone(),
                Presentation {
                    snapshot_id: make_snapshot_id(snap_a),
                    display_path: Some(format!("/{cid}")),
                    filename: Some(cid.clone()),
                    host: "host-a".to_owned(),
                    produced_by: None,
                    archive_member: None,
                    metadata_artifact_id: None,
                },
            );
        }
        prop_assert_eq!(table.len(), keys.len());
        prop_assert!(!table.is_empty());

        // Overwrite first key with a newer snapshot presentation.
        if let Some((first_cid, first_loc)) = keys.iter().next() {
            table.restore(
                first_cid.clone(),
                first_loc.clone(),
                Presentation {
                    snapshot_id: make_snapshot_id(snap_b),
                    display_path: Some(format!("/updated/{first_cid}")),
                    filename: Some(first_cid.clone()),
                    host: "host-b".to_owned(),
                    produced_by: Some("tool-v2".to_owned()),
                    archive_member: None,
                    metadata_artifact_id: Some("sha256:abc".to_owned()),
                },
            );
            prop_assert_eq!(table.len(), keys.len());
            let first_entry = table.entries().next();
            prop_assert_eq!(
                first_entry.map(|(k, p)| (k.0.as_str(), p.host.as_str())),
                Some((first_cid.as_str(), "host-b"))
            );
        }

        // All 9 BindingProblem tokens are unique and non-empty.
        let problems = [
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
        let tokens: BTreeSet<&str> = problems.iter().map(|p| p.token()).collect();
        prop_assert_eq!(tokens.len(), problems.len());
        prop_assert!(tokens.iter().all(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')));
    }
}
