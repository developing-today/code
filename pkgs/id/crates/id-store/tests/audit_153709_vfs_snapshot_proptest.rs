//! Property-based tests for `id_store::vfs_snapshot` (issues #14180, #18490).
//!
//! Complements `tests/vfs_snapshot.rs` by exercising `snapshot_digest`
//! formatting and sensitivity, `export_snapshot` input-order permutation
//! invariance, `i64` column-bound and scope-mismatch rejections,
//! `verify_snapshot` linkage failure paths (`OfflineMissing`, `OfflineField`,
//! `DigestMismatch`, `RowCountMismatch`, `ObjectMismatch`,
//! `GenerationMismatch`), and multi-location `orphan_scan` grouping and
//! scope/generation isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use serde_json::{Map, Value as Json};

use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, SnapshotRow, export_snapshot, orphan_scan, read_snapshot,
    snapshot_digest, verify_snapshot,
};

fn state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn access_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn make_row(
    namespace: &str,
    tenant_scope: &str,
    content_id: &str,
    locator: &str,
    observed_at: u64,
    access_class: AccessClass,
    state: LocationState,
    asserted_generation: u64,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id: content_id.to_owned(),
        locator: locator.to_owned(),
        locator_type: "local".to_owned(),
        display_path: Some(format!("/vault/{locator}")),
        filename: Some("item.bin".to_owned()),
        host: "node-a".to_owned(),
        produced_by: None,
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-a".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: "sha256:sidecar".to_owned(),
        asserted_generation,
        tombstone_ref: None,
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
            head_snapshot_id: "sha256:head".to_owned(),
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn snapshot_digest_is_prefixed_hex_and_bit_sensitive(
        bytes in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<usize>(),
    ) {
        let d1 = snapshot_digest(&bytes);
        prop_assert!(d1.starts_with("sha256:"));
        let hex_part = &d1["sha256:".len()..];
        prop_assert_eq!(hex_part.len(), 64);
        prop_assert!(hex_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(snapshot_digest(&bytes), d1.clone());

        let mut flipped = bytes;
        let idx = flip_idx % flipped.len();
        flipped[idx] ^= 0x01;
        prop_assert_ne!(snapshot_digest(&flipped), d1);
    }

    #[test]
    fn export_is_permutation_invariant_and_verify_enforces_linkage(
        rows_spec in prop::collection::vec(
            (
                "[a-z0-9]{1,6}",
                "[a-z0-9]{1,8}",
                0_u64..10_000_000_u64,
                access_strategy(),
                state_strategy(),
                0_u64..1_000_u64,
            ),
            1..=10,
        ),
        epoch_gen in 0_u64..100_u64,
    ) {
        let ns = "ns-audit";
        let tenant = "tenant-audit";
        let epoch = EpochKey::snapshot(epoch_gen);
        let rows: Vec<VfsRow> = rows_spec
            .into_iter()
            .enumerate()
            .map(|(i, (cid, loc, obs, acc, st, agen))| {
                make_row(
                    ns,
                    tenant,
                    &format!("c-{cid}"),
                    &format!("loc-{i:02}-{loc}"),
                    obs,
                    acc,
                    st,
                    agen,
                )
            })
            .collect();
        let reversed: Vec<VfsRow> = rows.iter().rev().cloned().collect();

        let layout = Layout::new(ns, tenant);
        let manifest = make_manifest(ns, tenant, epoch, &rows);
        let exp_fwd = export_snapshot(&layout, &manifest, &rows).unwrap();
        let exp_rev = export_snapshot(&layout, &manifest, &reversed).unwrap();

        prop_assert_eq!(&exp_fwd.bytes, &exp_rev.bytes);
        prop_assert_eq!(&exp_fwd.digest, &exp_rev.digest);
        prop_assert_eq!(exp_fwd.rows, rows.len());

        // Linked manifest verifies cleanly.
        let mut linked = manifest.clone();
        linked.offline = Some(exp_fwd.offline.clone());
        let verified = verify_snapshot(&exp_fwd.bytes, &linked).unwrap();
        let mut expected_sorted = rows.clone();
        expected_sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        prop_assert_eq!(verified, expected_sorted);

        // Missing offline linkage fails with OfflineMissing.
        prop_assert!(matches!(
            verify_snapshot(&exp_fwd.bytes, &manifest),
            Err(SnapshotError::OfflineMissing)
        ));

        // Missing required linkage field fails with OfflineField.
        for missing_field in ["object", "rows", "digest"] {
            let mut bad_offline = exp_fwd.offline.as_object().unwrap().clone();
            bad_offline.remove(missing_field);
            let mut bad_manifest = linked.clone();
            bad_manifest.offline = Some(Json::Object(bad_offline));
            prop_assert!(matches!(
                verify_snapshot(&exp_fwd.bytes, &bad_manifest),
                Err(SnapshotError::OfflineField { field }) if field == missing_field
            ), "expected the asserted condition to hold");
        }

        // Wrong offline.rows fails with RowCountMismatch.
        let mut bad_rows_offline = exp_fwd.offline.as_object().unwrap().clone();
        bad_rows_offline.insert("rows".to_owned(), Json::from(rows.len() + 1));
        let mut bad_rows_manifest = linked.clone();
        bad_rows_manifest.offline = Some(Json::Object(bad_rows_offline));
        prop_assert!(matches!(
            verify_snapshot(&exp_fwd.bytes, &bad_rows_manifest),
            Err(SnapshotError::RowCountMismatch { what: "offline.rows", .. })
        ), "expected the asserted condition to hold");

        // Wrong offline.object fails with ObjectMismatch.
        let mut bad_obj_offline = exp_fwd.offline.as_object().unwrap().clone();
        bad_obj_offline.insert("object".to_owned(), Json::from("wrong/object.parquet"));
        let mut bad_obj_manifest = linked.clone();
        bad_obj_manifest.offline = Some(Json::Object(bad_obj_offline));
        prop_assert!(matches!(
            verify_snapshot(&exp_fwd.bytes, &bad_obj_manifest),
            Err(SnapshotError::ObjectMismatch { .. })
        ), "expected the asserted condition to hold");

        // Different manifest epoch fails with GenerationMismatch (even when object matches).
        let other_epoch = EpochKey::snapshot(epoch_gen.saturating_add(1));
        let mut gen_offline = Map::new();
        gen_offline.insert(
            "object".to_owned(),
            Json::from(layout.snapshot_object_key(other_epoch)),
        );
        gen_offline.insert("rows".to_owned(), Json::from(rows.len()));
        gen_offline.insert("digest".to_owned(), Json::from(exp_fwd.digest.clone()));
        let mut gen_manifest = make_manifest(ns, tenant, other_epoch, &rows);
        gen_manifest.offline = Some(Json::Object(gen_offline));
        prop_assert!(matches!(
            verify_snapshot(&exp_fwd.bytes, &gen_manifest),
            Err(SnapshotError::GenerationMismatch { .. })
        ), "expected the asserted condition to hold");

        // 1-byte tamper fails with DigestMismatch.
        let mut tampered = exp_fwd.bytes.clone();
        let mid = tampered.len() / 2;
        tampered[mid] ^= 0xFF;
        prop_assert!(matches!(
            verify_snapshot(&tampered, &linked),
            Err(SnapshotError::DigestMismatch { .. })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn export_rejects_scope_mismatch_and_over_i64_columns(
        over_delta in 1_u64..=10_000_u64,
        use_observed in any::<bool>(),
    ) {
        let ns = "ns-a";
        let tenant = "tenant-a";
        let epoch = EpochKey::snapshot(1);
        let layout = Layout::new(ns, tenant);

        // Scope mismatch rejected.
        let foreign_row = make_row(
            "ns-other",
            tenant,
            "c1",
            "loc-1",
            100,
            AccessClass::Public,
            LocationState::Fresh,
            1,
        );
        let scope_manifest = make_manifest(ns, tenant, epoch, std::slice::from_ref(&foreign_row));
        prop_assert!(matches!(
            export_snapshot(&layout, &scope_manifest, std::slice::from_ref(&foreign_row)),
            Err(SnapshotError::ScopeMismatch { .. })
        ), "expected the asserted condition to hold");

        // Values above i64::MAX rejected with SnapshotError::Column.
        let too_big = (i64::MAX as u64).saturating_add(over_delta);
        let (obs, agen, expected_col) = if use_observed {
            (too_big, 1_u64, "observed_at")
        } else {
            (1_u64, too_big, "asserted_generation")
        };
        let bad_int_row = make_row(
            ns,
            tenant,
            "c2",
            "loc-2",
            obs,
            AccessClass::Scope,
            LocationState::Fresh,
            agen,
        );
        let col_manifest = make_manifest(ns, tenant, epoch, std::slice::from_ref(&bad_int_row));
        prop_assert!(matches!(
            export_snapshot(&layout, &col_manifest, std::slice::from_ref(&bad_int_row)),
            Err(SnapshotError::Column { column, .. }) if column == expected_col
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn orphan_scan_groups_multi_location_contents_and_filters_scope_and_generation(
        entries in prop::collection::vec(
            (
                0_u8..4_u8,
                state_strategy(),
                0_u64..100_000_u64,
                any::<bool>(),
            ),
            1..=20,
        ),
        epoch_gen in 0_u64..10_u64,
    ) {
        let ns = "ns-scan";
        let tenant = "tenant-scan";
        let target_epoch = EpochKey::snapshot(epoch_gen);
        let other_epoch = EpochKey::snapshot(epoch_gen.saturating_add(1));

        let mut snap_rows = Vec::new();
        let mut expected_groups: BTreeMap<String, Vec<(LocationState, u64)>> = BTreeMap::new();

        for (idx, (cid_num, state, obs, in_scope)) in entries.into_iter().enumerate() {
            let cid = format!("cid-{cid_num}");
            let (row_ns, row_gen) = if in_scope {
                (ns, target_epoch.to_text())
            } else {
                ("ns-other", other_epoch.to_text())
            };
            let row = make_row(
                row_ns,
                tenant,
                &cid,
                &format!("loc-{idx:03}"),
                obs,
                AccessClass::Public,
                state,
                epoch_gen,
            );
            if in_scope {
                expected_groups.entry(cid).or_default().push((state, obs));
            }
            snap_rows.push(SnapshotRow {
                row,
                generation: row_gen,
            });
        }

        let candidates = orphan_scan(&snap_rows, ns, tenant, &target_epoch);

        // Candidates are strictly sorted by content_id.
        for pair in candidates.windows(2) {
            prop_assert!(pair[0].content_id < pair[1].content_id);
        }

        let mut expected_count = 0_usize;
        for (cid, locs) in &expected_groups {
            let has_fresh = locs.iter().any(|(st, _)| *st == LocationState::Fresh);
            if has_fresh {
                prop_assert!(candidates.iter().all(|c| &c.content_id != cid));
                continue;
            }
            expected_count += 1;
            let cand = candidates.iter().find(|c| &c.content_id == cid).unwrap();
            let all_deleted = locs.iter().all(|(st, _)| *st == LocationState::Deleted);
            let expected_class = if all_deleted {
                OrphanClass::AllDeleted
            } else {
                OrphanClass::NoFresh
            };
            let expected_last = locs.iter().map(|(_, obs)| *obs).max().unwrap_or(0);
            prop_assert_eq!(cand.class, expected_class);
            prop_assert_eq!(cand.location_rows, locs.len());
            prop_assert_eq!(cand.last_seen, expected_last);
            prop_assert_eq!(&cand.tenant_scope, tenant);
        }
        prop_assert_eq!(candidates.len(), expected_count);

        // Also ensure read_snapshot rejects non-parquet garbage cleanly.
        prop_assert!(matches!(
            read_snapshot(b"not-a-parquet-file"),
            Err(SnapshotError::Parquet(_))
        ));
    }
}
