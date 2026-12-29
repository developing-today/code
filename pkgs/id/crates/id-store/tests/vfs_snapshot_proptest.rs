#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::vfs_snapshot` export, verification,
//! error handling, and orphan-scan classification invariants
//! (H4 #14180, #18490, #20420, #4405).
//!
//! ABI drift-audit note: pure-Rust property-based test exercising
//! `pkgs/id/crates/id-store/src/vfs_snapshot.rs` with zero FFI exports or host shims.
//! Canonical Roc/WASM host ABI contracts live in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`
//! (Refs #20792, Refs #20785).

use std::collections::BTreeMap;

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};

const NS: &str = "atlas-prop";
const TENANT: &str = "tenant:prop-scope";
const SIGNER: &str = "signer:prop-test";

fn arb_location_state() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn arb_opt_text() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-z0-9._/-]{0,24}")
}

fn arb_epoch_key() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        (0u64..10_000).prop_map(EpochKey::snapshot),
        (0u64..10_000, 0u64..10_000).prop_map(|(b, s)| EpochKey::tombstone(b, s)),
    ]
}

#[allow(clippy::too_many_arguments)]
fn make_row(
    namespace: &str,
    tenant_scope: &str,
    content_id: String,
    locator: String,
    display_path: Option<String>,
    filename: Option<String>,
    produced_by: Option<String>,
    archive_member: Option<String>,
    observed_at: u64,
    state: LocationState,
    occurrence_ref: Option<String>,
    source_version_ref: Option<String>,
    metadata_artifact_id: Option<String>,
    asserted_generation: u64,
    tombstone_ref: Option<String>,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id,
        locator,
        locator_type: "local".to_owned(),
        display_path,
        filename,
        host: "host-prop".to_owned(),
        produced_by,
        archive_member,
        observed_at,
        access_class: AccessClass::Public,
        state,
        occurrence_ref,
        source_version_ref,
        signer: SIGNER.to_owned(),
        metadata_artifact_id,
        sidecar_ref: "sha256:sidecar-prop".to_owned(),
        asserted_generation,
        tombstone_ref,
    }
}

fn make_manifest(
    namespace: &str,
    tenant_scope: &str,
    epoch: EpochKey,
    rows: &[VfsRow],
) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: "sha256:head-prop".to_owned(),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        },
        epoch,
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        offline: None,
        previous: None,
        projection: projection_digest(rows),
        records: Vec::new(),
    }
}

