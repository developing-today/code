#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::vfs_manifest`.
//!
//! Verifies `EpochKey` text round-trip and fold-order monotonicity,
//! RFC 3986 `path_segment` / `Layout` key invariants, `ManifestBody::sign`
//! and `Manifest::read` round-trip and tamper rejection, and `verify_chain`
//! linkage checks.

use ed25519_dalek::SigningKey;
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest, RecordKind, path_segment, verify_chain,
};
use id_store::vfs_rows::ProjectionSummary;
use proptest::prelude::*;

fn arb_epoch() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(g, s)| EpochKey::tombstone(g, s)),
    ]
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._~/-]{1,24}"
}

fn arb_safe_text() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn epoch_key_text_roundtrip_and_lexicographic_order(
        a in arb_epoch(),
        b in arb_epoch(),
    ) {
        let ta = a.to_text();
        let tb = b.to_text();
        prop_assert_eq!(EpochKey::parse(&ta), Ok(a));
        prop_assert_eq!(EpochKey::parse(&tb), Ok(b));
        prop_assert_eq!(a.cmp(&b), ta.cmp(&tb));

        // Rank 0 with nonzero sequence must be rejected.
        let bad_snap = format!("{:020}.0.{:020}", a.generation, 1u64);
        prop_assert!(matches!(EpochKey::parse(&bad_snap), Err(ManifestError::Field { .. })), "expected ManifestError::Field");

        // Rank 2 must be rejected.
        let bad_rank = format!("{:020}.2.{:020}", a.generation, 0u64);
        prop_assert!(matches!(EpochKey::parse(&bad_rank), Err(ManifestError::Field { .. })), "expected ManifestError::Field");
    }

    #[test]
    fn path_segment_and_layout_keys_stay_scoped_and_safe(
        ns in arb_label(),
        tenant in arb_label(),
        epoch in arb_epoch(),
    ) {
        let seg_ns = path_segment(&ns);
        let seg_tenant = path_segment(&tenant);
        prop_assert!(!seg_ns.contains('/'));
        prop_assert!(!seg_tenant.contains('/'));
        for b in seg_ns.bytes().chain(seg_tenant.bytes()) {
            prop_assert!(
                b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'%')
            );
        }

        let layout = Layout::new(&ns, &tenant);
        let prefix = layout.manifests_prefix();
        let mkey = layout.manifest_key(epoch);
        let skey = layout.snapshot_object_key(epoch);

        prop_assert!(mkey.starts_with(&prefix));
        prop_assert!(
            mkey.ends_with(&format!("{}/manifest.json", epoch.to_text())),
            "manifest key must end with the epoch manifest path"
        );
        prop_assert!(skey.starts_with(&prefix));
        prop_assert!(
            skey.ends_with(&format!("vfs_locations-{}.parquet", epoch.to_text())),
            "snapshot key must end with the epoch parquet path"
        );
    }

    #[test]
    fn manifest_sign_read_roundtrip_and_tamper_rejection(
        key_bytes in prop::array::uniform32(any::<u8>()),
        namespace in arb_safe_text(),
        tenant_scope in arb_safe_text(),
        signer in arb_safe_text(),
        generation in 0u64..=1_000_000u64,
        rows in 0usize..=10_000usize,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let epoch = EpochKey::snapshot(generation);
        let body = ManifestBody {
            cursor: ManifestCursor {
                head_generation: generation,
                head_snapshot_id: "snap-genesis".to_owned(),
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            epoch,
            namespace,
            tenant_scope,
            offline: None,
            previous: None,
            projection: ProjectionSummary {
                rows,
                digest: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                    .to_owned(),
            },
            records: vec![ManifestRecord {
                id: "snap-genesis".to_owned(),
                key: "vfs-records/ns/t/snapshots/00.cbor".to_owned(),
                kind: RecordKind::Snapshot,
                order: epoch,
            }],
        };

        prop_assert_eq!(body.check_order(), Ok(()));
        let stored = body.sign(&signer, &signing_key);
        let parsed = Manifest::read(&stored).unwrap();
        prop_assert_eq!(&parsed.body, &body);
        prop_assert_eq!(&parsed.signer, &signer);
        prop_assert_eq!(parsed.key, signing_key.verifying_key().to_bytes());
        prop_assert!(parsed.id.starts_with("sha256:"));

        // Appending trailing whitespace breaks canonical JSON check.
        let mut non_canonical = stored.clone();
        non_canonical.push(b' ');
        prop_assert_eq!(Manifest::read(&non_canonical), Err(ManifestError::NotCanonical));
    }

    #[test]
    fn verify_chain_accepts_valid_two_step_chain_and_rejects_breaks(
        key_bytes in prop::array::uniform32(any::<u8>()),
        namespace in arb_safe_text(),
        tenant_scope in arb_safe_text(),
        gen0 in 0u64..=100_000u64,
        seq in 1u64..=100_000u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let ep0 = EpochKey::snapshot(gen0);
        let body0 = ManifestBody {
            cursor: ManifestCursor {
                head_generation: gen0,
                head_snapshot_id: "snap-0".to_owned(),
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            epoch: ep0,
            namespace: namespace.clone(),
            tenant_scope: tenant_scope.clone(),
            offline: None,
            previous: None,
            projection: ProjectionSummary {
                rows: 1,
                digest: "sha256:aa".to_owned(),
            },
            records: vec![ManifestRecord {
                id: "snap-0".to_owned(),
                key: "vfs-records/ns/t/snapshots/00.cbor".to_owned(),
                kind: RecordKind::Snapshot,
                order: ep0,
            }],
        };
        let m0 = Manifest::read(&body0.sign("node-a", &signing_key)).unwrap();

        let ep1 = EpochKey::tombstone(gen0, seq);
        let body1 = ManifestBody {
            cursor: ManifestCursor {
                head_generation: gen0,
                head_snapshot_id: "snap-0".to_owned(),
                last_tombstone_basis: Some(gen0),
                last_tombstone_sequence: Some(seq),
            },
            epoch: ep1,
            namespace,
            tenant_scope,
            offline: None,
            previous: Some(PreviousManifest {
                epoch: m0.body.epoch,
                manifest_id: m0.id.clone(),
            }),
            projection: ProjectionSummary {
                rows: 0,
                digest: "sha256:bb".to_owned(),
            },
            records: vec![ManifestRecord {
                id: "tomb-1".to_owned(),
                key: "vfs-records/ns/t/tombstones/01.cbor".to_owned(),
                kind: RecordKind::Tombstone,
                order: ep1,
            }],
        };
        let m1 = Manifest::read(&body1.sign("node-a", &signing_key)).unwrap();

        prop_assert_eq!(verify_chain(&[m0.clone(), m1.clone()]), Ok(()));
        prop_assert!(matches!(
            verify_chain(&[]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected ManifestError::Chain");
        prop_assert!(matches!(
            verify_chain(&[m1.clone()]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected ManifestError::Chain");

        let mut broken = m1;
        if let Some(prev) = broken.body.previous.as_mut() {
            prev.manifest_id.push('x');
        }
        prop_assert!(matches!(
            verify_chain(&[m0, broken]),
            Err(ManifestError::Chain { position: 1, .. })
        ), "expected ManifestError::Chain");
    }
}
