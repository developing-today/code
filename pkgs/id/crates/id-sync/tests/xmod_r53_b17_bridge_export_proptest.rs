//! Run 53 cross-module property tests for `federation::slices::b17_query_grants`
//! and `bridge_export` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use id_sync::federation::slices::b17_query_grants::{
    ChainError, HOP_CEILING, OriginQuery, QueryError, RelayGrant, verify_chain,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

proptest! {
    #[test]
    fn b17_origin_query_hop_bound_and_expiry_invariants(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        issued_at in 100u64..10_000u64,
        ttl in 0u64..5_000u64,
        max_hops in 0u32..16u32,
        now_offset in 0u64..6_000u64,
    ) {
        let sk = SigningKey::from_bytes(&origin_seed);
        let query = OriginQuery::sign(
            &sk,
            nonce,
            QueryBinding {
                query_digest: [0x42u8; 32],
                scope: b"scope-x".to_vec(),
                issued_at,
                expires_at: issued_at + ttl,
                initial_max_hops: max_hops,
            },
        );
        let now = issued_at + now_offset;
        let res = query.verify(now);
        if max_hops == 0 || max_hops > HOP_CEILING {
            prop_assert_eq!(res, Err(QueryError::HopBound));
        } else if ttl == 0 || now >= issued_at + ttl {
            prop_assert_eq!(res, Err(QueryError::Expired));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn b17_relay_grant_chain_depth_and_expiry_monotonicity(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        max_hops in 1u32..=4u32,
        g2_extends_expiry in any::<bool>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let leaf_sk = SigningKey::from_bytes(&leaf_seed);
        let pk1 = r1_sk.verifying_key().to_bytes();
        let pk2 = r2_sk.verifying_key().to_bytes();
        let pk_leaf = leaf_sk.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2 && pk2 != pk_leaf && pk1 != pk_leaf);

        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            QueryBinding {
                query_digest: [0x55u8; 32],
                scope: b"scope-y".to_vec(),
                issued_at: 100,
                expires_at: 1_000,
                initial_max_hops: max_hops,
            },
        );

        let g1 = RelayGrant::issue(&r1_sk, &query, None, pk2, 800);
        let g2_exp = if g2_extends_expiry { 900 } else { 700 };
        let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), pk_leaf, g2_exp);

        let res = verify_chain(&query, &[g1, g2], 200);
        if max_hops < 2 {
            prop_assert!(matches!(res, Err(ChainError::HopBudgetExceeded { .. })), "expected Err");
        } else if g2_extends_expiry {
            prop_assert!(matches!(res, Err(ChainError::ExpiryExtended { .. })), "expected Err");
        } else {
            let path = res.expect("valid 2-hop chain verifies");
            prop_assert_eq!(path.depth(), 2);
            prop_assert!(path.visits(&pk1));
            prop_assert!(path.visits(&pk2));
            prop_assert_eq!(path.can_forward(), max_hops > 2);
        }
    }

    #[test]
    fn bridge_export_page_limit_is_clamped_and_monotonic(
        max_event_bytes in 0usize..1_000_000usize,
        resp_a in 0usize..10_000_000usize,
        resp_b in 0usize..10_000_000usize,
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            max_batch_events: 100,
            max_batch_bytes: 1_000_000,
            max_want_ids: 100,
        };
        let lo = resp_a.min(resp_b);
        let hi = resp_a.max(resp_b);
        let lim_lo = export_page_limit(&limits, lo);
        let lim_hi = export_page_limit(&limits, hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_lo));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_hi));
        prop_assert!(lim_lo <= lim_hi);
    }

    #[test]
    fn bridge_export_wire_structs_json_roundtrip(
        hash in "[a-f0-9]{64}",
        signer in "[a-f0-9]{64}",
        signature in "[a-f0-9]{128}",
        blob_refs in prop::collection::vec("[a-f0-9]{64}", 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let obj_json = serde_json::to_string(&obj).expect("serialize ExportObjectWire");
        let obj_rt: ExportObjectWire = serde_json::from_str(&obj_json).expect("deserialize ExportObjectWire");
        prop_assert_eq!(obj_rt, obj);

        let blob = ExportBlobWire { hash, bytes };
        let blob_json = serde_json::to_string(&blob).expect("serialize ExportBlobWire");
        let blob_rt: ExportBlobWire = serde_json::from_str(&blob_json).expect("deserialize ExportBlobWire");
        prop_assert_eq!(blob_rt, blob);
    }
}
