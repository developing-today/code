//! Cross-module property-based tests for `vfs_manifest`, `vfs_projector`, and
//! `vfs_rows` (Refs #4405).
//!
//! Covers:
//! 1. `EpochKey` total order, text round-trip, malformed parsing, `path_segment`,
//!    and `Layout` key prefixing and lexicographic order preservation.
//! 2. `ManifestBody::sign` / `Manifest::read` canonical JSON round-trip,
//!    non-canonical and invalid-JSON rejection, and signature tamper detection.
//! 3. `ManifestBody::check_order` and `verify_chain` invariants across genesis,
//!    scope boundaries, previous-epoch continuity, and manifest-id linkage.
//! 4. `MaterializedRows` atomic batch `apply`, primary-key sort order, and
//!    `projection_digest` permutation invariance.
//! 5. `ReferenceSignal` outbox-key projection, token fidelity, and canonical
//!    JSON determinism.
//! 6. `ReadScope` namespace/tenant/visibility isolation, `Deleted` suppression,
//!    `prefix_successor` Unicode surrogate/U+10FFFF boundary handling, and
//!    `by_path_prefix` ordering and truncation.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::location_index::{AccessClass, LocationState};
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest, RecordKind, path_segment, verify_chain,
};
use id_store::vfs_projector::{
    MaterializedRows, REFERENCE_FORMAT, ReferenceSignal, RowChange, SignalKind,
};
use id_store::vfs_rows::{
    ReadScope, VfsRow, in_prefix_range, prefix_successor, projection_digest,
};
use proptest::prelude::*;

#[allow(clippy::too_many_arguments)]
fn make_row(
    namespace: &str,
    tenant_scope: &str,
    content_id: String,
    locator: String,
    display_path: Option<String>,
    filename: Option<String>,
    host: &str,
    observed_at: u64,
    state: LocationState,
    access_class: AccessClass,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id,
        locator,
        locator_type: "file".to_owned(),
        display_path,
        filename,
        host: host.to_owned(),
        produced_by: Some("vfs-audit".to_owned()),
        archive_member: None,
        observed_at,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: "signer-audit".to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: format!("sidecar-{observed_at}"),
        asserted_generation: 1,
        tombstone_ref: if state == LocationState::Deleted {
            Some(format!("tomb-{observed_at}"))
        } else {
            None
        },
    }
}

fn cursor_for_epoch(epoch: EpochKey, snap_id: String) -> ManifestCursor {
    if epoch.rank == 1 {
        ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: snap_id,
            last_tombstone_basis: Some(epoch.generation),
            last_tombstone_sequence: Some(epoch.sequence),
        }
    } else {
        ManifestCursor {
            head_generation: epoch.generation,
            head_snapshot_id: snap_id,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        }
    }
}

fn manifest_record_for(layout: &Layout, epoch: EpochKey, idx: usize) -> ManifestRecord {
    let kind = if epoch.rank == 1 {
        RecordKind::Tombstone
    } else {
        RecordKind::Snapshot
    };
    let key = if epoch.rank == 1 {
        format!("{}{idx:04}.cbor", layout.tombstones_prefix())
    } else {
        format!("{}{idx:04}.cbor", layout.snapshots_prefix())
    };
    ManifestRecord {
        id: format!("sha256:{idx:064x}"),
        key,
        kind,
        order: epoch,
    }
}

fn valid_manifest_body(
    namespace: &str,
    tenant_scope: &str,
    records: Vec<ManifestRecord>,
    rows: &[VfsRow],
    previous: Option<PreviousManifest>,
) -> ManifestBody {
    let epoch = records
        .last()
        .map_or_else(|| EpochKey::snapshot(0), |rec| rec.order);
    let snap_id = format!("sha256:{:064x}", epoch.generation);
    ManifestBody {
        cursor: cursor_for_epoch(epoch, snap_id),
        epoch,
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        offline: None,
        previous,
        projection: projection_digest(rows),
        records,
    }
}

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![Just(AccessClass::Scope), Just(AccessClass::Public)]
}

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Unverified),
        Just(LocationState::Deleted),
    ]
}

