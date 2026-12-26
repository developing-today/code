//! Additive cross-module property tests for `canonical_envelope` and
//! `relay_ingest` (Run 20261224-212545, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, PayloadV1, ReplyRouteV1,
};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_reply_route_canonical_roundtrip_and_hash_determinism(
        adapter in "[a-z0-9-]{1,24}",
        address in prop::collection::vec(any::<u8>(), 0..48),
        min_security_tier in 0u8..=3u8,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..24)),
        extra_byte in any::<u8>(),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().expect("encode reply route");
        let decoded = ReplyRouteV1::decode(&encoded).expect("decode reply route");
        prop_assert_eq!(decoded, route.clone());

        let h1 = route.hash().expect("hash 1");
        let h2 = route.hash().expect("hash 2");
        prop_assert_eq!(h1, h2);

        let mut trailing = encoded;
        trailing.push(extra_byte);
        prop_assert!(matches!(ReplyRouteV1::decode(&trailing), Err(EnvelopeError::Malformed(_))), "expected Err(EnvelopeError::Malformed)");
    }

    #[test]
    fn prop_canonical_envelope_sign_verify_and_admission_invariants(
        root_seed in 1u8..=100u8,
        delegate_seed in 101u8..=200u8,
        use_delegation in any::<bool>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        not_before_ms in 1_000u64..50_000u64,
        window_ms in 100u64..20_000u64,
        nonce in 1u64..10_000u64,
    ) {
        let root_key = signing_key(root_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let expires_at_ms = not_before_ms.saturating_add(window_ms);

        let base_chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: vec!["sync.read".to_owned(), "sync.write".to_owned()],
            root_expires_at_ms: expires_at_ms,
            links: Vec::new(),
        };

        let (signer_key, chain) = if use_delegation {
            let del_key = signing_key(delegate_seed);
            let del_pub = del_key.verifying_key().to_bytes();
            let mut delegated = base_chain.clone();
            delegated
                .delegate(
                    &root_key,
                    del_pub,
                    vec!["sync.read".to_owned()],
                    expires_at_ms,
                )
                .expect("valid delegation");
            (del_key, delegated)
        } else {
            (root_key, base_chain)
        };

        prop_assert_eq!(chain.verify(), Ok(()));
        let issuer = chain.holder();
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: chain.clone(),
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms,
            expires_at_ms,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload),
        };

        let env = fields.sign(&signer_key).expect("sign canonical envelope");
        prop_assert_eq!(env.verify(), Ok(()));

        let bytes = env.encode().expect("encode envelope");
        let decoded = CanonicalEnvelopeV1::decode(&bytes).expect("decode envelope");
        prop_assert_eq!(decoded.clone(), env.clone());
        prop_assert_eq!(decoded.content_hash().expect("hash"), env.content_hash().expect("hash"));

        let mut admission = Admission::new();
        let before = not_before_ms.saturating_sub(1);
        prop_assert_eq!(
            admission.admit(&env, before, |_| false),
            Err(AdmissionError::NotYetValid(not_before_ms))
        );

        let live_now = not_before_ms;
        prop_assert_eq!(admission.admit(&env, live_now, |_| false), Ok(Admitted::Fresh));
        prop_assert_eq!(admission.admit(&env, live_now, |_| false), Ok(Admitted::Duplicate));

        let after_exp = expires_at_ms.saturating_add(1);
        prop_assert_eq!(
            admission.admit(&env, after_exp, |_| false),
            Err(AdmissionError::Expired(expires_at_ms))
        );

        let root_cap = chain.root_cap_id().expect("root cap id");
        prop_assert_eq!(
            admission.admit(&env, live_now, |id| *id == root_cap),
            Err(AdmissionError::Revoked(root_cap))
        );
    }

    #[test]
    fn prop_relay_ingest_metrics_rates_and_deltas_invariants(
        f1 in 0u64..100_000u64,
        d1 in 0u64..100_000u64,
        dec1 in 0u64..100_000u64,
        b1 in 0u64..100_000u64,
        g1 in 0u64..100_000u64,
        df in 0u64..100_000u64,
        dd in 0u64..100_000u64,
        ddec in 0u64..100_000u64,
        db in 0u64..100_000u64,
        dg in 0u64..100_000u64,
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let earlier = RelayIngestMetrics {
            forwarded: f1,
            duplicates: d1,
            decode_refused: dec1,
            boundary_refused: b1,
            gate_refused: g1,
        };
        let later = RelayIngestMetrics {
            forwarded: f1.saturating_add(df),
            duplicates: d1.saturating_add(dd),
            decode_refused: dec1.saturating_add(ddec),
            boundary_refused: b1.saturating_add(db),
            gate_refused: g1.saturating_add(dg),
        };

        prop_assert_eq!(earlier.total_refused(), dec1 + b1 + g1);
        prop_assert_eq!(earlier.total_received(), f1 + d1 + dec1 + b1 + g1);
        prop_assert_eq!(earlier.is_empty(), earlier.total_received() == 0);

        let acc_bps = later.acceptance_rate_bps();
        let ref_bps = later.refusal_rate_bps();
        prop_assert!(acc_bps <= 10_000);
        prop_assert!(ref_bps <= 10_000);
        prop_assert!(acc_bps + ref_bps <= 10_000);

        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.forwarded, df);
        prop_assert_eq!(delta.duplicates, dd);
        prop_assert_eq!(delta.decode_refused, ddec);
        prop_assert_eq!(delta.boundary_refused, db);
        prop_assert_eq!(delta.gate_refused, dg);

        let self_delta = earlier.delta_since(&earlier);
        prop_assert!(self_delta.is_empty());
    }
}
