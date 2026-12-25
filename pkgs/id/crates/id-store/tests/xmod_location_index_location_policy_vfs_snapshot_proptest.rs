//! Cross-module property-based integration tests spanning `location_index`,
//! `location_policy`, and `vfs_snapshot`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationIndex, LocationState, LocationTombstoneV1, MAX_LABEL_BYTES, TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::sidecar_snapshot::SidecarEnvelopeV1;
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_projector::FoldRecord;
use id_store::vfs_rows::{PresentationTable, project_rows, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, export_snapshot, orphan_scan, read_snapshot, snapshot_digest,
    verify_snapshot,
};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, TENANT, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

fn generate_stream(
    snap_waves: &[Vec<(usize, usize, bool)>],
    tomb_specs: &[(usize, bool)],
    base_ts: u64,
) -> (Vec<SidecarEnvelopeV1>, Vec<LocationTombstoneV1>) {
    let mut producer = Producer::new();
    let mut snapshots = Vec::new();
    let mut tombstones = Vec::new();

    for (wave_idx, specs) in snap_waves.iter().enumerate() {
        let items: Vec<_> = specs
            .iter()
            .enumerate()
            .map(|(idx, &(slot, class, with_obj))| {
                located(
                    slot % 10,
                    class % 3,
                    base_ts + (wave_idx as u64) * 1_000 + idx as u64,
                    with_obj,
                )
            })
            .collect();
        if let FoldRecord::Snapshot(env) = producer.snapshot(&items) {
            snapshots.push(env);
        }
    }

    for &(slot, is_delete) in tomb_specs {
        let target = located(slot % 10, 0, base_ts + 50_000, false);
        let kind = if is_delete {
            TombstoneKind::Delete
        } else {
            TombstoneKind::Stale
        };
        if let FoldRecord::Tombstone(tomb) = producer.tombstone(kind, &target) {
            tombstones.push(tomb);
        }
    }

    (snapshots, tombstones)
}

