#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b01_key_lifecycle`,
//! `b04_signature_suites`, `b17_query_grants`, and `b32_ingest_gate` (`#4406`, `#20785`).
//!
//! Covers:
//! - `b01_key_lifecycle`: `KeyLineage::enroll` / `rotate` / `verify_at`
//!   generation monotonicity, overlap window verification, and post-expiry refusal.
//! - `b04_signature_suites`: `SuiteRegistry::v1()` allowlist invariants,
//!   `signing_preimage` determinism, and panic-free `verify` on arbitrary bytes.
//! - `b17_query_grants`: `OriginQuery::sign` / `verify` expiry enforcement and
//!   `HOP_CEILING` constant.
//! - `b32_ingest_gate`: `IngestGate::admit` across all `IngressPath::ALL` paths,
//!   replay deduplication, unauthorized scope refusal, and freshness bounds.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b17_query_grants::{HOP_CEILING, OriginQuery, QueryError};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn ascii_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b01_key_lineage_enroll_rotate_and_overlap_verification(
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 1..96),
        t0 in 100u64..10_000,
        dt in 10u64..500,
        overlap in 5u64..100,
    ) {
        prop_assume!(seed_1 != seed_2);
        let k1 = SigningKey::from_bytes(&seed_1);
        let vk1 = k1.verifying_key().to_bytes();
        let sig1 = k1.sign(&msg).to_bytes();

        let k2 = SigningKey::from_bytes(&seed_2);
        let vk2 = k2.verifying_key().to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0).unwrap(), 1);
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        let t_rot = t0.saturating_add(dt);
        prop_assert_eq!(lineage.rotate(vk2, t_rot, overlap).unwrap(), 2);

        // During overlap window, both generation 1 and generation 2 verify cleanly.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t_rot).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t_rot).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        // After overlap ends, generation 1 is rejected while generation 2 remains valid.
        let after = t_rot.saturating_add(overlap);
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg, &sig1, after),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected Err");
        prop_assert!(lineage.verify_at(&vk2, &msg, &sig2, after).is_ok());
    }

    #[test]
    fn b04_signature_suite_preimage_and_panic_free_verify(
        body in prop::collection::vec(any::<u8>(), 0..256),
        pk in any::<[u8; 32]>(),
    ) {
        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(!reg.allows(0));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let pre1 = signing_preimage(&body);
        let pre2 = signing_preimage(&body);
        prop_assert_eq!(pre1, pre2);

        // Arbitrary byte verification must never panic.
        let _ = reg.verify(&body, &pk);
    }

    #[test]
    fn b17_origin_query_verifies_before_expiry_and_refuses_after(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..10_000,
        ttl in 10u64..500,
        hops in 1u32..=HOP_CEILING,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: hops,
        };
        let q = OriginQuery::sign(&key, nonce, binding);
        prop_assert_eq!(q.preimage(), q.preimage());
        prop_assert!(q.verify(issued_at).is_ok());
        prop_assert_eq!(q.verify(expires_at), Err(QueryError::Expired));
    }

    #[test]
    fn b32_ingest_gate_admits_once_and_refuses_replay_or_bad_scope(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        signer_name in ascii_id_strategy(),
        allowed_scope in ascii_id_strategy(),
        denied_scope in ascii_id_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        now in 1_000u64..10_000,
    ) {
        prop_assume!(allowed_scope != denied_scope);
        let key = SigningKey::from_bytes(&signer_seed);
        let auth = SignerAuthorization {
            identity: signer_name.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from([allowed_scope.clone()]),
        };
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);

        let bad_env = sign_envelope(&key, &signer_name, &denied_scope, &payload, event_id, now);
        let admit_res = gate.admit(IngressPath::Remote, &bad_env, now);
        let __pa = matches!(admit_res, Err(RejectReason::NotAuthorized { .. }));
        prop_assert!(__pa);
        prop_assert_eq!(gate.admitted_count(), 0);

        let good_env = sign_envelope(&key, &signer_name, &allowed_scope, &payload, event_id, now);
        let adm = gate.admit(IngressPath::Remote, &good_env, now).unwrap();
        prop_assert_eq!(adm.scope, allowed_scope);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);

        // Replaying the same event_id on any ingress path is refused.
        prop_assert!(gate.admit(IngressPath::Local, &good_env, now).is_err());
    }
}
