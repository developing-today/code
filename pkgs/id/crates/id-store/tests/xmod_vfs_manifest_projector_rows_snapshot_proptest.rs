//! Cross-module property-based tests for `vfs_manifest`, `vfs_projector`,
//! `vfs_rows`, and `vfs_snapshot` (Refs #4405).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest, RecordKind, path_segment, verify_chain,
};
use id_store::vfs_rows::{
    ReadScope, VfsRow, in_prefix_range, prefix_successor, projection_digest,
};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, export_snapshot, orphan_scan, read_snapshot, snapshot_digest,
    verify_snapshot,
};
use proptest::prelude::*;

fn sample_row(
    namespace: &str,
    tenant_scope: &str,
    idx: usize,
    display_path: String,
    observed_at: u64,
    state: LocationState,
    access_class: AccessClass,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id: format!("cid-{idx:04}"),
        locator: format!("file://host-a/{display_path}"),
        locator_type: "file".to_owned(),
        display_path: Some(display_path),
        filename: Some(format!("file-{idx}.bin")),
        host: "host-a".to_owned(),
        produced_by: Some("scanner".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-a".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: format!("sidecar-{idx}"),
        asserted_generation: 1,
        tombstone_ref: if state == LocationState::Deleted {
            Some(format!("tomb-{idx}"))
        } else {
            None
        },
    }
}

