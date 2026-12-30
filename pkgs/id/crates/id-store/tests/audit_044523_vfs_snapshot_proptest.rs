//! Property-based tests for `vfs_snapshot` H4 offline Parquet export,
//! verification, and orphan-scan invariants (Refs #14180, #18490, #9084, #4405, #20785).
//!
//! Validates:
//! - Deterministic, byte-identical Parquet re-export (`export_snapshot`) regardless
//!   of input row permutation.
//! - Lossless `read_snapshot` and `verify_snapshot` round-trips, with exact
//!   `generation` column tagging and `snapshot_digest` agreement.
//! - Fail-closed rejection on missing `offline` linkage (`OfflineMissing`),
//!   single-byte snapshot tampering (`DigestMismatch`), projection summary
//!   disagreement (`ProjectionMismatch`), and cross-scope rows (`ScopeMismatch`).
//! - `orphan_scan` classification invariants: content with any `Fresh` location
//!   is excluded; all-`Deleted` yields `OrphanClass::AllDeleted`; non-fresh with
//!   at least one `Stale` or `Unverified` location yields `OrphanClass::NoFresh`;
//!   `last_seen == max(observed_at)` and `location_rows == count`.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};
use proptest::prelude::*;

fn token_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z0-9][a-z0-9._-]{0,18}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("tok".to_owned()).boxed())
}

fn access_class_strategy() -> BoxedStrategy<AccessClass> {
    prop_oneof![
        Just(AccessClass::Scope),
        Just(AccessClass::Public),
        Just(AccessClass::StoredUnverified),
    ]
    .boxed()
}

fn location_state_strategy() -> BoxedStrategy<LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Unverified),
        Just(LocationState::Deleted),
    ]
    .boxed()
}