proptest! {
    #[test]
    fn snapshot_digest_is_deterministic_prefixed_sha256_hex(
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let d1 = snapshot_digest(&bytes);
        let d2 = snapshot_digest(&bytes);
        prop_assert_eq!(&d1, &d2);
        prop_assert!(d1.starts_with("sha256:"));
        let hex_part = &d1["sha256:".len()..];
        prop_assert_eq!(hex_part.len(), 64);
        prop_assert!(hex_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        if !bytes.is_empty() {
            let mut flipped = bytes;
            flipped[0] ^= 0x01;
            prop_assert_ne!(d1, snapshot_digest(&flipped));
        }
    }

    #[test]
    fn export_read_verify_round_trip_preserves_rows_and_optional_fields(
        epoch in arb_epoch_key(),
        specs in prop::collection::vec(
            (
                arb_location_state(),
                0u64..=(i64::MAX as u64),
                0u64..=(i64::MAX as u64),
                arb_opt_text(),
                arb_opt_text(),
                arb_opt_text(),
                arb_opt_text(),
            ),
            0..=8,
        ),
    ) {
        let rows: Vec<VfsRow> = specs
            .into_iter()
            .enumerate()
            .map(|(i, (state, obs, generation, disp, fname, prod, tomb))| {
                make_row(
                    NS,
                    TENANT,
                    format!("cid-{i:02}"),
                    format!("loc-{i:02}"),
                    disp,
                    fname,
                    prod,
                    None,
                    obs,
                    state,
                    None,
                    None,
                    None,
                    generation,
                    tomb,
                )
            })
            .collect();

        let layout = Layout::new(NS, TENANT);
        let manifest = make_manifest(NS, TENANT, epoch, &rows);
        let export = export_snapshot(&layout, &manifest, &rows).unwrap();
        let export_again = export_snapshot(&layout, &manifest, &rows).unwrap();

        prop_assert_eq!(&export.bytes, &export_again.bytes);
        prop_assert_eq!(export.rows, rows.len());
        prop_assert_eq!(&export.digest, &snapshot_digest(&export.bytes));
        prop_assert_eq!(&export.object, &layout.snapshot_object_key(epoch));

        let mut linked = manifest.clone();
        linked.offline = Some(export.offline.clone());
        let verified = verify_snapshot(&export.bytes, &linked).unwrap();

        let mut expected = rows;
        expected.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        prop_assert_eq!(verified, expected);
    }

    #[test]
    fn export_rejects_u64_fields_exceeding_i64_max(
        overflow_obs in ((i64::MAX as u64) + 1)..=u64::MAX,
        overflow_gen in ((i64::MAX as u64) + 1)..=u64::MAX,
    ) {
        let layout = Layout::new(NS, TENANT);
        let epoch = EpochKey::snapshot(1);

        let bad_obs_rows = vec![make_row(
            NS,
            TENANT,
            "cid-obs".to_owned(),
            "loc-obs".to_owned(),
            None,
            None,
            None,
            None,
            overflow_obs,
            LocationState::Fresh,
            None,
            None,
            None,
            0,
            None,
        )];
        let obs_manifest = make_manifest(NS, TENANT, epoch, &bad_obs_rows);
        match export_snapshot(&layout, &obs_manifest, &bad_obs_rows) {
            Err(SnapshotError::Column { column, .. }) => prop_assert_eq!(column, "observed_at"),
            other => prop_assert!(false, "expected Column error for observed_at, got {other:?}"),
        }

        let bad_gen_rows = vec![make_row(
            NS,
            TENANT,
            "cid-gen".to_owned(),
            "loc-gen".to_owned(),
            None,
            None,
            None,
            None,
            1_000,
            LocationState::Fresh,
            None,
            None,
            None,
            overflow_gen,
            None,
        )];
        let gen_manifest = make_manifest(NS, TENANT, epoch, &bad_gen_rows);
        match export_snapshot(&layout, &gen_manifest, &bad_gen_rows) {
            Err(SnapshotError::Column { column, .. }) => {
                prop_assert_eq!(column, "asserted_generation");
            }
            other => prop_assert!(
                false,
                "expected Column error for asserted_generation, got {other:?}"
            ),
        }
    }

    #[test]
    fn verify_snapshot_rejects_malformed_offline_linkage_and_wrong_row_counts(
        wrong_delta in 1u64..1_000,
        bad_kind in 0u8..5,
    ) {
        let layout = Layout::new(NS, TENANT);
        let epoch = EpochKey::snapshot(2);
        let rows = vec![make_row(
            NS,
            TENANT,
            "cid-0".to_owned(),
            "loc-0".to_owned(),
            None,
            None,
            None,
            None,
            42,
            LocationState::Fresh,
            None,
            None,
            None,
            2,
            None,
        )];
        let manifest = make_manifest(NS, TENANT, epoch, &rows);
        let export = export_snapshot(&layout, &manifest, &rows).unwrap();

        // Missing or non-object offline linkage must return OfflineField without panicking.
        let mut bad_manifest = manifest.clone();
        bad_manifest.offline = Some(match bad_kind {
            0 => Json::Null,
            1 => Json::Bool(true),
            2 => json!(123),
            3 => json!("not-an-object"),
            _ => json!([]),
        });
        match verify_snapshot(&export.bytes, &bad_manifest) {
            Err(SnapshotError::OfflineField { field }) => prop_assert_eq!(field, "object"),
            other => prop_assert!(false, "expected OfflineField(object), got {other:?}"),
        }

        // Wrong offline.rows with matching digest must return RowCountMismatch("offline.rows").
        let mut count_manifest = manifest.clone();
        count_manifest.offline = Some(json!({
            "object": export.object,
            "rows": (rows.len() as u64).saturating_add(wrong_delta),
            "digest": export.digest,
        }));
        match verify_snapshot(&export.bytes, &count_manifest) {
            Err(SnapshotError::RowCountMismatch { what, actual, .. }) => {
                prop_assert_eq!(what, "offline.rows");
                prop_assert_eq!(actual, rows.len());
            }
            other => prop_assert!(false, "expected RowCountMismatch(offline.rows), got {other:?}"),
        }

        // Wrong offline.object with matching digest and row count must return ObjectMismatch.
        let mut obj_manifest = manifest;
        obj_manifest.offline = Some(json!({
            "object": "vfs-snapshots/wrong/object.parquet",
            "rows": rows.len() as u64,
            "digest": export.digest,
        }));
        prop_assert!(
            matches!(
                verify_snapshot(&export.bytes, &obj_manifest),
                Err(SnapshotError::ObjectMismatch { .. })
            ),
            "expected ObjectMismatch"
        );
    }

    #[test]
    fn read_snapshot_rejects_arbitrary_non_parquet_bytes(
        garbage in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        // Random short byte slices without valid Parquet magic/footer must error cleanly.
        let result = read_snapshot(&garbage);
        prop_assert!(result.is_err());
    }

    #[test]
    fn orphan_scan_classifies_multi_location_contents_and_filters_scope(
        epoch in arb_epoch_key(),
        groups in prop::collection::vec(
            prop::collection::vec((arb_location_state(), 0u64..10_000_000), 1..=5),
            0..=8,
        ),
    ) {
        let gen_text = epoch.to_text();
        let other_epoch = EpochKey::snapshot(epoch.generation.wrapping_add(1));
        let mut snapshot_rows = Vec::new();
        let mut expected: BTreeMap<String, (OrphanClass, u64, usize)> = BTreeMap::new();

        for (cid_idx, locs) in groups.iter().enumerate() {
            let cid = format!("content-{cid_idx:02}");
            for (loc_idx, (state, obs)) in locs.iter().enumerate() {
                snapshot_rows.push(SnapshotRow {
                    row: make_row(
                        NS,
                        TENANT,
                        cid.clone(),
                        format!("loc-{cid_idx:02}-{loc_idx:02}"),
                        None,
                        None,
                        None,
                        None,
                        *obs,
                        *state,
                        None,
                        None,
                        None,
                        epoch.generation,
                        None,
                    ),
                    generation: gen_text.clone(),
                });
            }

            let has_fresh = locs.iter().any(|(s, _)| *s == LocationState::Fresh);
            if !has_fresh {
                let all_deleted = locs.iter().all(|(s, _)| *s == LocationState::Deleted);
                let class = if all_deleted {
                    OrphanClass::AllDeleted
                } else {
                    OrphanClass::NoFresh
                };
                let max_obs = locs.iter().map(|(_, o)| *o).max().unwrap_or(0);
                expected.insert(cid, (class, max_obs, locs.len()));
            }
        }

        // Inject out-of-scope and out-of-generation distractor rows that must be ignored.
        snapshot_rows.push(SnapshotRow {
            row: make_row(
                "other-ns",
                TENANT,
                "distractor-ns".to_owned(),
                "loc-d1".to_owned(),
                None,
                None,
                None,
                None,
                999,
                LocationState::Deleted,
                None,
                None,
                None,
                0,
                None,
            ),
            generation: gen_text.clone(),
        });
        snapshot_rows.push(SnapshotRow {
            row: make_row(
                NS,
                "other-tenant",
                "distractor-tenant".to_owned(),
                "loc-d2".to_owned(),
                None,
                None,
                None,
                None,
                999,
                LocationState::Deleted,
                None,
                None,
                None,
                0,
                None,
            ),
            generation: gen_text,
        });
        snapshot_rows.push(SnapshotRow {
            row: make_row(
                NS,
                TENANT,
                "distractor-gen".to_owned(),
                "loc-d3".to_owned(),
                None,
                None,
                None,
                None,
                999,
                LocationState::Deleted,
                None,
                None,
                None,
                0,
                None,
            ),
            generation: other_epoch.to_text(),
        });

        let candidates = orphan_scan(&snapshot_rows, NS, TENANT, &epoch);
        prop_assert_eq!(candidates.len(), expected.len());

        for (cand, (exp_cid, (exp_class, exp_last_seen, exp_rows))) in
            candidates.iter().zip(expected.iter())
        {
            prop_assert_eq!(&cand.content_id, exp_cid);
            prop_assert_eq!(&cand.tenant_scope, TENANT);
            prop_assert_eq!(cand.class, *exp_class);
            prop_assert_eq!(cand.last_seen, *exp_last_seen);
            prop_assert_eq!(cand.location_rows, *exp_rows);
            let expected_token = match exp_class {
                OrphanClass::AllDeleted => "all-deleted",
                OrphanClass::NoFresh => "no-fresh",
            };
            prop_assert_eq!(cand.class.token(), expected_token);
        }
    }
}
