//! Cross-module property-based tests for `id-sync` federation slices
//! `b22_loop_inform` and `b05_signer_binding` (Run 58, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn loop_informer_run_duplicate_loop_and_notice_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        qdigest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 1_000_u64..100_000,
        ttl in 100_u64..10_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peer_a_pub = peer_a_key.verifying_key().to_bytes();
        let peer_b_pub = peer_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a_pub != peer_b_pub);

        let binding = QueryBinding {
            query_digest: qdigest,
            scope: b"scope-r58".to_vec(),
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 5,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 60);
        prop_assert_eq!(informer.peer(), peer_a_pub);
        prop_assert!(informer.inform_duplicates());

        // Unaddressed direct arrival is refused.
        prop_assert_eq!(
            informer.arrive(&query, &[], false, issued_at + 1),
            Arrival::Refused(Refusal::NotAddressed)
        );

        // First addressed direct arrival runs.
        let first = informer.arrive(&query, &[], true, issued_at + 1);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());

        // Second arrival while in-flight emits DuplicateInFlight notice that verifies.
        let dup_in_flight = informer.arrive(&query, &[], true, issued_at + 2);
        prop_assert!(!dup_in_flight.should_run());
        let notice = dup_in_flight.notice().unwrap();
        prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert!(!notice.kind.is_loop());
        prop_assert_eq!(verify_notice(&query, notice), Ok(()));

        // Completing the query causes subsequent repeats to carry the cached outcome.
        informer.complete(&query, outcome).unwrap();
        let dup_done = informer.arrive(&query, &[], true, issued_at + 3);
        let done_notice = dup_done.notice().unwrap();
        prop_assert_eq!(done_notice.kind, NoticeKind::DuplicateCompleted { outcome });
        prop_assert_eq!(verify_notice(&query, done_notice), Ok(()));

        // Turning off duplicate notices suppresses the notice while staying Duplicate.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let quiet_dup = informer.arrive(&query, &[], true, issued_at + 4);
        prop_assert!(matches!(quiet_dup, Arrival::Duplicate { completed: Some(o), notice: None } if o == outcome), "expected Duplicate");

        // A relay chain peer_a -> peer_b -> peer_a is detected as a Loop with verifiable evidence.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_pub, issued_at + ttl);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_pub, issued_at + ttl);
        let looped = informer.arrive(&query, &[g1, g2], true, issued_at + 5);
        prop_assert!(!looped.should_run());
        let loop_notice = looped.notice().unwrap();
        prop_assert_eq!(loop_notice.kind, NoticeKind::Loop);
        prop_assert!(loop_notice.kind.is_loop());
        prop_assert_eq!(verify_notice(&query, loop_notice), Ok(()));
    }

    #[test]
    fn signer_binding_registry_and_bound_signature_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        id_a in "[a-z0-9_]{1,16}",
        id_b in "[a-z0-9_]{1,16}",
        preimage in proptest::collection::vec(any::<u8>(), 0..128),
        seq in 1_u64..1000,
    ) {
        prop_assume!(id_a != id_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();
        prop_assume!(pub_a != pub_b);

        let fp_a = key_fingerprint(&pub_a);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert!(fp_a.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        let sig_a = key_a.sign(&preimage).to_bytes();
        prop_assert_eq!(verify_signature_presence(&pub_a, &preimage, &sig_a), Ok(()));

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        // Unbound key fails closed even with a cryptographically valid signature.
        let unbound = verify_bound_signature(&reg, &id_a, &pub_a, &preimage, &sig_a).unwrap_err();
        prop_assert!(matches!(unbound, BindingError::UnboundKey { .. }), "expected UnboundKey");
        prop_assert!(unbound.is_identity_failure());

        // Bind pub_a -> id_a (idempotent on repeat, rejects rebinding to id_b).
        prop_assert_eq!(reg.bind(&id_a, pub_a), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, pub_a), Ok(()));
        prop_assert!(matches!(
            reg.bind(&id_b, pub_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err");
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.is_bound(&id_a, &pub_a));
        prop_assert_eq!(reg.identity_for(&pub_a), Some(id_a.as_str()));

        // Bound verification succeeds for id_a and fails with IdentityMismatch for id_b.
        let verified = verify_bound_signature(&reg, &id_a, &pub_a, &preimage, &sig_a).unwrap();
        prop_assert_eq!(verified.identity, id_a.clone());
        prop_assert_eq!(verified.key_fingerprint, fp_a);

        let mismatch = verify_bound_signature(&reg, &id_b, &pub_a, &preimage, &sig_a).unwrap_err();
        prop_assert!(matches!(mismatch, BindingError::IdentityMismatch { .. }), "expected IdentityMismatch");
        prop_assert!(mismatch.is_identity_failure());

        // Bad signature under bound key returns BadSignature (not an identity failure).
        let mut bad_sig = sig_a;
        bad_sig[0] ^= 0xFF;
        let bad_err = verify_bound_signature(&reg, &id_a, &pub_a, &preimage, &bad_sig).unwrap_err();
        prop_assert_eq!(bad_err.clone(), BindingError::BadSignature);
        prop_assert!(!bad_err.is_identity_failure());

        // Retiring identity removes its keys.
        prop_assert_eq!(reg.retire_identity(&id_a), 1);
        prop_assert!(reg.is_empty());

        // Legacy preimage encoding is deterministic JSON.
        let body_val = serde_json::json!({"ok": true});
        let legacy = LegacyBodyV1 {
            author: &id_a,
            seq,
            prev: "",
            kind: "note",
            body: &body_val,
            after: &[],
        };
        let p1 = legacy_preimage_v1(&legacy).unwrap();
        let p2 = legacy_preimage_v1(&legacy).unwrap();
        prop_assert_eq!(p1, p2);
    }
}