fn make_row(
    ns: &str,
    tenant: &str,
    content_id: String,
    locator: String,
    observed_at: u64,
    access_class: AccessClass,
    state: LocationState,
    gen_num: u64,
) -> VfsRow {
    VfsRow {
        namespace: ns.to_owned(),
        tenant_scope: tenant.to_owned(),
        content_id,
        locator: format!("file://{locator}"),
        locator_type: "file".to_owned(),
        display_path: Some(format!("/{locator}")),
        filename: Some(locator),
        host: "host-a".to_owned(),
        produced_by: Some("scanner-1".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-1".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: format!("sidecar-{gen_num}"),
        asserted_generation: gen_num,
        tombstone_ref: if state == LocationState::Deleted {
            Some(format!("tomb-{gen_num}"))
        } else {
            None
        },
    }
}

fn make_manifest(ns: &str, tenant: &str, epoch: EpochKey, rows: &[VfsRow]) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: format!("snap-{}", epoch.generation),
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `export_snapshot` must be permutation-invariant (byte-identical Parquet
    /// output regardless of input row order) and round-trip through
    /// `read_snapshot` and `verify_snapshot`, while failing closed on tampering
    /// or missing `offline` linkage.
    #[test]
    fn prop_export_read_verify_roundtrip_and_tamper_guards(
        ns in token_strategy(),
        tenant in token_strategy(),
        gen_num in 1u64..=10_000u64,
        specs in prop::collection::vec(
            (
                token_strategy(),
                token_strategy(),
                0u64..=1_000_000u64,
                access_class_strategy(),
                location_state_strategy(),
            ),
            1..=8,
        ),
    ) {
        let mut rows: Vec<VfsRow> = specs
            .into_iter()
            .enumerate()
            .map(|(i, (cid, loc, obs, ac, st))| {
                make_row(
                    &ns,
                    &tenant,
                    format!("cid-{cid}"),
                    format!("loc-{i}-{loc}"),
                    obs,
                    ac,
                    st,
                    gen_num,
                )
            })
            .collect();
        let mut reversed = rows.clone();
        reversed.reverse();

        let epoch = EpochKey::snapshot(gen_num);
        let layout = Layout::new(&ns, &tenant);
        let manifest_no_offline = make_manifest(&ns, &tenant, epoch, &rows);

        let export_fwd = export_snapshot(&layout, &manifest_no_offline, &rows).unwrap();
        let export_rev = export_snapshot(&layout, &manifest_no_offline, &reversed).unwrap();

        prop_assert_eq!(&export_fwd.bytes, &export_rev.bytes);
        prop_assert_eq!(&export_fwd.digest, &export_rev.digest);
        prop_assert_eq!(export_fwd.digest, snapshot_digest(&export_fwd.bytes));
        prop_assert_eq!(export_fwd.rows, rows.len());

        // Missing offline linkage must fail closed with OfflineMissing.
        prop_assert!(matches!(
            verify_snapshot(&export_fwd.bytes, &manifest_no_offline),
            Err(SnapshotError::OfflineMissing)
        ));

        let mut manifest_linked = manifest_no_offline;
        manifest_linked.offline = Some(export_fwd.offline.clone());

        let verified = verify_snapshot(&export_fwd.bytes, &manifest_linked).unwrap();
        rows.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        prop_assert_eq!(&verified, &rows);

        let read_back = read_snapshot(&export_fwd.bytes).unwrap();
        prop_assert_eq!(read_back.len(), rows.len());
        let expected_gen = epoch.to_text();
        for sr in &read_back {
            prop_assert_eq!(sr.generation.as_str(), expected_gen.as_str());
        }

        // Single-byte flip in snapshot payload must trigger DigestMismatch.
        let mut tampered = export_fwd.bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        prop_assert!(matches!(
            verify_snapshot(&tampered, &manifest_linked),
            Err(SnapshotError::DigestMismatch { .. })
        ), "expected DigestMismatch");
    }

    /// `export_snapshot` must reject cross-scope rows with `ScopeMismatch` and
    /// mismatched row sets with `ProjectionMismatch`.
    #[test]
    fn prop_export_rejects_scope_and_projection_mismatch(
        ns in token_strategy(),
        tenant in token_strategy(),
        gen_num in 1u64..=1000u64,
    ) {
        let epoch = EpochKey::snapshot(gen_num);
        let layout = Layout::new(&ns, &tenant);
        let row_good = make_row(
            &ns,
            &tenant,
            "cid-a".to_owned(),
            "loc-a".to_owned(),
            10,
            AccessClass::Scope,
            LocationState::Fresh,
            gen_num,
        );
        let row_wrong_scope = make_row(
            &format!("{ns}-other"),
            &tenant,
            "cid-a".to_owned(),
            "loc-a".to_owned(),
            10,
            AccessClass::Scope,
            LocationState::Fresh,
            gen_num,
        );

        let manifest_wrong = make_manifest(&ns, &tenant, epoch, std::slice::from_ref(&row_wrong_scope));
        prop_assert!(matches!(
            export_snapshot(&layout, &manifest_wrong, std::slice::from_ref(&row_wrong_scope)),
            Err(SnapshotError::ScopeMismatch { .. })
        ), "expected ScopeMismatch");

        let manifest_empty = make_manifest(&ns, &tenant, epoch, &[]);
        prop_assert!(matches!(
            export_snapshot(&layout, &manifest_empty, std::slice::from_ref(&row_good)),
            Err(SnapshotError::ProjectionMismatch { .. })
        ), "expected ProjectionMismatch");
    }

    /// `orphan_scan` must exclude content with any `Fresh` location, classify
    /// all-`Deleted` as `OrphanClass::AllDeleted`, classify non-fresh with any
    /// `Stale`/`Unverified` as `OrphanClass::NoFresh`, and report exact
    /// `last_seen == max(observed_at)` and `location_rows`.
    #[test]
    fn prop_orphan_scan_classification_and_aggregation(
        ns in token_strategy(),
        tenant in token_strategy(),
        gen_num in 1u64..=1000u64,
        states in prop::collection::vec((location_state_strategy(), 0u64..=1_000_000u64), 1..=6),
    ) {
        let epoch = EpochKey::snapshot(gen_num);
        let gen_text = epoch.to_text();
        let mut snapshot_rows = Vec::with_capacity(states.len());
        let mut has_fresh = false;
        let mut all_deleted = true;
        let mut max_obs = 0u64;

        for (i, (st, obs)) in states.iter().copied().enumerate() {
            if st == LocationState::Fresh {
                has_fresh = true;
            }
            if st != LocationState::Deleted {
                all_deleted = false;
            }
            max_obs = max_obs.max(obs);
            snapshot_rows.push(SnapshotRow {
                row: make_row(
                    &ns,
                    &tenant,
                    "cid-target".to_owned(),
                    format!("loc-{i}"),
                    obs,
                    AccessClass::Scope,
                    st,
                    gen_num,
                ),
                generation: gen_text.clone(),
            });
        }

        let candidates = orphan_scan(&snapshot_rows, &ns, &tenant, &epoch);
        if has_fresh {
            prop_assert!(candidates.is_empty());
        } else {
            prop_assert_eq!(candidates.len(), 1);
            let cand = &candidates[0];
            prop_assert_eq!(cand.content_id.as_str(), "cid-target");
            prop_assert_eq!(cand.tenant_scope.as_str(), tenant.as_str());
            prop_assert_eq!(cand.last_seen, max_obs);
            prop_assert_eq!(cand.location_rows, states.len());
            if all_deleted {
                prop_assert_eq!(cand.class, OrphanClass::AllDeleted);
                prop_assert_eq!(cand.class.token(), "all-deleted");
            } else {
                prop_assert_eq!(cand.class, OrphanClass::NoFresh);
                prop_assert_eq!(cand.class.token(), "no-fresh");
            }
        }
    }
}