proptest! {
    #[test]
    fn prop_epoch_key_layout_and_path_segment_invariants(
        g1 in 0u64..=100_000,
        g2 in 0u64..=100_000,
        s1 in 0u64..=100_000,
        s2 in 0u64..=100_000,
        t1 in any::<bool>(),
        t2 in any::<bool>(),
        ns in "[a-zA-Z0-9._:/ -]{1,24}",
        tenant in "[a-zA-Z0-9._:/ -]{1,24}",
    ) {
        let e1 = if t1 {
            EpochKey::tombstone(g1, s1)
        } else {
            EpochKey::snapshot(g1)
        };
        let e2 = if t2 {
            EpochKey::tombstone(g2, s2)
        } else {
            EpochKey::snapshot(g2)
        };

        // Text round-trip and lexicographic order preservation.
        let txt1 = e1.to_text();
        let txt2 = e2.to_text();
        prop_assert_eq!(EpochKey::parse(&txt1), Ok(e1));
        prop_assert_eq!(EpochKey::parse(&txt2), Ok(e2));
        prop_assert_eq!(e1.cmp(&e2), txt1.cmp(&txt2));

        // Strict ordering within the same generation: snapshot < tombstone(0) <= tombstone(s).
        let snap = EpochKey::snapshot(g1);
        let tomb0 = EpochKey::tombstone(g1, 0);
        let tomb_next = EpochKey::tombstone(g1, s1.saturating_add(1));
        prop_assert!(snap < tomb0);
        prop_assert!(tomb0 < tomb_next);
        if g1 < u64::MAX {
            prop_assert!(tomb_next < EpochKey::snapshot(g1 + 1));
        }

        // Malformed epoch strings must be rejected.
        prop_assert!(EpochKey::parse("").is_err());
        prop_assert!(EpochKey::parse("bad-epoch").is_err());
        let extra_key = format!("{}-extra", txt1);
        prop_assert!(EpochKey::parse(&extra_key).is_err());

        // path_segment must never emit raw slashes and must be deterministic.
        let ns_seg = path_segment(&ns);
        let tenant_seg = path_segment(&tenant);
        prop_assert!(!ns_seg.contains('/'));
        prop_assert!(!tenant_seg.contains('/'));
        prop_assert_eq!(ns_seg, path_segment(&ns));

        // Layout keys stay inside their prefixes and preserve epoch ordering.
        let layout = Layout::new(&ns, &tenant);
        let mk1 = layout.manifest_key(e1);
        let mk2 = layout.manifest_key(e2);
        prop_assert!(mk1.starts_with(&layout.manifests_prefix()));
        prop_assert!(mk2.starts_with(&layout.manifests_prefix()));
        prop_assert_eq!(e1.cmp(&e2), mk1.cmp(&mk2));

        let sk1 = layout.snapshot_object_key(e1);
        let sk2 = layout.snapshot_object_key(e2);
        prop_assert_eq!(e1.cmp(&e2), sk1.cmp(&sk2));
    }

    #[test]
    fn prop_manifest_sign_read_roundtrip_and_tamper_rejection(
        key_bytes in any::<[u8; 32]>(),
        gen_base in 1u64..=10_000,
        seq in 0u64..=1_000,
        observed_at in 1u64..=1_000_000,
        signer in "[a-z0-9_-]{1,16}",
        tamper_idx in 0usize..64,
    ) {
        let ns = "ns-manifest";
        let tenant = "tenant-manifest";
        let layout = Layout::new(ns, tenant);
        let signing_key = SigningKey::from_bytes(&key_bytes);

        let e_snap = EpochKey::snapshot(gen_base);
        let e_tomb = EpochKey::tombstone(gen_base, seq);
        let records = vec![
            manifest_record_for(&layout, e_snap, 0),
            manifest_record_for(&layout, e_tomb, 1),
        ];
        let rows = vec![make_row(
            ns,
            tenant,
            "cid-0001".to_owned(),
            "file://host-a/docs/readme.md".to_owned(),
            Some("docs/readme.md".to_owned()),
            Some("readme.md".to_owned()),
            "host-a",
            observed_at,
            LocationState::Fresh,
            AccessClass::Scope,
        )];

        let body = valid_manifest_body(ns, tenant, records, &rows, None);
        prop_assert_eq!(body.check_order(), Ok(()));

        let signed = body.sign(&signer, &signing_key);
        let parsed = Manifest::read(&signed).expect("signed manifest should parse");
        prop_assert_eq!(&parsed.body, &body);
        prop_assert_eq!(&parsed.signer, &signer);
        prop_assert_eq!(parsed.key, signing_key.verifying_key().to_bytes());
        prop_assert!(parsed.id.starts_with("sha256:"));
        prop_assert_eq!(parsed.id.len(), 7 + 64);

        // Invalid JSON and non-canonical whitespace must be rejected cleanly.
        prop_assert_eq!(Manifest::read(b"not-json"), Err(ManifestError::NotJson));
        let mut with_space = signed.clone();
        with_space.push(b' ');
        prop_assert_eq!(Manifest::read(&with_space), Err(ManifestError::NotCanonical));

        // Flipping a byte in the stored manifest must never silently verify.
        let mut tampered = signed.clone();
        let idx = tamper_idx % tampered.len();
        tampered[idx] ^= 0x01;
        if tampered != signed {
            prop_assert!(Manifest::read(&tampered).is_err());
        }
    }

    #[test]
    fn prop_manifest_check_order_and_verify_chain_invariants(
        key_bytes in any::<[u8; 32]>(),
        g1 in 1u64..=5_000,
        delta in 1u64..=500,
        seq in 0u64..=500,
    ) {
        let ns = "ns-chain";
        let tenant = "tenant-chain";
        let layout = Layout::new(ns, tenant);
        let signing_key = SigningKey::from_bytes(&key_bytes);

        let e1 = EpochKey::snapshot(g1);
        let e2 = EpochKey::tombstone(g1, seq);
        let e3 = EpochKey::snapshot(g1 + delta);

        let rows = vec![make_row(
            ns,
            tenant,
            "cid-chain".to_owned(),
            "file://host-a/chain.dat".to_owned(),
            Some("chain.dat".to_owned()),
            Some("chain.dat".to_owned()),
            "host-a",
            100,
            LocationState::Fresh,
            AccessClass::Scope,
        )];

        // check_order rejects empty records.
        let mut empty_body = valid_manifest_body(
            ns,
            tenant,
            vec![manifest_record_for(&layout, e1, 0)],
            &rows,
            None,
        );
        empty_body.records.clear();
        prop_assert!(matches!(empty_body.check_order(), Err(ManifestError::Order(_))));

        // check_order rejects reversed record order.
        let reversed_body = valid_manifest_body(
            ns,
            tenant,
            vec![
                manifest_record_for(&layout, e2, 0),
                manifest_record_for(&layout, e1, 1),
            ],
            &rows,
            None,
        );
        prop_assert!(matches!(reversed_body.check_order(), Err(ManifestError::Order(_))));

        // Build a valid 3-manifest genesis chain.
        let b1 = valid_manifest_body(
            ns,
            tenant,
            vec![manifest_record_for(&layout, e1, 0)],
            &rows,
            None,
        );
        let m1 = Manifest::read(&b1.sign("s1", &signing_key)).expect("m1 valid");

        let b2 = valid_manifest_body(
            ns,
            tenant,
            vec![manifest_record_for(&layout, e2, 1)],
            &rows,
            Some(PreviousManifest {
                epoch: m1.body.epoch,
                manifest_id: m1.id.clone(),
            }),
        );
        let m2 = Manifest::read(&b2.sign("s1", &signing_key)).expect("m2 valid");

        let b3 = valid_manifest_body(
            ns,
            tenant,
            vec![manifest_record_for(&layout, e3, 2)],
            &rows,
            Some(PreviousManifest {
                epoch: m2.body.epoch,
                manifest_id: m2.id.clone(),
            }),
        );
        let m3 = Manifest::read(&b3.sign("s1", &signing_key)).expect("m3 valid");

        // Valid chain passes; empty or non-genesis start fails.
        prop_assert_eq!(verify_chain(&[m1.clone(), m2.clone(), m3.clone()]), Ok(()));
        prop_assert!(verify_chain(&[]).is_err());
        prop_assert!(verify_chain(&[m2.clone(), m3.clone()]).is_err());

        // Skipping m2 breaks previous.epoch / previous.manifest_id linkage.
        prop_assert!(verify_chain(&[m1.clone(), m3]).is_err());

        // Scope change between links fails.
        let other_layout = Layout::new("ns-other", tenant);
        let b_other_scope = valid_manifest_body(
            "ns-other",
            tenant,
            vec![manifest_record_for(&other_layout, e2, 1)],
            &rows,
            Some(PreviousManifest {
                epoch: m1.body.epoch,
                manifest_id: m1.id.clone(),
            }),
        );
        let m_other = Manifest::read(&b_other_scope.sign("s1", &signing_key)).expect("m_other valid");
        prop_assert!(verify_chain(&[m1, m_other]).is_err());
    }

    #[test]
    fn prop_materialized_rows_atomic_apply_and_projection_digest_order_invariance(
        count in 1usize..=8,
        seed_rotate in 0usize..16,
        observed_base in 10u64..=100_000,
    ) {
        let ns = "ns-mat";
        let tenant = "tenant-mat";

        let initial_rows: Vec<VfsRow> = (0..count)
            .map(|idx| {
                make_row(
                    ns,
                    tenant,
                    format!("cid-{idx:04}"),
                    format!("file://host-a/dir/item-{idx:02}.bin"),
                    Some(format!("dir/item-{idx:02}.bin")),
                    Some(format!("item-{idx:02}.bin")),
                    "host-a",
                    observed_base.saturating_add(u64::try_from(idx).unwrap()),
                    LocationState::Fresh,
                    AccessClass::Scope,
                )
            })
            .collect();

        // Insert all rows via MaterializedRows::apply.
        let mut mat = MaterializedRows::new();
        prop_assert!(mat.is_empty());
        let inserts: Vec<RowChange> = initial_rows
            .iter()
            .cloned()
            .map(RowChange::Inserted)
            .collect();
        prop_assert!(mat.apply(&inserts));
        prop_assert_eq!(mat.len(), count);

        // Output is sorted by primary_key and matches from_rows on a rotated order.
        let mut rotated = initial_rows.clone();
        let rot = seed_rotate % rotated.len();
        rotated.rotate_left(rot);
        let from_rotated = MaterializedRows::from_rows(rotated.clone());
        prop_assert_eq!(mat.rows(), from_rotated.rows());

        // projection_digest is invariant to input ordering and tracks row count.
        let d_orig = projection_digest(&initial_rows);
        let d_rot = projection_digest(&rotated);
        let d_mat = projection_digest(&mat.rows());
        prop_assert_eq!(&d_orig, &d_rot);
        prop_assert_eq!(&d_orig, &d_mat);
        prop_assert_eq!(d_orig.rows, count);

        // Atomicity: a batch with a valid update followed by an invalid duplicate insert
        // must fail and leave MaterializedRows completely unchanged.
        let snapshot_before = mat.clone();
        let mut updated_first = initial_rows[0].clone();
        updated_first.observed_at = updated_first.observed_at.saturating_add(999);
        let bad_batch = vec![
            RowChange::Updated {
                before: Box::new(initial_rows[0].clone()),
                after: Box::new(updated_first.clone()),
            },
            RowChange::Inserted(initial_rows[0].clone()),
        ];
        prop_assert!(!mat.apply(&bad_batch));
        prop_assert_eq!(&mat, &snapshot_before);

        // Valid update followed by valid remove in separate steps succeeds.
        prop_assert!(mat.apply(&[RowChange::Updated {
            before: Box::new(initial_rows[0].clone()),
            after: Box::new(updated_first.clone()),
        }]), "valid update should apply");
        prop_assert!(mat.apply(&[RowChange::Removed(updated_first)]));
        prop_assert_eq!(mat.len(), count - 1);
    }

    #[test]
    fn prop_reference_signal_outbox_key_and_canonical_json_determinism(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        generation in 0u64..=100_000,
        sequence in 0u64..=100_000,
        is_tombstone in any::<bool>(),
        is_release in any::<bool>(),
        cid in "[a-f0-9]{8,16}",
        cause in "[a-f0-9]{8,16}",
    ) {
        let epoch = if is_tombstone {
            EpochKey::tombstone(generation, sequence)
        } else {
            EpochKey::snapshot(generation)
        };
        let kind = if is_release {
            SignalKind::Release
        } else {
            SignalKind::Assert
        };
        let locator = format!("file://host-a/{cid}.dat");

        let sig = ReferenceSignal {
            namespace: ns.clone(),
            tenant_scope: tenant.clone(),
            epoch,
            locator: locator.clone(),
            content_id: cid.clone(),
            kind,
            cause: cause.clone(),
        };

        prop_assert_eq!(
            sig.outbox_key(),
            (ns.as_str(), tenant.as_str(), epoch, locator.as_str(), cid.as_str())
        );

        let expected_token = if is_release { "release" } else { "assert" };
        prop_assert_eq!(sig.kind.token(), expected_token);

        let json = sig.to_json();
        prop_assert_eq!(json.get("format").and_then(serde_json::Value::as_str), Some(REFERENCE_FORMAT));
        prop_assert_eq!(json.get("kind").and_then(serde_json::Value::as_str), Some(expected_token));
        let epoch_text = epoch.to_text();
        prop_assert_eq!(json.get("epoch").and_then(serde_json::Value::as_str), Some(epoch_text.as_str()));
        prop_assert_eq!(json.get("cause").and_then(serde_json::Value::as_str), Some(cause.as_str()));

        let canonical = sig.canonical();
        prop_assert_eq!(&canonical, &sig.canonical());
        let reparsed: serde_json::Value = serde_json::from_str(&canonical).expect("valid canonical json");
        prop_assert_eq!(reparsed, json);
    }

    #[test]
    fn prop_read_scope_isolation_deleted_suppression_and_prefix_bounds(
        prefix in "[a-f]{1,5}/",
        suffix in "[a-z0-9]{1,6}",
        limit in 0usize..=5,
        state_a in location_state_strategy(),
        class_a in access_class_strategy(),
        state_b in location_state_strategy(),
        class_b in access_class_strategy(),
    ) {
        // Unicode boundary invariants for prefix_successor and in_prefix_range.
        prop_assert_eq!(prefix_successor(""), None);
        prop_assert_eq!(prefix_successor("\u{10FFFF}"), None);
        prop_assert_eq!(prefix_successor("\u{10FFFF}\u{10FFFF}"), None);
        prop_assert_eq!(prefix_successor("\u{D7FF}"), Some("\u{E000}".to_owned()));
        let joined_key = format!("{}{}", prefix, suffix);
        prop_assert!(in_prefix_range(&joined_key, &prefix));
        prop_assert!(in_prefix_range("anything", ""));

        let target_path = format!("{prefix}{suffix}");
        let rows = vec![
            make_row(
                "ns-1",
                "tenant-1",
                "cid-target".to_owned(),
                "file://h1/a".to_owned(),
                Some(target_path.clone()),
                Some("doc.txt".to_owned()),
                "h1",
                10,
                state_a,
                class_a,
            ),
            make_row(
                "ns-1",
                "tenant-1",
                "cid-target".to_owned(),
                "file://h1/b".to_owned(),
                Some(format!("{prefix}z-{suffix}")),
                Some("doc.txt".to_owned()),
                "h1",
                20,
                state_b,
                class_b,
            ),
            // Different namespace (must never leak).
            make_row(
                "ns-2",
                "tenant-1",
                "cid-target".to_owned(),
                "file://h1/c".to_owned(),
                Some(target_path.clone()),
                Some("doc.txt".to_owned()),
                "h1",
                30,
                LocationState::Fresh,
                AccessClass::Public,
            ),
            // Different tenant (must never leak).
            make_row(
                "ns-1",
                "tenant-2",
                "cid-target".to_owned(),
                "file://h1/d".to_owned(),
                Some(target_path),
                Some("doc.txt".to_owned()),
                "h1",
                40,
                LocationState::Fresh,
                AccessClass::Public,
            ),
            // Deleted in matching scope (must never leak).
            make_row(
                "ns-1",
                "tenant-1",
                "cid-target".to_owned(),
                "file://h1/e".to_owned(),
                Some(format!("{prefix}deleted")),
                Some("doc.txt".to_owned()),
                "h1",
                50,
                LocationState::Deleted,
                AccessClass::Public,
            ),
        ];

        let scope = ReadScope {
            namespace: "ns-1",
            tenant_scope: "tenant-1",
            visible: &[AccessClass::Public],
        };

        let expected_visible = usize::from(state_a != LocationState::Deleted && class_a == AccessClass::Public)
            + usize::from(state_b != LocationState::Deleted && class_b == AccessClass::Public);

        let by_cid = scope.by_content(&rows, "cid-target");
        let by_fn = scope.by_filename(&rows, "doc.txt");
        let by_h = scope.by_host(&rows, "h1");
        let by_pfx = scope.by_path_prefix(&rows, &prefix, limit);

        prop_assert_eq!(by_cid.len(), expected_visible);
        prop_assert_eq!(by_fn.len(), expected_visible);
        prop_assert_eq!(by_h.len(), expected_visible);
        prop_assert_eq!(by_pfx.len(), expected_visible.min(limit));

        for row in by_cid.iter().chain(by_fn.iter()).chain(by_h.iter()).chain(by_pfx.iter()) {
            prop_assert_eq!(row.namespace.as_str(), "ns-1");
            prop_assert_eq!(row.tenant_scope.as_str(), "tenant-1");
            prop_assert_eq!(row.access_class, AccessClass::Public);
            prop_assert_ne!(row.state, LocationState::Deleted);
        }

        // by_path_prefix ordering invariant.
        for pair in by_pfx.windows(2) {
            let k0 = (&pair[0].display_path, &pair[0].content_id, &pair[0].locator);
            let k1 = (&pair[1].display_path, &pair[1].content_id, &pair[1].locator);
            prop_assert!(k0 <= k1);
        }
    }
}
