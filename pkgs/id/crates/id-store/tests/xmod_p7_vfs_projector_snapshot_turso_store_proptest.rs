#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `vfs_projector`,
//! `vfs_snapshot`, and `vfs_turso_store` (`Refs #4405`).

use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::{
    MAX_CHUNK, MAX_RETRIES, REFERENCE_FORMAT, ReferenceSignal, SignalKind,
};
use id_store::vfs_snapshot::{OrphanClass, read_snapshot, snapshot_digest};
use proptest::prelude::*;

fn ident(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn reference_signal_outbox_key_and_canonical_json_determinism(
        namespace in ident(1, 24),
        tenant_scope in ident(1, 24),
        locator in ident(1, 32),
        content_id in ident(1, 32),
        cause in ident(1, 32),
        gen_num in any::<u64>(),
        seq_num in any::<u64>(),
        is_assert in any::<bool>(),
    ) {
        prop_assert_eq!(REFERENCE_FORMAT, "atlas.vfs-reference/v1");
        prop_assert!(MAX_CHUNK > 0, "assertion failed");
        prop_assert!(MAX_RETRIES > 0, "assertion failed");

        let kind = if is_assert { SignalKind::Assert } else { SignalKind::Release };
        let expected_token = if is_assert { "assert" } else { "release" };
        prop_assert_eq!(kind.token(), expected_token);

        let epoch = EpochKey {
            generation: gen_num,
            rank: 0,
            sequence: seq_num,
        };
        let sig = ReferenceSignal {
            namespace: namespace.clone(),
            tenant_scope: tenant_scope.clone(),
            epoch,
            locator: locator.clone(),
            content_id: content_id.clone(),
            kind,
            cause: cause.clone(),
        };

        let (k_ns, k_ts, k_ep, k_loc, k_cid) = sig.outbox_key();
        prop_assert_eq!(k_ns, namespace.as_str());
        prop_assert_eq!(k_ts, tenant_scope.as_str());
        prop_assert_eq!(k_ep, epoch);
        prop_assert_eq!(k_loc, locator.as_str());
        prop_assert_eq!(k_cid, content_id.as_str());

        // Canonical serialization must be deterministic and valid JSON.
        let c1 = sig.canonical();
        let c2 = sig.canonical();
        prop_assert_eq!(&c1, &c2);
        let parsed: serde_json::Value = serde_json::from_str(&c1).unwrap();
        prop_assert_eq!(parsed, sig.to_json());
    }

    #[test]
    fn snapshot_digest_determinism_and_corrupt_parquet_rejection(
        payload in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assert_eq!(OrphanClass::AllDeleted.token(), "all-deleted");
        prop_assert_eq!(OrphanClass::NoFresh.token(), "no-fresh");

        let d1 = snapshot_digest(&payload);
        let d2 = snapshot_digest(&payload);
        prop_assert_eq!(&d1, &d2);
        prop_assert!(!d1.is_empty(), "assertion failed");

        // Arbitrary non-Parquet byte slices must fail closed without panicking.
        if payload.len() < 4 || &payload[..4] != b"PAR1" {
            prop_assert!(read_snapshot(&payload).is_err(), "assertion failed");
        }
    }
}
