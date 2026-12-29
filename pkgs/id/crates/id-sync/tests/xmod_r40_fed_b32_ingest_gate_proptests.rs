//! Run 40 property-based tests for `federation::slices::b32_ingest_gate` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `IngestGate::admit` applies uniform verification across all `IngressPath`
    /// values, enforces exact `FreshnessWindow` bounds, and rejects replays.
    #[test]
    fn b32_ingest_gate_path_invariance_replay_and_freshness_invariants(
        signer_seed in 1u8..=120,
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        scope in "[a-z0-9_-]{1,16}",
        issued_at in 10_000u64..100_000,
        max_age in 1u64..5_000,
        max_future_skew in 1u64..5_000,
        path1 in arb_ingress_path(),
        path2 in arb_ingress_path(),
    ) {
        let sk = signing_key(signer_seed);
        let vk = sk.verifying_key().to_bytes();

        let auth = SignerAuthorization {
            identity: "peer-a".to_owned(),
            verifying_key: vk,
            scopes: BTreeSet::from([scope.clone()]),
        };
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth], window);

        let env = sign_envelope(&sk, "peer-a", &scope, &payload, event_id, issued_at);
        prop_assert_eq!(env.payload_digest, payload_digest(&payload));

        // Stale boundary: now == issued_at + max_age + 1 fails with Stale.
        prop_assert_eq!(
            gate.admit(path1, &env, issued_at + max_age + 1),
            Err(RejectReason::Stale)
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Future skew boundary: now + max_future_skew < issued_at fails with FutureSkew.
        prop_assert_eq!(
            gate.admit(path1, &env, issued_at - max_future_skew - 1),
            Err(RejectReason::FutureSkew)
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Fresh admission succeeds and records event_id.
        let adm = gate.admit(path1, &env, issued_at + max_age).expect("fresh envelope admitted");
        prop_assert_eq!(adm.signer, "peer-a");
        prop_assert_eq!(adm.scope, scope);
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path1);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));

        // Replay over any ingress path fails with Replay.
        prop_assert_eq!(gate.admit(path2, &env, issued_at), Err(RejectReason::Replay));
    }

    /// `IngestGate::admit` fails closed on unsigned envelopes, unknown signers,
    /// signer-identity mismatches, bad signatures, semantic digest mismatches,
    /// and unauthorized scopes across every `IngressPath`.
    #[test]
    fn b32_ingest_gate_fail_closed_security_invariants(
        auth_seed in 1u8..=80,
        stranger_seed in 81u8..=160,
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        issued_at in 10_000u64..100_000,
        path in arb_ingress_path(),
    ) {
        let auth_sk = signing_key(auth_seed);
        let auth_vk = auth_sk.verifying_key().to_bytes();
        let stranger_sk = signing_key(stranger_seed);

        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-auth".to_owned(),
                verifying_key: auth_vk,
                scopes: BTreeSet::from(["allowed-scope".to_owned()]),
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );

        let valid = sign_envelope(&auth_sk, "peer-auth", "allowed-scope", &payload, event_id, issued_at);

        // 1. Unsigned fails with Unsigned.
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // 2. Unknown signer key fails with UnknownSigner.
        let stranger = sign_envelope(&stranger_sk, "peer-stranger", "allowed-scope", &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &stranger, issued_at), Err(RejectReason::UnknownSigner));

        // 3. Bound key claiming wrong identity fails with SignerMismatch.
        let impersonation = sign_envelope(&auth_sk, "peer-other", "allowed-scope", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &impersonation, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "peer-other".to_owned(),
                bound_to: "peer-auth".to_owned(),
            })
        );

        // 4. Flipped signature bit fails with InvalidSignature.
        let mut bad_sig = valid.clone();
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, issued_at), Err(RejectReason::InvalidSignature));

        // 5. Digest mismatch fails with SemanticInvalid (re-signed with wrong digest).
        let mut bad_digest = valid;
        bad_digest.payload_digest[0] ^= 0xFF;
        // Re-sign over the mismatched digest so signature check passes and semantic check fires.
        use ed25519_dalek::Signer as _;
        let pre = bad_digest.preimage();
        bad_digest.signature = Some(auth_sk.sign(&pre).to_bytes());
        prop_assert_eq!(gate.admit(path, &bad_digest, issued_at), Err(RejectReason::SemanticInvalid));

        // 6. Unauthorized scope fails with NotAuthorized.
        let unauth_scope = sign_envelope(&auth_sk, "peer-auth", "forbidden-scope", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &unauth_scope, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "forbidden-scope".to_owned(),
            })
        );

        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
