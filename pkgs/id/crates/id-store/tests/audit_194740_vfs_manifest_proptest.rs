//! Property-based audit tests for `id_store::vfs_manifest` (run 194740).
//!
//! Covers `EpochKey` text roundtrip and lexicographic order isomorphism,
//! RFC 3986 `path_segment` encoding and `Layout` key structure, signed
//! `Manifest` canonical roundtrip and tamper rejection, `ManifestBody::check_order`
//! invariants, `verify_chain` multi-manifest validation, and `ManifestCursor::epoch`.

use ed25519_dalek::SigningKey;
use id_store::vfs_manifest::{
    EpochKey, Layout, MANIFEST_FORMAT, MANIFEST_SUITE, Manifest, ManifestBody, ManifestCursor,
    ManifestError, ManifestRecord, PreviousManifest, RECORDS_DIR, RecordKind, SNAPSHOTS_DIR,
    path_segment, verify_chain,
};
use id_store::vfs_rows::ProjectionSummary;
use proptest::prelude::*;

fn epoch_key_strategy() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(b, s)| EpochKey::tombstone(b, s)),
    ]
}

fn make_manifest_body(
    namespace: &str,
    tenant_scope: &str,
    epoch: EpochKey,
    previous: Option<PreviousManifest>,
) -> ManifestBody {
    let (kind, head_gen, tb_basis, tb_seq) = match epoch.rank {
        0 => (RecordKind::Snapshot, epoch.generation, None, None),
        _ => (
            RecordKind::Tombstone,
            epoch.generation,
            Some(epoch.generation),
            Some(epoch.sequence),
        ),
    };
    let record = ManifestRecord {
        id: format!("sha256:{:064x}", epoch.generation ^ epoch.sequence),
        key: format!("vfs-records/ns/ts/{}.cbor", epoch.to_text()),
        kind,
        order: epoch,
    };
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: head_gen,
            head_snapshot_id: format!("sha256:{:064x}", head_gen),
            last_tombstone_basis: tb_basis,
            last_tombstone_sequence: tb_seq,
        },
        epoch,
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        offline: None,
        previous,
        projection: ProjectionSummary {
            rows: 1,
            digest: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        },
        records: vec![record],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn epoch_key_text_roundtrip_and_order_isomorphism(
        a in epoch_key_strategy(),
        b in epoch_key_strategy(),
        nonzero_seq in 1u64..=u64::MAX,
    ) {
        let ta = a.to_text();
        let tb = b.to_text();
        prop_assert_eq!(ta.len(), 43);
        prop_assert_eq!(EpochKey::parse(&ta), Ok(a));
        prop_assert_eq!(EpochKey::parse(&tb), Ok(b));
        prop_assert_eq!(a.cmp(&b), ta.cmp(&tb));

        // Rank 0 with non-zero sequence must be rejected.
        let bad_snap = format!("{:020}.0.{:020}", a.generation, nonzero_seq);
        prop_assert!(matches!(
            EpochKey::parse(&bad_snap),
            Err(ManifestError::Field { field: "epoch", .. })
        ), "expected Err");
        // Invalid rank 2 must be rejected.
        let bad_rank = format!("{:020}.2.{:020}", a.generation, 0u64);
        prop_assert!(matches!(
            EpochKey::parse(&bad_rank),
            Err(ManifestError::Field { field: "epoch", .. })
        ), "expected Err");
    }

    #[test]
    fn path_segment_rfc3986_and_layout_keys(
        ns in "[a-zA-Z0-9._~/% -]{1,20}",
        tenant in "[a-zA-Z0-9._~/% -]{1,20}",
        epoch in epoch_key_strategy(),
    ) {
        let seg_ns = path_segment(&ns);
        let seg_tenant = path_segment(&tenant);
        prop_assert!(!seg_ns.contains('/'));
        prop_assert!(!seg_tenant.contains('/'));
        for b in seg_ns.bytes() {
            prop_assert!(
                b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'%')
            );
        }

        let layout = Layout::new(&ns, &tenant);
        let m_prefix = layout.manifests_prefix();
        let m_key = layout.manifest_key(epoch);
        let snap_obj = layout.snapshot_object_key(epoch);
        prop_assert!(m_prefix.starts_with(SNAPSHOTS_DIR));
        prop_assert!(m_key.starts_with(&m_prefix));
        prop_assert!(m_key.ends_with("/manifest.json"));
        prop_assert!(snap_obj.starts_with(&m_prefix));
        prop_assert!(snap_obj.ends_with(".parquet"));
        prop_assert!(layout.snapshots_prefix().starts_with(RECORDS_DIR));
        prop_assert!(layout.tombstones_prefix().starts_with(RECORDS_DIR));
    }

    #[test]
    fn manifest_sign_read_roundtrip_and_tamper_rejection(
        seed in any::<u8>(),
        generation in 0u64..=10_000,
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
    ) {
        prop_assert_eq!(MANIFEST_FORMAT, "atlas.vfs-manifest/v1");
        prop_assert_eq!(MANIFEST_SUITE, "ed25519");

        let key = SigningKey::from_bytes(&[seed; 32]);
        let body = make_manifest_body(&ns, &tenant, EpochKey::snapshot(generation), None);
        let bytes = body.sign("node-1", &key);
        let Ok(manifest) = Manifest::read(&bytes) else {
            return Err(TestCaseError::fail("valid signed manifest must read cleanly"));
        };
        prop_assert_eq!(&manifest.body, &body);
        prop_assert_eq!(manifest.signer.as_str(), "node-1");
        prop_assert_eq!(manifest.key, key.verifying_key().to_bytes());
        prop_assert!(manifest.id.starts_with("sha256:"));

        // Trailing whitespace breaks canonical JSON check.
        let mut non_canonical = bytes.clone();
        non_canonical.push(b' ');
        prop_assert!(matches!(
            Manifest::read(&non_canonical),
            Err(ManifestError::NotCanonical)
        ));

        // Flipping a hex nibble in signature.value must fail verification.
        if let Ok(mut val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(sig_val) = val
                .get_mut("signature")
                .and_then(|s| s.get_mut("value"))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        {
            let flipped_first = if sig_val.starts_with('0') { '1' } else { '0' };
            let mutated = format!("{flipped_first}{}", &sig_val[1..]);
            if let Some(sig_obj) = val.get_mut("signature").and_then(|s| s.as_object_mut()) {
                sig_obj.insert("value".to_owned(), serde_json::Value::String(mutated));
            }
            let reencoded = id_core::vfs_location::canonical_json(&val).into_bytes();
            prop_assert!(matches!(
                Manifest::read(&reencoded),
                Err(ManifestError::BadSignature)
            ));
        }
    }

    #[test]
    fn manifest_body_check_order_rejects_broken_invariants(
        generation in 1u64..=1000,
    ) {
        let base = make_manifest_body("ns", "ts", EpochKey::snapshot(generation), None);
        prop_assert_eq!(base.check_order(), Ok(()));

        // Empty records rejected.
        let mut empty = base.clone();
        empty.records.clear();
        prop_assert!(matches!(empty.check_order(), Err(ManifestError::Order(_))));

        // Duplicate/non-increasing record order rejected.
        let mut dup = base.clone();
        if let Some(first) = dup.records.first().cloned() {
            dup.records.push(first);
        }
        prop_assert!(matches!(dup.check_order(), Err(ManifestError::Order(_))));

        // Epoch mismatch with last record rejected.
        let mut wrong_epoch = base.clone();
        wrong_epoch.epoch = EpochKey::snapshot(generation + 1);
        prop_assert!(matches!(
            wrong_epoch.check_order(),
            Err(ManifestError::Order(_))
        ));

        // First record not after previous.epoch rejected.
        let mut bad_prev = base;
        bad_prev.previous = Some(PreviousManifest {
            epoch: EpochKey::snapshot(generation),
            manifest_id: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        });
        prop_assert!(matches!(
            bad_prev.check_order(),
            Err(ManifestError::Order(_))
        ));
    }

    #[test]
    fn verify_chain_valid_and_broken_links(
        seed in any::<u8>(),
        chain_len in 1usize..=4,
    ) {
        prop_assert!(matches!(
            verify_chain(&[]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected Err");

        let key = SigningKey::from_bytes(&[seed; 32]);
        let mut chain: Vec<Manifest> = Vec::with_capacity(chain_len);
        let mut prev: Option<PreviousManifest> = None;

        for idx in 0..chain_len {
            let epoch = EpochKey::snapshot(u64::try_from(idx + 1).unwrap_or(1));
            let body = make_manifest_body("ns", "ts", epoch, prev);
            let bytes = body.sign("node-1", &key);
            let Ok(m) = Manifest::read(&bytes) else {
                return Err(TestCaseError::fail("chain manifest read failed"));
            };
            prev = Some(PreviousManifest {
                epoch: m.body.epoch,
                manifest_id: m.id.clone(),
            });
            chain.push(m);
        }

        prop_assert_eq!(verify_chain(&chain), Ok(()));

        if chain.len() >= 2 {
            // Skipping genesis fails at position 0.
            prop_assert!(matches!(
                verify_chain(&chain[1..]),
                Err(ManifestError::Chain { position: 0, .. })
            ), "expected Err");

            // Tampering with previous.manifest_id at index 1 fails at position 1.
            let mut broken = chain;
            if let Some(p) = broken[1].body.previous.as_mut() {
                p.manifest_id =
                    "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                        .to_owned();
            }
            prop_assert!(matches!(
                verify_chain(&broken),
                Err(ManifestError::Chain { position: 1, .. })
            ), "expected Err");
        }
    }

    #[test]
    fn manifest_cursor_epoch_max_invariant(
        head_gen in 0u64..=1000,
        tb_basis in 0u64..=1000,
        tb_seq in 0u64..=1000,
    ) {
        let snap_only = ManifestCursor {
            head_generation: head_gen,
            head_snapshot_id: "sha256:00".to_owned(),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(snap_only.epoch(), EpochKey::snapshot(head_gen));

        let with_tb = ManifestCursor {
            head_generation: head_gen,
            head_snapshot_id: "sha256:00".to_owned(),
            last_tombstone_basis: Some(tb_basis),
            last_tombstone_sequence: Some(tb_seq),
        };
        let expected = EpochKey::snapshot(head_gen).max(EpochKey::tombstone(tb_basis, tb_seq));
        prop_assert_eq!(with_tb.epoch(), expected);
    }
}
