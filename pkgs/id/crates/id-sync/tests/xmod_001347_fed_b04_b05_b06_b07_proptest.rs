//! Cross-module property-based tests for `b04_signature_suites`, `b05_signer_binding`,
//! `b06_rejection_events`, and `b07_conflict_report` (`id-sync` audit batch `20261224-001347`).
//!
//! Covers signature-suite preimage injectivity and allowlist behavior, signer-key
//! binding & identity-mismatch refusal, `ObservedGate` hash-chained rejection log
//! tamper detection, and `b07` `conflict_key` / `policy_digest` permutation invariance.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b04_signature_suites::{
    KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, known_suite, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, Visibility, policy_digest as b06_policy_digest, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::{
    RetentionPolicy, conflict_key, policy_digest as b07_policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn arb_signer() -> impl Strategy<Value = SignerAuthorization> {
    (
        "[a-z]{3,10}",
        prop::array::uniform32(any::<u8>()),
        prop::collection::btree_set("[a-z]{2,8}", 1..4),
    )
        .prop_map(|(identity, verifying_key, scopes)| SignerAuthorization {
            identity,
            verifying_key,
            scopes,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `b04` `signing_preimage` is domain-prefixed and injective; `b05` `BindingRegistry`
    /// binds keys idempotently for the same identity, rejects conflicting identities, and
    /// `verify_bound_signature` / `verify_signature_presence` verify strictly under the bound key.
    #[test]
    fn b04_preimage_and_b05_bound_signature_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        id_a in "[a-z][a-z0-9:_-]{2,14}",
        id_b in "[a-z][a-z0-9:_-]{2,14}",
        body_a in prop::collection::vec(any::<u8>(), 1..64),
        body_b in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(id_a != id_b);
        prop_assume!(body_a != body_b);

        // Known suite check and preimage injectivity.
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(!KNOWN_SUITES.is_empty());
        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_ne!(&pre_a, &pre_b);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        reg.bind(&id_a, vk_a).unwrap();
        // Idempotent rebind for identical (identity, key).
        reg.bind(&id_a, vk_a).unwrap();
        prop_assert_eq!(reg.bindings().len(), 1);

        let sig_a = sk_a.sign(&pre_a).to_bytes();
        prop_assert!(verify_signature_presence(&vk_a, &pre_a, &sig_a).is_ok());
        prop_assert_eq!(
            verify_signature_presence(&vk_b, &pre_a, &sig_a),
            Err(BindingError::BadSignature)
        );

        let verified = verify_bound_signature(&reg, &id_a, &vk_a, &pre_a, &sig_a).unwrap();
        prop_assert_eq!(verified.identity, id_a);
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk_a));

        // Claiming a different identity with the same key fails.
        prop_assert!(verify_bound_signature(&reg, &id_b, &vk_a, &pre_a, &sig_a).is_err());
        // Unbound key fails.
        prop_assert!(verify_bound_signature(&reg, &id_b, &vk_b, &pre_a, &sig_a).is_err());
    }

    /// `b06::ObservedGate` leaves the rejection log untouched on admission, appends
    /// hash-chained `Visibility::LocalOnly` events on refusal, and `verify_chain`
    /// detects sequence or link tampering.
    #[test]
    fn b06_observed_gate_chains_refusals_and_detects_tamper(
        key_seed in any::<[u8; 32]>(),
        event_ok in any::<[u8; 32]>(),
        event_bad in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        issued_at in 1_000u64..100_000u64,
        path_idx in 0usize..5usize,
    ) {
        prop_assume!(event_ok != event_bad);
        let sk = SigningKey::from_bytes(&key_seed);
        let auth = SignerAuthorization {
            identity: "node:alice".to_owned(),
            verifying_key: sk.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/main".to_owned()]),
        };
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);
        let path = IngressPath::ALL[path_idx];

        // Valid envelope admits cleanly without adding a rejection event.
        let env_ok = sign_envelope(&sk, "node:alice", "sync/main", &payload, event_ok, issued_at);
        prop_assert!(gate.admit(path, &env_ok, issued_at).is_ok());
        prop_assert_eq!(gate.log().len(), 0);

        // Unsigned envelope is refused and appended to the hash chain starting at GENESIS.
        let unsigned = Envelope {
            signer: "node:alice".to_owned(),
            verifying_key: sk.verifying_key().to_bytes(),
            signature: None,
            scope: "sync/main".to_owned(),
            payload: payload.clone(),
            payload_digest: payload_digest(&payload),
            event_id: event_bad,
            issued_at,
        };
        prop_assert_eq!(
            gate.admit(path, &unsigned, issued_at),
            Err(RejectReason::Unsigned)
        );
        prop_assert_eq!(gate.log().len(), 1);
        let events = gate.log().events();
        prop_assert_eq!(events[0].prev, GENESIS);
        prop_assert_eq!(events[0].visibility, Visibility::LocalOnly);
        prop_assert!(gate.log().verify_chain().is_ok());

        // Tampering with sequence or prev link breaks `verify_chain`.
        let mut bad_seq = events.to_vec();
        bad_seq[0].sequence = 99;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        let mut bad_prev = events.to_vec();
        bad_prev[0].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_prev), Err(ChainError::Link(0)));
    }

    /// `b06` and `b07` `policy_digest` are signer-order invariant and sensitive to
    /// freshness/retention changes; `b07::conflict_key` is order- and duplicate-invariant.
    #[test]
    fn b06_and_b07_policy_digest_and_conflict_key_invariance(
        signers in prop::collection::vec(arb_signer(), 1..6),
        versions in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..6),
        max_age in 1u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
        retain_for in 10u64..100_000u64,
    ) {
        let mut reversed_signers = signers.clone();
        reversed_signers.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };
        let retention_other = RetentionPolicy {
            retain_for: retain_for.saturating_add(1),
        };

        prop_assert_eq!(
            b06_policy_digest(&signers, freshness),
            b06_policy_digest(&reversed_signers, freshness)
        );
        prop_assert_eq!(
            b07_policy_digest(&signers, freshness, retention),
            b07_policy_digest(&reversed_signers, freshness, retention)
        );
        prop_assert_ne!(
            b07_policy_digest(&signers, freshness, retention),
            b07_policy_digest(&signers, freshness, retention_other)
        );

        let mut reversed_versions = versions.clone();
        reversed_versions.reverse();
        let mut duplicated_versions = versions.clone();
        duplicated_versions.push(versions[0]);

        let k1 = conflict_key(&versions);
        prop_assert_eq!(k1, conflict_key(&reversed_versions));
        prop_assert_eq!(k1, conflict_key(&duplicated_versions));
    }
}
