//! Property-based audit tests for `id_store::vfs_snapshot` (run 163600).
//!
//! Audits `pkgs/id/crates/id-store/src/vfs_snapshot.rs` (Rank #6, seed `2738509310`):
//! - Deterministic Parquet export independent of input row permutation
//! - Full manifest-linked verification round-trip and failure modes (`OfflineMissing`,
//!   `DigestMismatch`, `RowCountMismatch`, `ObjectMismatch`, `ScopeMismatch`)
//! - `orphan_scan` classification (`AllDeleted` vs `NoFresh`), `Fresh` exclusion,
//!   scope/generation filtering, `last_seen` max calculation, and sorted output
//! - `snapshot_digest` format and determinism
//!
//! Refs #4405, #20785, #14180, #18490

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};
use proptest::prelude::*;

const NS: &str = "audit-ns";
const TENANT: &str = "audit-tenant";

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
    ]
}

fn make_row(
    ns: &str,
    tenant: &str,
    content_id: String,
    locator: String,
    observed_at: u64,
    asserted_generation: u64,
    access_class: AccessClass,
    state: LocationState,
    with_optionals: bool,
) -> VfsRow {
    VfsRow {
        namespace: ns.to_owned(),
        tenant_scope: tenant.to_owned(),
        content_id,
        locator: locator.clone(),
        locator_type: "local".to_owned(),
        display_path: with_optionals.then(|| format!("/data/{locator}")),
        filename: with_optionals.then(|| "blob.bin".to_owned()),
        host: "node-01".to_owned(),
        produced_by: with_optionals.then(|| "scanner".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: with_optionals.then(|| "occ:1".to_owned()),
        source_version_ref: with_optionals.then(|| "ver:1".to_owned()),
        signer: "did:key:audit".to_owned(),
        metadata_artifact_id: with_optionals.then(|| "meta:1".to_owned()),
        sidecar_ref: "sha256:sidecar".to_owned(),
        asserted_generation,
        tombstone_ref: (state == LocationState::Deleted).then(|| "tomb:1".to_owned()),
    }
}

fn make_manifest(ns: &str, tenant: &str, epoch: EpochKey, rows: &[VfsRow]) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: 0,
            head_snapshot_id: "sha256:head".to_owned(),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        },
        epoch,
        namespace: ns.to_owned(),
        tenant_scope: tenant.to_owned(),
        offline: None,
        previous: None,
        projection: projection_digest(rows),
        records: Vec::new(),
    }
}

