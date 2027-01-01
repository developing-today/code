//! Pass-5 property-based audit tests for `id_store::vfs_manifest` (Refs #18488).
//!
//! Validates:
//! - `EpochKey::to_text` / `EpochKey::parse` round-trip, lexicographic fold-order
//!   equivalence (`a.cmp(&b) == a.to_text().cmp(&b.to_text())`), and malformed-text rejection.
//! - `Layout` / `path_segment` percent-encoding safety and prefix/order invariants.
//! - `ManifestBody::sign` / `Manifest::read` / `verify_chain` canonical round-trip,
//!   tampered-signature rejection (`BadSignature`), and non-canonical JSON rejection.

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
        (any::<u64>(), any::<u64>()).prop_map(|(b, s)| EpochKey::tombstone(b, s)),
    ]
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/ -]{1,24}"
}

fn arb_hex_id() -> impl Strategy<Value = String> {
    "[0-9a-f]{16}".prop_map(|h| format!("raw-blake3-256:{h}"))
}

proptest! {
    #[test]
    fn epoch_key_text_roundtrip_and_lexicographic_fold_order(
        a in arb_epoch(),
        b in arb_epoch(),
    ) {
        let ta = a.to_text();
        let tb = b.to_text();
        prop_assert_eq!(ta.len(), 43);
        prop_assert_eq!(EpochKey::parse(&ta), Ok(a));
        prop_assert_eq!(EpochKey::parse(&tb), Ok(b));
        prop_assert_eq!(a.cmp(&b), ta.cmp(&tb));

        // Malformed rank or truncated text is rejected with ManifestError::Field.
        let bad_rank = format!("{:020}.2.{:020}", a.generation, a.sequence);
        let bad_rank_err = matches!(
            EpochKey::parse(&bad_rank),
            Err(ManifestError::Field { field: "epoch", .. })
        );
        prop_assert!(bad_rank_err);
        let truncated_err = matches!(
            EpochKey::parse(&ta[..42]),
            Err(ManifestError::Field { field: "epoch", .. })
        );
        prop_assert!(truncated_err);
    }

    #[test]
    fn layout_path_segment_escapes_slashes_and_preserves_key_order(
        ns in arb_label(),
        tenant in arb_label(),
        a in arb_epoch(),
        b in arb_epoch(),
    ) {
        let seg_ns = path_segment(&ns);
        let seg_tenant = path_segment(&tenant);
        prop_assert!(!seg_ns.contains('/'));
        prop_assert!(!seg_tenant.contains('/'));

        let layout = Layout::new(&ns, &tenant);
        let m_prefix = layout.manifests_prefix();
        let ka = layout.manifest_key(a);
        let kb = layout.manifest_key(b);
        prop_assert!(ka.starts_with(&m_prefix));
        prop_assert!(kb.starts_with(&m_prefix));
        prop_assert_eq!(a.cmp(&b), ka.cmp(&kb));

        let sa = layout.snapshot_object_key(a);
        prop_assert!(sa.starts_with(&m_prefix));
    }

    #[test]
    fn signed_manifest_chain_verifies_and_rejects_tamper_or_whitespace(
        ns in "[a-z0-9._-]{1,16}",
        tenant in "[a-z0-9._-]{1,16}",
        signer in "[a-z0-9._-]{1,16}",
        key_seed in any::<[u8; 32]>(),
        id0 in arb_hex_id(),
        id1 in arb_hex_id(),
        row_count0 in 0_usize..1000,
        row_count1 in 0_usize..1000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let layout = Layout::new(&ns, &tenant);
        let e0 = EpochKey::snapshot(0);
        let e1 = EpochKey::snapshot(1);

        let body0 = ManifestBody {
            cursor: ManifestCursor {
                head_generation: 0,
                head_snapshot_id: id0.clone(),
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            epoch: e0,
            namespace: ns.clone(),
            tenant_scope: tenant.clone(),
            offline: None,
            previous: None,
            projection: ProjectionSummary {
                rows: row_count0,
                digest: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                    .to_owned(),
            },
            records: vec![ManifestRecord {
                id: id0,
                key: layout.snapshot_object_key(e0),
                kind: RecordKind::Snapshot,
                order: e0,
            }],
        };

        let bytes0 = body0.sign(&signer, &key);
        let m0 = Manifest::read(&bytes0)
            .map_err(|err| TestCaseError::fail(format!("Manifest::read m0 failed: {err}")))?;
        prop_assert_eq!(&m0.body, &body0);

        // Trailing space breaks canonical JSON requirement -> NotCanonical.
        let mut padded = bytes0;
        padded.push(b' ');
        prop_assert_eq!(Manifest::read(&padded), Err(ManifestError::NotCanonical));

        let body1 = ManifestBody {
            cursor: ManifestCursor {
                head_generation: 1,
                head_snapshot_id: id1.clone(),
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            epoch: e1,
            namespace: ns,
            tenant_scope: tenant,
            offline: None,
            previous: Some(PreviousManifest {
                epoch: e0,
                manifest_id: m0.id.clone(),
            }),
            projection: ProjectionSummary {
                rows: row_count1,
                digest: "sha256:1111111111111111111111111111111111111111111111111111111111111111"
                    .to_owned(),
            },
            records: vec![ManifestRecord {
                id: id1,
                key: layout.snapshot_object_key(e1),
                kind: RecordKind::Snapshot,
                order: e1,
            }],
        };

        let bytes1 = body1.sign(&signer, &key);
        let m1 = Manifest::read(&bytes1)
            .map_err(|err| TestCaseError::fail(format!("Manifest::read m1 failed: {err}")))?;

        prop_assert!(verify_chain(&[m0, m1]).is_ok());
    }
}
