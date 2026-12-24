//! Audit property-based tests for `federation::slices::b32_ingest_gate`
//! (Run 64, `20261224-203632`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b32_ingest_gate_enforces_identical_rules_across_all_ingress_paths(
        key_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        scope in "[a-z0-9_-]{1,16}",
        now in 10_000_u64..1_000_000,
        max_age in 10_u64..1_000,
        max_future in 10_u64..1_000,
        path_idx in 0_usize..5,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let vk_bytes = sk.verifying_key().to_bytes();
        let path = IngressPath::ALL[path_idx];
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_future,
        };

        // Empty gate fails closed with UnknownSigner.
        let env = sign_envelope(&sk, "alice", &scope, &payload, event_id, now);
        let mut closed_gate = IngestGate::new(Vec::new(), freshness);
        prop_assert_eq!(closed_gate.signer_count(), 0);
        prop_assert_eq!(closed_gate.admit(path, &env, now), Err(RejectReason::UnknownSigner));
        prop_assert_eq!(closed_gate.admitted_count(), 0);

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: vk_bytes,
            scopes,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), freshness);

        // 1. Unsigned envelope is refused on every path (including Local).
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. Claimed identity mismatch is refused before signature check.
        let mismatch_env = sign_envelope(&sk, "bob", &scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &mismatch_env, now),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 3. Tampered signature is refused with InvalidSignature.
        let mut bad_sig = env.clone();
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= 0xFF;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 4. Empty payload or mismatched digest is refused with SemanticInvalid.
        let empty_payload_env = sign_envelope(&sk, "alice", &scope, &[], event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_payload_env, now),
            Err(RejectReason::SemanticInvalid)
        );
        let mut bad_payload = env.clone();
        bad_payload.payload[0] ^= 0x01;
        prop_assert_eq!(
            gate.admit(path, &bad_payload, now),
            Err(RejectReason::SemanticInvalid)
        );

        // 5. Unauthorized scope is refused with NotAuthorized.
        let other_scope = format!("{scope}-unauth");
        let unauth_env = sign_envelope(&sk, "alice", &other_scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, now),
            Err(RejectReason::NotAuthorized { scope: other_scope })
        );

        // 6. Freshness boundaries: FutureSkew and Stale.
        let future_env = sign_envelope(
            &sk,
            "alice",
            &scope,
            &payload,
            event_id,
            now.saturating_add(max_future).saturating_add(1),
        );
        let future_res = gate.admit(path, &future_env, now);
        prop_assert_eq!(future_res, Err(RejectReason::FutureSkew));
        prop_assert!(RejectReason::FutureSkew.is_freshness_error());

        let stale_env = sign_envelope(
            &sk,
            "alice",
            &scope,
            &payload,
            event_id,
            now.saturating_sub(max_age).saturating_sub(1),
        );
        let stale_res = gate.admit(path, &stale_env, now);
        prop_assert_eq!(stale_res, Err(RejectReason::Stale));
        prop_assert!(RejectReason::Stale.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 0);

        // 7. Valid envelope admits once and records digest; second attempt is Replay.
        let admission = gate.admit(path, &env, now).unwrap();
        prop_assert_eq!(admission.signer, "alice");
        prop_assert_eq!(admission.scope, scope);
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        let replay = gate.admit(IngressPath::Remote, &env, now);
        prop_assert_eq!(replay, Err(RejectReason::Replay));
        prop_assert!(RejectReason::Replay.is_replay());
    }

    #[test]
    fn b32_freshness_window_is_within_uses_saturating_bounds(
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
    }
}
