//! Pass-3 property-based audit tests for `id_store::vfs_snapshot`
//! (Refs #14180, #18490).
//!
//! Validates:
//! - Permutation-invariant, byte-identical Parquet output from `export_snapshot`,
//!   exact `snapshot_digest` matching, lossless `read_snapshot` generation
//!   tagging, and `verify_snapshot` round-trip fidelity.
//! - Fail-closed `verify_snapshot` guards: `OfflineMissing`, `DigestMismatch`
//!   under single-byte tampering, and `ProjectionMismatch` on a tampered projection digest and
//!   `RowCountMismatch` on tampered row counts.
//! - `orphan_scan` partition invariants: strict scope/generation filtering,
//!   exclusion of any content with a `Fresh` location, `AllDeleted` vs.
//!   `NoFresh` classification, exact `last_seen` (`max(observed_at)`) and
//!   `location_rows` counts, and lexicographic sorting by `content_id`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};
use proptest::prelude::*;

fn token_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z0-9][a-z0-9._-]{0,14}")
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

#[allow(clippy::too_many_arguments)]
fn make_row(
    ns: &str,
    tenant: &str,
    content_id: String,
    locator: String,
    observed_at: u64,
    access_class: AccessClass,
    state: LocationState,
    generation_num: u64,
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
        produced_by: Some("scanner-pass3".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-pass3".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: format!("sidecar-{generation_num}"),
        asserted_generation: generation_num,
        tombstone_ref: if state == LocationState::Deleted {
            Some(format!("tomb-{generation_num}"))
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

    /// `export_snapshot` must produce byte-identical Parquet output regardless
    /// of input row ordering, agree with `snapshot_digest`, tag every decoded
    /// `SnapshotRow` with the epoch key, and round-trip cleanly through
    /// `verify_snapshot`.
    #[test]
    fn prop_export_snapshot_permutation_invariance_and_verify_roundtrip(
        ns in token_strategy(),
        tenant in token_strategy(),
        generation_num in 1u64..=5_000u64,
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
        let rows: Vec<VfsRow> = specs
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
                    generation_num,
                )
            })
            .collect();

        let mut reversed = rows.clone();
        reversed.reverse();

        let epoch = EpochKey::snapshot(generation_num);
        let layout = Layout::new(&ns, &tenant);
        let manifest_fwd = make_manifest(&ns, &tenant, epoch, &rows);
        let manifest_rev = make_manifest(&ns, &tenant, epoch, &reversed);

        let exp_fwd = export_snapshot(&layout, &manifest_fwd, &rows).unwrap();
        let exp_rev = export_snapshot(&layout, &manifest_rev, &reversed).unwrap();

        assert_eq!(exp_fwd.bytes, exp_rev.bytes);
        assert_eq!(exp_fwd.digest, exp_rev.digest);
        assert_eq!(exp_fwd.digest, snapshot_digest(&exp_fwd.bytes));
        assert_eq!(exp_fwd.rows, rows.len());

        let decoded = read_snapshot(&exp_fwd.bytes).unwrap();
        assert_eq!(decoded.len(), rows.len());
        let expected_gen = epoch.to_text();
        for item in &decoded {
            assert_eq!(item.generation, expected_gen);
        }

        let mut linked_manifest = manifest_fwd;
        linked_manifest.offline = Some(exp_fwd.offline.clone());
        let verified = verify_snapshot(&exp_fwd.bytes, &linked_manifest).unwrap();
        assert_eq!(verified.len(), rows.len());
    }

    /// `verify_snapshot` must fail closed on missing `offline` linkage,
    /// single-byte payload tampering, and mismatched projection row counts.
    #[test]
    fn prop_verify_snapshot_fail_closed_on_missing_offline_tamper_and_projection_mismatch(
        ns in token_strategy(),
        tenant in token_strategy(),
        generation_num in 1u64..=5_000u64,
        flip_idx in 0usize..=10_000usize,
    ) {
        let rows = vec![make_row(
            &ns,
            &tenant,
            "cid-alpha".to_owned(),
            "loc-alpha".to_owned(),
            42,
            AccessClass::Scope,
            LocationState::Fresh,
            generation_num,
        )];
        let epoch = EpochKey::snapshot(generation_num);
        let layout = Layout::new(&ns, &tenant);
        let manifest = make_manifest(&ns, &tenant, epoch, &rows);
        let exported = export_snapshot(&layout, &manifest, &rows).unwrap();

        // Missing offline linkage -> OfflineMissing.
        let err_missing = verify_snapshot(&exported.bytes, &manifest).unwrap_err();
        assert!(matches!(err_missing, SnapshotError::OfflineMissing));

        // Single-byte flip -> DigestMismatch.
        let mut linked = manifest.clone();
        linked.offline = Some(exported.offline.clone());
        let mut tampered = exported.bytes.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 0xFF;
        let err_tamper = verify_snapshot(&tampered, &linked).unwrap_err();
        assert!(matches!(err_tamper, SnapshotError::DigestMismatch { .. }));

        // Tampered projection row count -> RowCountMismatch:
        // verify_snapshot checks the count before the full summary
        // (vfs_snapshot.rs verify_snapshot, projection.rows check).
        let mut bad_count = linked.clone();
        bad_count.projection.rows = bad_count.projection.rows.saturating_add(1);
        let err_count = verify_snapshot(&exported.bytes, &bad_count).unwrap_err();
        assert!(matches!(
            err_count,
            SnapshotError::RowCountMismatch { .. }
        ));

        // Tampered projection digest -> ProjectionMismatch.
        let mut bad_proj = linked;
        bad_proj.projection.digest = "sha256:tampered".to_owned();
        let err_proj = verify_snapshot(&exported.bytes, &bad_proj).unwrap_err();
        assert!(matches!(err_proj, SnapshotError::ProjectionMismatch { .. }));
    }

    /// `orphan_scan` must filter strictly by `(namespace, tenant_scope,
    /// generation)`, exclude content with any `Fresh` location, classify
    /// all-`Deleted` as `AllDeleted` and mixed/non-fresh as `NoFresh`, compute
    /// exact `last_seen` and `location_rows`, and sort output by `content_id`.
    #[test]
    fn prop_orphan_scan_partition_last_seen_and_class_invariants(
        ns in token_strategy(),
        tenant in token_strategy(),
        generation_num in 1u64..=1_000u64,
        entries in prop::collection::vec(
            (
                0u8..=6u8,
                0u64..=100_000u64,
                location_state_strategy(),
                any::<bool>(),
            ),
            1..=16,
        ),
    ) {
        let epoch = EpochKey::snapshot(generation_num);
        let gen_str = epoch.to_text();
        let other_gen_str = EpochKey::snapshot(generation_num + 1).to_text();

        let mut snap_rows = Vec::new();
        let mut model: BTreeMap<String, Vec<(u64, LocationState)>> = BTreeMap::new();

        for (i, (cid_bucket, obs, st, in_target_scope)) in entries.into_iter().enumerate() {
            let cid = format!("cid-{cid_bucket:02}");
            let row_ns = if in_target_scope { ns.as_str() } else { "other-ns" };
            let row_gen = if in_target_scope {
                gen_str.clone()
            } else {
                other_gen_str.clone()
            };
            let row = make_row(
                row_ns,
                &tenant,
                cid.clone(),
                format!("loc-{i}"),
                obs,
                AccessClass::Scope,
                st,
                generation_num,
            );
            snap_rows.push(SnapshotRow {
                row,
                generation: row_gen,
            });
            if in_target_scope {
                model.entry(cid).or_default().push((obs, st));
            }
        }

        let candidates = orphan_scan(&snap_rows, &ns, &tenant, &epoch);

        // Build oracle from model.
        let mut expected = Vec::new();
        for (cid, locs) in model {
            if locs.iter().any(|(_, st)| *st == LocationState::Fresh) {
                continue;
            }
            let last_seen = locs.iter().map(|(obs, _)| *obs).max().unwrap_or(0);
            let all_deleted = locs.iter().all(|(_, st)| *st == LocationState::Deleted);
            let class = if all_deleted {
                OrphanClass::AllDeleted
            } else {
                OrphanClass::NoFresh
            };
            expected.push((cid, last_seen, locs.len(), class));
        }

        assert_eq!(candidates.len(), expected.len());
        for (got, (exp_cid, exp_last, exp_count, exp_class)) in
            candidates.iter().zip(expected.iter())
        {
            assert_eq!(got.content_id, *exp_cid);
            assert_eq!(got.tenant_scope, tenant);
            assert_eq!(got.last_seen, *exp_last);
            assert_eq!(got.location_rows, *exp_count);
            assert_eq!(got.class, *exp_class);
            // Production tokens are hyphenated
            // (vfs_snapshot.rs OrphanClass::token).
            let expected_tok = match exp_class {
                OrphanClass::AllDeleted => "all-deleted",
                OrphanClass::NoFresh => "no-fresh",
            };
            assert_eq!(got.class.token(), expected_tok);
        }
    }
}
