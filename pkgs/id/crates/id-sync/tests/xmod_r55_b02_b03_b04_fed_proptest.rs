#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `federation::slices::b02_key_revocation`,
//! `b03_replay_guard`, and `b04_signature_suites` (Run 55, Refs #4406).
//!
//! ABI boundary note: pure Rust property-based test suite for `id-sync`
//! federation slices (`b02_key_revocation`, `b03_replay_guard`,
//! `b04_signature_suites`). Exports no FFI symbols or Roc host shims;
//! host ABI contracts live in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RecordStatus, RevalidationEvidence, RevalidationMethod, RevocationError,
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b04_signature_suites::{
    KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite,
    signing_preimage,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn id32(seed: u64, tag: u8) -> [u8; 32] {
    let mut out = [tag; 32];
    out[..8].copy_from_slice(&seed.to_be_bytes());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_b02_revocation_interval_admission_and_revalidation_invariants(
        key_seed in 1u8..120,
        witness_key_seed in 121u8..240,
        admitted_at in 100u64..10_000,
        window_len in 10u64..500,
        reason in arb_reason(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let key_bytes = SigningKey::from_bytes(&[key_seed; 32]).verifying_key().to_bytes();
        let witness_sk = SigningKey::from_bytes(&[witness_key_seed; 32]);
        let witness_vk = witness_sk.verifying_key().to_bytes();
        let peer = "peer-alpha".to_owned();

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(reg.admission_decision(&key_bytes, &peer, admitted_at), Decision::Allow);

        reg.admit(
            "rec-1".to_owned(),
            key_bytes,
            peer.clone(),
            admitted_at,
            1,
            Some(admitted_at),
            payload.clone(),
        )
        .expect("initial admission succeeds");

        // Duplicate record ID is rejected.
        prop_assert_eq!(
            reg.admit(
                "rec-1".to_owned(),
                key_bytes,
                peer.clone(),
                admitted_at + 1,
                1,
                None,
                payload.clone(),
            ),
            Err(RevocationError::DuplicateRecordId("rec-1".to_owned()))
        );

        // Inverted interval is rejected.
        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: admitted_at + 10,
            effective_until: Some(admitted_at + 5),
            reason,
            recorded_at: admitted_at + 10,
        };
        prop_assert!(!inverted.interval_valid());
        prop_assert!(matches!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err");

        // Valid revocation covering admitted_at affects rec-1.
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: admitted_at,
            effective_until: Some(admitted_at + window_len),
            reason,
            recorded_at: admitted_at + 1,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(rev.covers(admitted_at));
        prop_assert!(!rev.covers(admitted_at + window_len));

        let affected = reg.apply_revocation(rev).expect("valid revocation applies");
        prop_assert_eq!(affected, vec!["rec-1".to_owned()]);
        prop_assert_eq!(reg.active_revocations_at(admitted_at), 1);
        prop_assert_eq!(
            reg.admission_decision(&key_bytes, &peer, admitted_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key_bytes, &peer, admitted_at),
            Decision::Deny(DenyReason::RevokedKey)
        );

        // Revalidation via fresh re-attestation by an unrevoked witness key succeeds.
        let sig = witness_sk.sign(&payload).to_bytes();
        let method = reg
            .revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: witness_vk,
                    signature: sig,
                },
                admitted_at + 2,
            )
            .expect("re-attestation revalidates affected record");
        prop_assert_eq!(method, RevalidationMethod::Reattestation);

        let rec = reg.find_record("rec-1").unwrap();
        prop_assert!(rec.status.is_releasable());
        prop_assert!(matches!(rec.status, RecordStatus::Revalidated { .. }), "expected Revalidated");

        let summary = reg.summary_at(admitted_at);
        prop_assert_eq!(summary.total_revocations, 1);
        prop_assert_eq!(summary.active_revocations, 1);
        prop_assert_eq!(summary.total_records, 1);
        prop_assert_eq!(summary.revalidated_records, 1);
        prop_assert_eq!(reg.releasable_count(), 1);
        prop_assert_eq!(reg.quarantined_count(), 0);
    }

    #[test]
    fn prop_b03_replay_guard_freshness_replay_and_capacity_invariants(
        max_age in 10u64..500,
        max_future_skew in 0u64..100,
        now in 1_000u64..50_000,
        id_seed in 1u64..10_000,
        payload_seed in 1u64..10_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 2);
        prop_assert_eq!(guard.capacity(), 2);
        prop_assert_eq!(guard.remaining_capacity(), 2);
        prop_assert!(!guard.is_saturated());
        prop_assert_eq!(guard.highest_now(), None);

        // All-zero event ID is rejected as MalformedEnvelope.
        let zero_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: id32(payload_seed, 0x11),
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(zero_ev, now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err");

        // Event further ahead than max_future_skew is NotYetValid.
        let future_ev = PresentedEvent {
            event_id: id32(id_seed, 0x01),
            payload_digest: id32(payload_seed, 0x11),
            issued_at: now + max_future_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_ev, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected Err");

        // Event older than max_age is Expired.
        let old_ev = PresentedEvent {
            event_id: id32(id_seed, 0x02),
            payload_digest: id32(payload_seed, 0x11),
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(
            guard.admit(old_ev, now),
            Err(ReplayError::Expired { .. })
        ), "expected Err");

        // Fresh event admits cleanly and records fresh_until.
        let ev1 = PresentedEvent {
            event_id: id32(id_seed, 0x03),
            payload_digest: id32(payload_seed, 0x22),
            issued_at: now,
        };
        let accepted = guard.admit(ev1.clone(), now).expect("fresh event admits");
        prop_assert_eq!(accepted.event_id, ev1.event_id);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(now));
        prop_assert!(guard.contains(&ev1.event_id));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 1);
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Exact replay is rejected with ReplayError::Replay.
        let replay_err = guard.admit(ev1, now).unwrap_err();
        prop_assert!(matches!(replay_err, ReplayError::Replay { .. }), "expected Replay");
        prop_assert!(!replay_err.is_capacity_or_clock_fault());
        prop_assert!(!replay_err.as_str().is_empty());
    }

    #[test]
    fn prop_b04_signature_suite_registry_and_preimage_invariants(
        suite_id in any::<u16>(),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(reg.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert_eq!(
            known_suite(suite_id).is_some(),
            KNOWN_SUITES.iter().any(|s| s.id == suite_id)
        );
        prop_assert_eq!(reg.allows(suite_id), suite_id == SUITE_ED25519_DET_CBOR_V1);

        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!empty_reg.allows(SUITE_ED25519_DET_CBOR_V1));

        let preimage = signing_preimage(&body);
        prop_assert!(preimage.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert!(preimage.ends_with(&body));
        prop_assert_eq!(preimage.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
    }
}