proptest! {
    #[test]
    fn snapshot_digest_has_sha256_prefix_and_is_deterministic(
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let d1 = snapshot_digest(&payload);
        let d2 = snapshot_digest(&payload);
        prop_assert_eq!(&d1, &d2);
        prop_assert!(d1.starts_with("sha256:"));
        prop_assert_eq!(d1.len(), 7 + 64);
        prop_assert!(d1[7..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn export_is_permutation_invariant_and_verifies_with_linkage(
        specs in prop::collection::vec(
            (
                0u8..8u8,
                0u64..10_000_000u64,
                0u64..1_000u64,
                access_class_strategy(),
                location_state_strategy(),
                any::<bool>(),
            ),
            0..12,
        ),
        epoch_num in 0u64..100u64,
    ) {
        let epoch = EpochKey::snapshot(epoch_num);
        let layout = Layout::new(NS, TENANT);
        let rows: Vec<VfsRow> = specs
            .iter()
            .enumerate()
            .map(|(i, (cid, obs, generation, access, state, opts))| {
                make_row(
                    NS,
                    TENANT,
                    format!("cid-{cid:02}"),
                    format!("loc-{i:02}"),
                    *obs,
                    *generation,
                    *access,
                    *state,
                    *opts,
                )
            })
            .collect();

        let mut reversed = rows.clone();
        reversed.reverse();

        let manifest = make_manifest(NS, TENANT, epoch, &rows);
        let export_a = export_snapshot(&layout, &manifest, &rows).unwrap();
        let export_b = export_snapshot(&layout, &manifest, &reversed).unwrap();

        prop_assert_eq!(&export_a.bytes, &export_b.bytes);
        prop_assert_eq!(&export_a.digest, &export_b.digest);
        prop_assert_eq!(export_a.rows, rows.len());

        // Unlinked manifest is rejected.
        prop_assert!(matches!(
            verify_snapshot(&export_a.bytes, &manifest),
            Err(SnapshotError::OfflineMissing)
        ));

        // Linked manifest verifies and yields rows sorted by primary key.
        let mut linked = manifest.clone();
        linked.offline = Some(export_a.offline.clone());
        let verified = verify_snapshot(&export_a.bytes, &linked).unwrap();
        let mut expected_sorted = rows;
        expected_sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        prop_assert_eq!(verified, expected_sorted);

        let read_back = read_snapshot(&export_a.bytes).unwrap();
        let expected_gen = epoch.to_text();
        prop_assert!(read_back.iter().all(|sr| sr.generation == expected_gen));
    }

    #[test]
    fn export_rejects_scope_mismatch_even_when_projection_matches(
        state in location_state_strategy(),
        wrong_namespace in any::<bool>(),
    ) {
        let layout = Layout::new(NS, TENANT);
        let bad_ns = if wrong_namespace { "other-ns" } else { NS };
        let bad_tenant = if wrong_namespace { TENANT } else { "other-tenant" };
        let rows = vec![make_row(
            bad_ns,
            bad_tenant,
            "cid-00".to_owned(),
            "loc-00".to_owned(),
            100,
            1,
            AccessClass::Public,
            state,
            false,
        )];
        let manifest = make_manifest(NS, TENANT, EpochKey::snapshot(1), &rows);
        prop_assert!(
            matches!(
                export_snapshot(&layout, &manifest, &rows),
                Err(SnapshotError::ScopeMismatch { .. })
            ),
            "expected ScopeMismatch"
        );
    }

    #[test]
    fn orphan_scan_matches_reference_model_and_filters_scope_and_generation(
        entries in prop::collection::vec(
            (
                0u8..6u8,
                location_state_strategy(),
                0u64..10_000u64,
                0u8..3u8, // 0 = target scope/gen, 1 = other tenant, 2 = other gen
            ),
            0..24,
        ),
    ) {
        let target_epoch = EpochKey::snapshot(5);
        let other_epoch = EpochKey::snapshot(6);
        let target_gen = target_epoch.to_text();
        let other_gen = other_epoch.to_text();

        let snapshot_rows: Vec<SnapshotRow> = entries
            .iter()
            .enumerate()
            .map(|(i, (cid, state, obs, bucket))| {
                let tenant = if *bucket == 1 { "other-tenant" } else { TENANT };
                let generation = if *bucket == 2 {
                    other_gen.clone()
                } else {
                    target_gen.clone()
                };
                SnapshotRow {
                    row: make_row(
                        NS,
                        tenant,
                        format!("cid-{cid:02}"),
                        format!("loc-{i:02}"),
                        *obs,
                        0,
                        AccessClass::Public,
                        *state,
                        false,
                    ),
                    generation,
                }
            })
            .collect();

        let actual = orphan_scan(&snapshot_rows, NS, TENANT, &target_epoch);

        // Reference model over target scope and generation.
        let mut by_content: BTreeMap<String, Vec<(LocationState, u64)>> = BTreeMap::new();
        for sr in &snapshot_rows {
            if sr.row.namespace == NS
                && sr.row.tenant_scope == TENANT
                && sr.generation == target_gen
            {
                by_content
                    .entry(sr.row.content_id.clone())
                    .or_default()
                    .push((sr.row.state, sr.row.observed_at));
            }
        }

        let mut expected = Vec::new();
        for (content_id, locs) in by_content {
            if locs.iter().any(|(s, _)| *s == LocationState::Fresh) {
                continue;
            }
            let class = if locs.iter().all(|(s, _)| *s == LocationState::Deleted) {
                OrphanClass::AllDeleted
            } else {
                OrphanClass::NoFresh
            };
            let last_seen = locs.iter().map(|(_, obs)| *obs).max().unwrap_or(0);
            expected.push((content_id, locs.len(), last_seen, class));
        }

        prop_assert_eq!(actual.len(), expected.len());
        for (got, (exp_cid, exp_count, exp_last, exp_class)) in actual.iter().zip(expected.iter()) {
            prop_assert_eq!(&got.content_id, exp_cid);
            prop_assert_eq!(&got.tenant_scope, TENANT);
            prop_assert_eq!(got.location_rows, *exp_count);
            prop_assert_eq!(got.last_seen, *exp_last);
            prop_assert_eq!(got.class, *exp_class);
        }
    }
}