fn fold_index_and_presentations(
    snapshots: &[SidecarEnvelopeV1],
    tombstones: &[LocationTombstoneV1],
) -> Result<(LocationIndex, PresentationTable), String> {
    let mut index = LocationIndex::new(NAMESPACE, TENANT).map_err(|e| e.to_string())?;
    let mut presentations = PresentationTable::new();
    let disp = dispatch();

    for snap in snapshots {
        index
            .apply_snapshot(snap, &disp)
            .map_err(|e| e.to_string())?;
        presentations
            .apply_snapshot(snap)
            .map_err(|e| e.to_string())?;
    }
    for tomb in tombstones {
        index.apply_tombstone(tomb).map_err(|e| e.to_string())?;
    }
    Ok((index, presentations))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Incremental folding into `LocationIndex`, `LocationIndex::rebuild`, and
    /// CBOR `encode`/`decode` round-tripping must agree on cursor, entry count,
    /// and every entry's state and access class; tombstones must survive CBOR
    /// round-trip and signature verification.
    #[test]
    fn prop_location_index_cbor_roundtrip_and_rebuild_equivalence(
        snap_waves in prop::collection::vec(
            prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=5),
            1..=3,
        ),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 0..=4),
    ) {
        let (snapshots, tombstones) = generate_stream(&snap_waves, &tomb_specs, 1_750_000_000);
        for tomb in &tombstones {
            let bytes = tomb
                .canonical_bytes()
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let decoded = LocationTombstoneV1::decode(&bytes)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            decoded
                .verify()
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(decoded, tomb.clone());
        }

        let (incremental, _) = fold_index_and_presentations(&snapshots, &tombstones)
            .map_err(TestCaseError::fail)?;
        let rebuilt = LocationIndex::rebuild(
            NAMESPACE,
            TENANT,
            &snapshots,
            &tombstones,
            &dispatch(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let encoded = incremental
            .encode()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded = LocationIndex::decode(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(incremental.cursor(), rebuilt.cursor());
        prop_assert_eq!(incremental.cursor(), decoded.cursor());
        prop_assert_eq!(incremental.len(), rebuilt.len());
        prop_assert_eq!(incremental.len(), decoded.len());

        for entry in incremental.entries() {
            let from_rebuilt = rebuilt.entry(&entry.content_id, &entry.locator);
            let from_decoded = decoded.entry(&entry.content_id, &entry.locator);
            prop_assert_eq!(from_rebuilt, Some(entry));
            prop_assert_eq!(from_decoded, Some(entry));
        }
    }

    /// `ScopeAuthorization` and `AuthorizedLocations` enforce fail-closed scope
    /// isolation, `public_visible` and `unverified_visible` grants, and exact
    /// internal vs. coalesced external existence acknowledgements.
    #[test]
    fn prop_scope_authorization_privacy_and_acknowledgement_invariants(
        specs in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 2..=6),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 0..=3),
    ) {
        let (snapshots, tombstones) =
            generate_stream(std::slice::from_ref(&specs), &tomb_specs, 1_751_000_000);
        let (index, _) = fold_index_and_presentations(&snapshots, &tombstones)
            .map_err(TestCaseError::fail)?;

        let anon_closed = ScopeAuthorization::anonymous();
        let anon_public = ScopeAuthorization::anonymous().with_public_visible(true);
        let scope_default = ScopeAuthorization::for_scope(NAMESPACE, TENANT)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let scope_no_unverified = scope_default.clone().with_unverified_visible(false);
        let other_scope = ScopeAuthorization::for_scope("other-ns", TENANT)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Anonymous without public grant sees nothing.
        let v_anon_closed = anon_closed.view(&index);
        prop_assert!(v_anon_closed.is_visibly_empty());
        prop_assert_eq!(v_anon_closed.visible_len(), 0);

        // Wrong scope without public grant also sees nothing.
        let v_other = other_scope.view(&index);
        prop_assert!(v_other.is_visibly_empty());

        // Anonymous with public grant sees only AccessClass::Public.
        let v_anon_pub = anon_public.view(&index);
        for entry in v_anon_pub.visible_entries() {
            prop_assert_eq!(entry.access_class, Some(AccessClass::Public));
        }

        // Scope without unverified grant hides StoredUnverified.
        let v_no_unv = scope_no_unverified.view(&index);
        for entry in v_no_unv.visible_entries() {
            prop_assert_ne!(entry.access_class, Some(AccessClass::StoredUnverified));
        }

        // Default scope sees all entries in its scope; check ack semantics.
        let v_scope = scope_default.view(&index);
        prop_assert_eq!(v_scope.visible_len(), index.len());
        prop_assert_eq!(v_scope.projection().len(), index.len());

        for entry in index.entries() {
            let ack = v_scope.acknowledge(&entry.content_id, &entry.locator);
            let ext = v_scope.acknowledge_external(&entry.content_id, &entry.locator);
            match entry.state {
                LocationState::Fresh => {
                    prop_assert_eq!(ack, AckResult::VerifiedPresent);
                    prop_assert_eq!(ext, ExternalAck::VerifiedPresent);
                }
                LocationState::Unverified => {
                    prop_assert_eq!(ack, AckResult::Indeterminate);
                    prop_assert_eq!(ext, ExternalAck::NotVerifiedPresent);
                    prop_assert_eq!(
                        v_no_unv.acknowledge(&entry.content_id, &entry.locator),
                        AckResult::NotPresent
                    );
                }
                LocationState::Stale | LocationState::Deleted => {
                    prop_assert_eq!(ack, AckResult::NotPresent);
                    prop_assert_eq!(ext, ExternalAck::NotVerifiedPresent);
                }
            }
            // Anonymous without grant never acknowledges presence.
            prop_assert_eq!(
                v_anon_closed.acknowledge(&entry.content_id, &entry.locator),
                AckResult::NotPresent
            );
            prop_assert_eq!(
                v_anon_closed.acknowledge_external(&entry.content_id, &entry.locator),
                ExternalAck::NotVerifiedPresent
            );
        }
    }

    /// `export_snapshot` produces bit-for-bit deterministic Parquet bytes regardless
    /// of input row ordering, `verify_snapshot` round-trips rows cleanly when linked
    /// to the manifest, and any byte flip triggers `SnapshotError::DigestMismatch`.
    #[test]
    fn prop_export_verify_snapshot_parquet_roundtrip_and_determinism(
        specs in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=6),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 0..=3),
        flip_pos in 0usize..4096,
    ) {
        let (snapshots, tombstones) =
            generate_stream(std::slice::from_ref(&specs), &tomb_specs, 1_752_000_000);
        let (index, presentations) = fold_index_and_presentations(&snapshots, &tombstones)
            .map_err(TestCaseError::fail)?;
        let rows = project_rows(&index, &presentations);

        let cursor = ManifestCursor::from_cursor(&index.cursor())
            .ok_or_else(|| TestCaseError::fail("expected non-empty cursor"))?;
        let epoch = cursor.epoch();
        let layout = Layout::new(NAMESPACE, TENANT);

        let mut manifest = ManifestBody {
            cursor,
            epoch,
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            offline: None,
            previous: None,
            projection: projection_digest(&rows),
            records: Vec::new(),
        };

        let export_a = export_snapshot(&layout, &manifest, &rows)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut reversed_rows = rows.clone();
        reversed_rows.reverse();
        let export_b = export_snapshot(&layout, &manifest, &reversed_rows)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(&export_a.bytes, &export_b.bytes);
        prop_assert_eq!(&export_a.digest, &export_b.digest);
        prop_assert_eq!(export_a.digest, snapshot_digest(&export_a.bytes));
        prop_assert_eq!(export_a.rows, rows.len());

        // Missing offline linkage must fail closed.
        { let __pa = matches!(
            verify_snapshot(&export_a.bytes, &manifest),
            Err(SnapshotError::OfflineMissing)
        ); prop_assert!(__pa); };

        manifest.offline = Some(export_a.offline.clone());
        let verified = verify_snapshot(&export_a.bytes, &manifest)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(projection_digest(&verified), manifest.projection.clone());

        // Single-byte tamper must trigger DigestMismatch.
        let mut tampered = export_a.bytes.clone();
        let idx = flip_pos % tampered.len();
        tampered[idx] ^= 0xFF;
        { let __pa = matches!(
            verify_snapshot(&tampered, &manifest),
            Err(SnapshotError::DigestMismatch { .. })
        ); prop_assert!(__pa); };
    }

    /// `orphan_scan` over Parquet snapshot rows excludes any content with a `Fresh`
    /// location, classifies all-deleted content as `OrphanClass::AllDeleted`,
    /// classifies non-fresh live-reference content as `OrphanClass::NoFresh`, and
    /// isolates by scope and generation.
    #[test]
    fn prop_orphan_scan_classifies_all_deleted_and_no_fresh_across_snapshot_rows(
        specs in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=6),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 1..=4),
    ) {
        let (snapshots, tombstones) =
            generate_stream(std::slice::from_ref(&specs), &tomb_specs, 1_753_000_000);
        let (index, presentations) = fold_index_and_presentations(&snapshots, &tombstones)
            .map_err(TestCaseError::fail)?;
        let rows = project_rows(&index, &presentations);

        let cursor = ManifestCursor::from_cursor(&index.cursor())
            .ok_or_else(|| TestCaseError::fail("expected non-empty cursor"))?;
        let epoch = cursor.epoch();
        let layout = Layout::new(NAMESPACE, TENANT);

        let manifest = ManifestBody {
            cursor,
            epoch,
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            offline: None,
            previous: None,
            projection: projection_digest(&rows),
            records: Vec::new(),
        };

        let export = export_snapshot(&layout, &manifest, &rows)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let snap_rows = read_snapshot(&export.bytes)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let candidates = orphan_scan(&snap_rows, NAMESPACE, TENANT, &epoch);

        // Build oracle expectation directly from projected rows.
        let mut by_content: BTreeMap<&str, Vec<LocationState>> = BTreeMap::new();
        for row in &rows {
            by_content
                .entry(row.content_id.as_str())
                .or_default()
                .push(row.state);
        }

        let mut expected = BTreeMap::new();
        for (cid, states) in &by_content {
            if states.contains(&LocationState::Fresh) {
                continue;
            }
            let class = if states.iter().all(|s| *s == LocationState::Deleted) {
                OrphanClass::AllDeleted
            } else {
                OrphanClass::NoFresh
            };
            expected.insert(*cid, class);
        }

        prop_assert_eq!(candidates.len(), expected.len());
        for cand in &candidates {
            let exp_class = expected
                .get(cand.content_id.as_str())
                .copied()
                .ok_or_else(|| TestCaseError::fail("unexpected orphan candidate"))?;
            prop_assert_eq!(cand.class, exp_class);
            prop_assert_eq!(cand.tenant_scope.as_str(), TENANT);
            match cand.class {
                OrphanClass::AllDeleted => prop_assert_eq!(cand.class.token(), "all-deleted"),
                OrphanClass::NoFresh => prop_assert_eq!(cand.class.token(), "no-fresh"),
            }
        }

        // Wrong scope or wrong generation yields zero candidates.
        prop_assert!(orphan_scan(&snap_rows, "other-ns", TENANT, &epoch).is_empty());
        prop_assert!(
            orphan_scan(&snap_rows, NAMESPACE, TENANT, &EpochKey::snapshot(999_999)).is_empty()
        );
    }

    /// Label boundary validation (`0`, `MAX_LABEL_BYTES`, `MAX_LABEL_BYTES + 1`)
    /// agrees between `LocationIndex::new` and `ScopeAuthorization::for_scope`,
    /// and `export_snapshot` rejects projection-digest mismatches.
    #[test]
    fn prop_scope_label_bounds_and_snapshot_mismatch_rejection(
        ch in prop::char::range('a', 'z'),
        valid_len in 1usize..=MAX_LABEL_BYTES,
    ) {
        let valid: String = std::iter::repeat_n(ch, valid_len).collect();
        let max_label: String = std::iter::repeat_n(ch, MAX_LABEL_BYTES).collect();
        let over_label: String = std::iter::repeat_n(ch, MAX_LABEL_BYTES + 1).collect();

        prop_assert!(LocationIndex::new(&valid, &valid).is_ok());
        prop_assert!(ScopeAuthorization::for_scope(&valid, &valid).is_ok());
        prop_assert!(LocationIndex::new(&max_label, &max_label).is_ok());
        prop_assert!(ScopeAuthorization::for_scope(&max_label, &max_label).is_ok());

        prop_assert!(LocationIndex::new("", &valid).is_err());
        prop_assert!(LocationIndex::new(&valid, "").is_err());
        prop_assert!(ScopeAuthorization::for_scope("", &valid).is_err());
        prop_assert!(ScopeAuthorization::for_scope(&valid, "").is_err());

        prop_assert!(LocationIndex::new(&over_label, &valid).is_err());
        prop_assert!(ScopeAuthorization::for_scope(&over_label, &valid).is_err());

        // Verify export_snapshot rejects mismatched projection digest.
        let dummy_loc = TypedLocator::parse_tagged("r2/atlas/corpus/blobs/geordi")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!dummy_loc.to_tagged_string().is_empty());

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut wrong_proj = projection_digest(&[]);
        wrong_proj.rows = 99;
        let manifest = ManifestBody {
            cursor: ManifestCursor {
                head_generation: 0,
                head_snapshot_id: "snap-0".to_owned(),
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            epoch: EpochKey::snapshot(0),
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            offline: None,
            previous: None,
            projection: wrong_proj,
            records: Vec::new(),
        };
        { let __pa = matches!(
            export_snapshot(&layout, &manifest, &[]),
            Err(SnapshotError::ProjectionMismatch { .. })
        ); prop_assert!(__pa); };
    }
}
