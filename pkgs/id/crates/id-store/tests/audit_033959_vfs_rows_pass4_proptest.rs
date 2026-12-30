//! Pass-4 property-based audit tests for `id_store::vfs_rows`.
//!
//! Refs #10255, #14178, #18487, #18488, #22863.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_rows::{
    BindingProblem, ReadScope, VfsRow, in_prefix_range, prefix_successor, projection_digest,
};
use proptest::prelude::*;

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn vfs_row_strategy() -> impl Strategy<Value = VfsRow> {
    (
        prop_oneof![Just("ns-a".to_owned()), Just("ns-b".to_owned())],
        prop_oneof![Just("t-1".to_owned()), Just("t-2".to_owned())],
        "[a-f0-9]{8}",
        "[a-z]{1,6}/[a-z]{1,6}",
        prop::option::of("/[a-z]{1,5}/[a-z]{1,5}\\.txt"),
        prop_oneof![Just("host-a".to_owned()), Just("host-b".to_owned())],
        access_class_strategy(),
        location_state_strategy(),
        any::<u64>(),
    )
        .prop_map(
            |(ns, tenant, cid, loc_tail, display_path, host, access_class, state, observed_at)| {
                let filename = display_path
                    .as_deref()
                    .and_then(|p| p.rsplit('/').next())
                    .map(str::to_owned);
                VfsRow {
                    namespace: ns,
                    tenant_scope: tenant,
                    content_id: format!("sha256:{cid}"),
                    locator: format!("file:{loc_tail}"),
                    locator_type: "file".to_owned(),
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
                    metadata_artifact_id: None,
                    sidecar_ref: "sha256:0000".to_owned(),
                    asserted_generation: 1,
                    tombstone_ref: None,
                }
            },
        )
}

#[test]
fn binding_problem_tokens_are_unique_and_non_empty() {
    let all = [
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
    let tokens: BTreeSet<&str> = all.iter().map(|p| p.token()).collect();
    assert_eq!(tokens.len(), all.len());
    assert!(tokens.iter().all(|t| !t.is_empty()));
}

#[test]
fn prefix_successor_handles_unicode_boundaries() {
    assert_eq!(prefix_successor(""), None);
    assert_eq!(prefix_successor("\u{10FFFF}"), None);
    assert_eq!(prefix_successor("\u{10FFFF}\u{10FFFF}"), None);
    assert_eq!(prefix_successor("\u{D7FF}"), Some("\u{E000}".to_owned()));
    assert_eq!(prefix_successor("a\u{10FFFF}"), Some("b".to_owned()));
}

proptest! {
    #[test]
    fn in_prefix_range_matches_starts_with_for_arbitrary_utf8(
        path in ".*",
        prefix in ".*",
    ) {
        prop_assert_eq!(in_prefix_range(&path, &prefix), path.starts_with(&prefix));
        if let Some(upper) = prefix_successor(&prefix) {
            prop_assert!(prefix.as_str() < upper.as_str());
        }
    }

    #[test]
    fn projection_digest_is_permutation_invariant_and_json_has_all_columns(
        rows in proptest::collection::vec(vfs_row_strategy(), 0..=16),
    ) {
        let forward = projection_digest(&rows);
        let mut reversed = rows.clone();
        reversed.reverse();
        let backward = projection_digest(&reversed);

        prop_assert_eq!(&forward, &backward);
        prop_assert_eq!(forward.rows, rows.len());
        prop_assert!(forward.digest.starts_with("sha256:"));
        prop_assert_eq!(forward.digest.len(), 7 + 64);

        for row in &rows {
            let obj = row.to_json();
            let map = obj.as_object().unwrap();
            prop_assert_eq!(map.len(), 20);
            prop_assert_eq!(
                row.primary_key(),
                (
                    row.namespace.as_str(),
                    row.tenant_scope.as_str(),
                    row.content_id.as_str(),
                    row.locator.as_str(),
                )
            );
        }
    }

    #[test]
    fn read_scope_enforces_tenant_access_class_deleted_and_limit_invariants(
        rows in proptest::collection::vec(vfs_row_strategy(), 0..=24),
        limit in 0usize..=10usize,
    ) {
        let visible = [AccessClass::Public, AccessClass::Scope];
        let scope = ReadScope {
            namespace: "ns-a",
            tenant_scope: "t-1",
            visible: &visible,
        };

        let by_host = scope.by_host(&rows, "host-a");
        for row in &by_host {
            prop_assert_eq!(row.namespace.as_str(), "ns-a");
            prop_assert_eq!(row.tenant_scope.as_str(), "t-1");
            prop_assert!(visible.contains(&row.access_class));
            prop_assert_ne!(row.state, LocationState::Deleted);
            prop_assert_eq!(row.host.as_str(), "host-a");
        }
        for pair in by_host.windows(2) {
            prop_assert!(pair[0].primary_key() <= pair[1].primary_key());
        }

        let by_prefix = scope.by_path_prefix(&rows, "/", limit);
        prop_assert!(by_prefix.len() <= limit);
        for row in &by_prefix {
            prop_assert_eq!(row.namespace.as_str(), "ns-a");
            prop_assert_eq!(row.tenant_scope.as_str(), "t-1");
            prop_assert!(visible.contains(&row.access_class));
            prop_assert_ne!(row.state, LocationState::Deleted);
            prop_assert!(row.display_path.as_deref().is_some_and(|p| p.starts_with('/')));
        }
    }
}
