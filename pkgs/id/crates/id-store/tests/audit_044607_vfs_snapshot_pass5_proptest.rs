//! Pass 5 property-based audit suite for `id_store::vfs_snapshot` (run `044607`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T04:46:07Z
//! - Local timestamp: 2026-12-30T22:46:07-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T04:46:07Z|2026-12-30T22:46:07-06:00`
//! - Refs: #18490

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};
use proptest::prelude::*;
use serde_json::{Map, Value as Json};

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn access_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn make_row(
    ns: &str,
    tenant: &str,
    content_id: String,
    locator: String,
    observed_at: u64,
    access_class: AccessClass,
    state: LocationState,
    asserted_generation: u64,
) -> VfsRow {
    VfsRow {
        namespace: ns.to_owned(),
        tenant_scope: tenant.to_owned(),
        content_id,
        locator,
        locator_type: "local-fs".to_owned(),
        display_path: Some("/docs/file.bin".to_owned()),
        filename: Some("file.bin".to_owned()),
        host: "node-044607".to_owned(),
        produced_by: Some("scanner".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-044607".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: "sidecar-0".to_owned(),
        asserted_generation,
        tombstone_ref: if state == LocationState::Deleted || state == LocationState::Stale {
            Some("tomb-0".to_owned())
        } else {
            None
        },
    }
}

fn make_manifest(ns: &str, tenant: &str, epoch: EpochKey, rows: &[VfsRow]) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: "snap-head-044607".to_owned(),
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
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_export_read_verify_roundtrip_is_byte_identical_and_order_independent(
        generation in 1u64..=500,
        entries in prop::collection::vec(
            ("[a-z0-9]{4,10}", "[a-z0-9]{4,10}", 1u64..=100_000, access_strategy(), state_strategy()),
            1..=6,
        ),
    ) {
        let ns = "ns-044607";
        let tenant = "tenant-a";
        let layout = Layout::new(ns, tenant);
        let epoch = EpochKey::snapshot(generation);

        let rows: Vec<VfsRow> = entries
            .into_iter()
            .enumerate()
            .map(|(i, (cid, loc, obs, ac, st))| {
                make_row(ns, tenant, cid, format!("{loc}-{i}"), obs, ac, st, generation)
            })
            .collect();
        let mut reversed = rows.clone();
        reversed.reverse();

        let mut manifest = make_manifest(ns, tenant, epoch, &rows);
        let exp_fwd = export_snapshot(&layout, &manifest, &rows).map_err(err_case)?;
        let exp_rev = export_snapshot(&layout, &manifest, &reversed).map_err(err_case)?;

        // Re-exporting permuted input rows produces byte-identical Parquet and identical digest.
        prop_assert_eq!(&exp_fwd.bytes, &exp_rev.bytes);
        prop_assert_eq!(&exp_fwd.digest, &snapshot_digest(&exp_fwd.bytes));
        prop_assert_eq!(exp_fwd.rows, rows.len());

        manifest.offline = Some(exp_fwd.offline.clone());
        let verified = verify_snapshot(&exp_fwd.bytes, &manifest).map_err(err_case)?;
        let read_back = read_snapshot(&exp_fwd.bytes).map_err(err_case)?;
        prop_assert_eq!(verified.len(), rows.len());
        prop_assert_eq!(read_back.len(), rows.len());

        let mut expected_sorted = rows;
        expected_sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        prop_assert_eq!(verified, expected_sorted);
        for sr in read_back {
            prop_assert_eq!(sr.generation, epoch.to_text());
        }
    }

    #[test]
    fn prop_export_rejects_projection_scope_and_i64_overflow(
        generation in 1u64..=100,
        overflow_delta in 1u64..=10_000,
    ) {
        let ns = "ns-bound";
        let tenant = "tenant-bound";
        let layout = Layout::new(ns, tenant);
        let epoch = EpochKey::snapshot(generation);

        let good = make_row(
            ns,
            tenant,
            "cid-1".to_owned(),
            "loc-1".to_owned(),
            42,
            AccessClass::Scope,
            LocationState::Fresh,
            generation,
        );

        // Projection mismatch when manifest expects empty rows.
        let empty_manifest = make_manifest(ns, tenant, epoch, &[]);
        let projection_mismatch = matches!(
            export_snapshot(&layout, &empty_manifest, std::slice::from_ref(&good)),
            Err(SnapshotError::ProjectionMismatch { .. })
        );
        prop_assert!(projection_mismatch);

        // Scope mismatch when row belongs to another tenant.
        let foreign = make_row(
            ns,
            "tenant-other",
            "cid-1".to_owned(),
            "loc-1".to_owned(),
            42,
            AccessClass::Scope,
            LocationState::Fresh,
            generation,
        );
        let foreign_manifest = make_manifest(ns, tenant, epoch, std::slice::from_ref(&foreign));
        let scope_mismatch = matches!(
            export_snapshot(&layout, &foreign_manifest, &[foreign]),
            Err(SnapshotError::ScopeMismatch { .. })
        );
        prop_assert!(scope_mismatch);

        // observed_at > i64::MAX must fail cleanly with Column { column: "observed_at" }.
        let huge_obs = (i64::MAX as u64).saturating_add(overflow_delta);
        let bad_obs_row = make_row(
            ns,
            tenant,
            "cid-1".to_owned(),
            "loc-1".to_owned(),
            huge_obs,
            AccessClass::Scope,
            LocationState::Fresh,
            generation,
        );
        let obs_manifest = make_manifest(ns, tenant, epoch, std::slice::from_ref(&bad_obs_row));
        let column_mismatch = matches!(
            export_snapshot(&layout, &obs_manifest, &[bad_obs_row]),
            Err(SnapshotError::Column { column: "observed_at", .. })
        );
        prop_assert!(column_mismatch);
    }

    #[test]
    fn prop_verify_snapshot_rejects_missing_offline_tampered_bytes_and_wrong_object(
        generation in 1u64..=200,
        flip_pos in 0usize..=64,
    ) {
        let ns = "ns-verify";
        let tenant = "tenant-v";
        let layout = Layout::new(ns, tenant);
        let epoch = EpochKey::snapshot(generation);
        let row = make_row(
            ns,
            tenant,
            "cid-v".to_owned(),
            "loc-v".to_owned(),
            100,
            AccessClass::Public,
            LocationState::Fresh,
            generation,
        );
        let mut manifest = make_manifest(ns, tenant, epoch, std::slice::from_ref(&row));
        let exported = export_snapshot(&layout, &manifest, &[row]).map_err(err_case)?;

        // Missing offline linkage fails with OfflineMissing.
        prop_assert!(matches!(
            verify_snapshot(&exported.bytes, &manifest),
            Err(SnapshotError::OfflineMissing)
        ));

        // Tampering any byte fails with DigestMismatch.
        manifest.offline = Some(exported.offline.clone());
        let mut tampered = exported.bytes.clone();
        let idx = flip_pos % tampered.len();
        tampered[idx] ^= 0xff;
        let digest_mismatch = matches!(
            verify_snapshot(&tampered, &manifest),
            Err(SnapshotError::DigestMismatch { .. })
        );
        prop_assert!(digest_mismatch);

        // Wrong object key fails with ObjectMismatch.
        let mut bad_obj = Map::new();
        bad_obj.insert("object".to_owned(), Json::from("wrong/key.parquet"));
        bad_obj.insert("rows".to_owned(), Json::from(exported.rows));
        bad_obj.insert("digest".to_owned(), Json::from(exported.digest.clone()));
        manifest.offline = Some(Json::Object(bad_obj));
        let object_mismatch = matches!(
            verify_snapshot(&exported.bytes, &manifest),
            Err(SnapshotError::ObjectMismatch { .. })
        );
        prop_assert!(object_mismatch);

        // Wrong offline.rows fails with RowCountMismatch.
        let mut bad_rows = Map::new();
        bad_rows.insert("object".to_owned(), Json::from(exported.object));
        bad_rows.insert("rows".to_owned(), Json::from(exported.rows + 1));
        bad_rows.insert("digest".to_owned(), Json::from(exported.digest));
        manifest.offline = Some(Json::Object(bad_rows));
        let row_count_mismatch = matches!(
            verify_snapshot(&exported.bytes, &manifest),
            Err(SnapshotError::RowCountMismatch { what: "offline.rows", .. })
        );
        prop_assert!(row_count_mismatch);
    }

    #[test]
    fn prop_orphan_scan_classifies_all_deleted_no_fresh_and_excludes_fresh(
        t1 in 1u64..=10_000,
        t2 in 1u64..=10_000,
        t3 in 1u64..=10_000,
    ) {
        let ns = "ns-orphan";
        let tenant = "tenant-o";
        let epoch = EpochKey::snapshot(5);
        let other_epoch = EpochKey::snapshot(6);
        let gen_text = epoch.to_text();

        let rows = vec![
            // c-all-deleted: two Deleted locations -> AllDeleted, last_seen = max(t1, t2)
            SnapshotRow {
                row: make_row(ns, tenant, "c-all-deleted".to_owned(), "l1".to_owned(), t1, AccessClass::Scope, LocationState::Deleted, 5),
                generation: gen_text.clone(),
            },
            SnapshotRow {
                row: make_row(ns, tenant, "c-all-deleted".to_owned(), "l2".to_owned(), t2, AccessClass::Scope, LocationState::Deleted, 5),
                generation: gen_text.clone(),
            },
            // c-no-fresh: Deleted + Stale -> NoFresh, last_seen = max(t2, t3)
            SnapshotRow {
                row: make_row(ns, tenant, "c-no-fresh".to_owned(), "l3".to_owned(), t2, AccessClass::Scope, LocationState::Deleted, 5),
                generation: gen_text.clone(),
            },
            SnapshotRow {
                row: make_row(ns, tenant, "c-no-fresh".to_owned(), "l4".to_owned(), t3, AccessClass::Scope, LocationState::Stale, 5),
                generation: gen_text.clone(),
            },
            // c-has-fresh: Deleted + Fresh -> excluded
            SnapshotRow {
                row: make_row(ns, tenant, "c-has-fresh".to_owned(), "l5".to_owned(), t1, AccessClass::Scope, LocationState::Deleted, 5),
                generation: gen_text.clone(),
            },
            SnapshotRow {
                row: make_row(ns, tenant, "c-has-fresh".to_owned(), "l6".to_owned(), t3, AccessClass::Scope, LocationState::Fresh, 5),
                generation: gen_text.clone(),
            },
            // Foreign generation row -> ignored
            SnapshotRow {
                row: make_row(ns, tenant, "c-other-epoch".to_owned(), "l7".to_owned(), t3, AccessClass::Scope, LocationState::Deleted, 6),
                generation: other_epoch.to_text(),
            },
        ];

        let candidates = orphan_scan(&rows, ns, tenant, &epoch);
        prop_assert_eq!(candidates.len(), 2);
        prop_assert_eq!(&candidates[0].content_id, "c-all-deleted");
        prop_assert_eq!(candidates[0].class, OrphanClass::AllDeleted);
        prop_assert_eq!(candidates[0].class.token(), "all-deleted");
        prop_assert_eq!(candidates[0].location_rows, 2);
        prop_assert_eq!(candidates[0].last_seen, t1.max(t2));

        prop_assert_eq!(&candidates[1].content_id, "c-no-fresh");
        prop_assert_eq!(candidates[1].class, OrphanClass::NoFresh);
        prop_assert_eq!(candidates[1].class.token(), "no-fresh");
        prop_assert_eq!(candidates[1].location_rows, 2);
        prop_assert_eq!(candidates[1].last_seen, t2.max(t3));
    }
}