fn manifest_body_for(
    namespace: &str,
    tenant_scope: &str,
    epoch: EpochKey,
    rows: &[VfsRow],
    previous: Option<PreviousManifest>,
) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: format!("snap-{}", epoch.generation),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        },
        epoch,
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        offline: None,
        previous,
        projection: projection_digest(rows),
        records: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_epoch_key_text_roundtrip_and_total_order(
        g1 in 0u64..=1_000_000,
        g2 in 0u64..=1_000_000,
        s1 in 0u64..=1_000_000,
        s2 in 0u64..=1_000_000,
        is_tomb1 in any::<bool>(),
        is_tomb2 in any::<bool>(),
    ) {
        let k1 = if is_tomb1 {
            EpochKey::tombstone(g1, s1)
        } else {
            EpochKey::snapshot(g1)
        };
        let k2 = if is_tomb2 {
            EpochKey::tombstone(g2, s2)
        } else {
            EpochKey::snapshot(g2)
        };

        let t1 = k1.to_text();
        let t2 = k2.to_text();
        prop_assert_eq!(EpochKey::parse(&t1).unwrap(), k1);
        prop_assert_eq!(EpochKey::parse(&t2).unwrap(), k2);
        prop_assert_eq!(k1.cmp(&k2), t1.cmp(&t2));
    }

    #[test]
    fn prop_prefix_successor_and_read_scope_filtering(
        prefix in "[a-z]{1,6}/",
        suffix in "[a-z0-9]{1,6}",
        other_prefix in "[g-z]{1,6}/",
    ) {
        let matching = format!("{prefix}{suffix}");
        prop_assert!(in_prefix_range(&matching, &prefix));

        if let Some(succ) = prefix_successor(&prefix) {
            prop_assert!(prefix.as_str() < succ.as_str());
            prop_assert!(matching.as_str() < succ.as_str());
        }

        let rows = vec![
            sample_row(
                "ns-a",
                "tenant-a",
                0,
                matching.clone(),
                100,
                LocationState::Fresh,
                AccessClass::Scope,
            ),
            sample_row(
                "ns-a",
                "tenant-a",
                1,
                format!("{other_prefix}{suffix}"),
                200,
                LocationState::Fresh,
                AccessClass::Public,
            ),
        ];

        let private_only = ReadScope {
            namespace: "ns-a",
            tenant_scope: "tenant-a",
            visible: &[AccessClass::Scope],
        };
        let found = private_only.by_path_prefix(&rows, &prefix, usize::MAX);
        prop_assert_eq!(found.len(), 1);
        prop_assert_eq!(found[0].display_path.as_deref(), Some(matching.as_str()));
    }

    #[test]
    fn prop_snapshot_export_verify_roundtrip_and_orphan_classification(
        row_count in 1usize..=4,
        observed_base in 10u64..=1_000_000,
        all_deleted in any::<bool>(),
    ) {
        let ns = "ns-vfs";
        let tenant = "tenant-vfs";
        let layout = Layout::new(ns, tenant);
        let epoch = EpochKey::snapshot(1);

        let rows: Vec<VfsRow> = (0..row_count)
            .map(|idx| {
                let state = if all_deleted {
                    LocationState::Deleted
                } else {
                    LocationState::Stale
                };
                sample_row(
                    ns,
                    tenant,
                    idx,
                    format!("dir/f{idx}.dat"),
                    observed_base.saturating_add(u64::try_from(idx).unwrap()),
                    state,
                    AccessClass::Scope,
                )
            })
            .collect();

        let mut body = manifest_body_for(ns, tenant, epoch, &rows, None);
        let export1 = export_snapshot(&layout, &body, &rows).unwrap();
        let export2 = export_snapshot(&layout, &body, &rows).unwrap();
        prop_assert_eq!(&export1.bytes, &export2.bytes);
        prop_assert_eq!(export1.digest, snapshot_digest(&export1.bytes));

        body.offline = Some(export1.offline.clone());
        let verified = verify_snapshot(&export1.bytes, &body).unwrap();
        prop_assert_eq!(verified.len(), rows.len());
        prop_assert_eq!(&projection_digest(&verified), &body.projection);

        let mut tampered = export1.bytes.clone();
        tampered[0] ^= 0xFF;
        prop_assert!(matches!(
            verify_snapshot(&tampered, &body),
            Err(SnapshotError::DigestMismatch { .. })
        ), "assertion failed");

        let snap_rows = read_snapshot(&export1.bytes).unwrap();
        let orphans = orphan_scan(&snap_rows, ns, tenant, &epoch);
        prop_assert_eq!(orphans.len(), row_count);
        let expected_class = if all_deleted {
            OrphanClass::AllDeleted
        } else {
            OrphanClass::NoFresh
        };
        for candidate in &orphans {
            prop_assert_eq!(candidate.class, expected_class);
        }
    }

    #[test]
    fn prop_signed_manifest_chain_verifies_and_rejects_broken_link(
        g1 in 1u64..=500,
        delta in 1u64..=500,
        label in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let seg = path_segment(&label);
        prop_assert!(!seg.is_empty());

        let key = SigningKey::from_bytes(&[42u8; 32]);
        let rows = vec![sample_row(
            "ns-chain",
            "tenant-chain",
            0,
            "a/b.txt".to_owned(),
            50,
            LocationState::Fresh,
            AccessClass::Scope,
        )];

        let mut b1 = manifest_body_for("ns-chain", "tenant-chain", EpochKey::snapshot(g1), &rows, None);
        b1.records.push(ManifestRecord {
            id: rows[0].content_id.clone(),
            key: format!("rows/{}", rows[0].content_id),
            kind: RecordKind::Snapshot,
            order: EpochKey::snapshot(g1),
        });
        let m1_bytes = b1.sign("signer-1", &key);
        let m1 = Manifest::read(&m1_bytes).unwrap();

        let mut b2 = manifest_body_for(
            "ns-chain",
            "tenant-chain",
            EpochKey::snapshot(g1 + delta),
            &rows,
            Some(PreviousManifest {
                epoch: m1.body.epoch,
                manifest_id: m1.id.clone(),
            }),
        );
        b2.records.push(ManifestRecord {
            id: rows[0].content_id.clone(),
            key: format!("rows/{}", rows[0].content_id),
            kind: RecordKind::Snapshot,
            order: EpochKey::snapshot(g1 + delta),
        });
        let m2_bytes = b2.sign("signer-1", &key);
        let m2 = Manifest::read(&m2_bytes).unwrap();

        verify_chain(&[m1.clone(), m2]).unwrap();

        let mut bad_b2 = manifest_body_for(
            "ns-chain",
            "tenant-chain",
            EpochKey::snapshot(g1 + delta),
            &rows,
            Some(PreviousManifest {
                epoch: m1.body.epoch,
                manifest_id: "deadbeef".to_owned(),
            }),
        );
        bad_b2.records.push(ManifestRecord {
            id: rows[0].content_id.clone(),
            key: format!("rows/{}", rows[0].content_id),
            kind: RecordKind::Snapshot,
            order: EpochKey::snapshot(g1 + delta),
        });
        let bad_m2 = Manifest::read(&bad_b2.sign("signer-1", &key)).unwrap();
        prop_assert!(matches!(
            verify_chain(&[m1, bad_m2]),
            Err(ManifestError::Chain { .. })
        ), "assertion failed");
    }
}
