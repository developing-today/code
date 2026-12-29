//! Property-based tests for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Covers `RejectionEvent` deterministic digests, `verify_chain` gap-free hash-chain
//! invariants and tamper/sequence/link error detection, `reason_class` membership in
//! `REASON_CLASSES`, and `policy_digest` order invariance over signer authorizations.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, REASON_CLASSES, RejectionEvent, Visibility, policy_digest,
    reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Remote),
        Just(IngressPath::Local),
        Just(IngressPath::Internal),
    ]
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
        Just(RejectReason::SignerMismatch {
            claimed: "peer-b".to_owned(),
            bound_to: "peer-a".to_owned(),
        }),
        Just(RejectReason::NotAuthorized {
            scope: "scope-x".to_owned(),
        }),
    ]
}

fn build_chain(reasons: &[RejectReason], base_time: u64) -> Vec<RejectionEvent> {
    let mut prev = GENESIS;
    let mut out = Vec::with_capacity(reasons.len());
    for (idx, reason) in reasons.iter().enumerate() {
        let ev = RejectionEvent {
            sequence: idx as u64,
            observed_at: base_time + (idx as u64),
            path: IngressPath::Remote,
            reason: reason.clone(),
            claimed_signer: format!("signer-{idx}"),
            verifying_key: [idx as u8; 32],
            key_status: KeyStatus::Unbound,
            signed: false,
            scope: "world.sync".to_owned(),
            event_id: [idx as u8; 32],
            claimed_issued_at: base_time,
            declared_digest: [0x11; 32],
            presented_digest: [0x22; 32],
            policy_digest: [0x33; 32],
            prev,
            visibility: Visibility::LocalOnly,
        };
        prev = ev.digest();
        out.push(ev);
    }
    out
}

proptest! {
    #[test]
    fn reason_class_always_maps_into_reason_classes(
        reason in arb_reject_reason(),
        _path in arb_ingress_path()
    ) {
        let class = reason_class(&reason);
        prop_assert!(REASON_CLASSES.contains(&class));
    }

    #[test]
    fn verify_chain_accepts_valid_chain_and_detects_sequence_or_link_breaks(
        reasons in prop::collection::vec(arb_reject_reason(), 1..12),
        base_time in 1u64..100_000,
        tamper_idx_raw in 0usize..12
    ) {
        let chain = build_chain(&reasons, base_time);
        prop_assert_eq!(verify_chain(&chain), Ok(()));

        // Deterministic digest and record bytes.
        for ev in &chain {
            prop_assert_eq!(ev.digest(), ev.digest());
            prop_assert_eq!(ev.record_bytes(), ev.record_bytes());
            prop_assert_eq!(ev.class(), reason_class(&ev.reason));
        }

        let tamper_idx = tamper_idx_raw % chain.len();

        // Breaking sequence number at tamper_idx yields ChainError::Sequence(tamper_idx).
        let mut bad_seq = chain.clone();
        bad_seq[tamper_idx].sequence = bad_seq[tamper_idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(tamper_idx)));

        // Breaking prev link at tamper_idx yields ChainError::Link(tamper_idx).
        let mut bad_link = chain.clone();
        bad_link[tamper_idx].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(tamper_idx)));

        // Mutating payload of a non-final event breaks the next event's link.
        if chain.len() >= 2 {
            let mut mutated = chain;
            mutated[0].claimed_signer.push('!');
            prop_assert_eq!(verify_chain(&mutated), Err(ChainError::Link(1)));
        }
    }

    #[test]
    fn policy_digest_is_order_invariant_across_signers(
        signer_specs in prop::collection::vec(
            ("[a-z0-9_-]{1,12}", prop::array::uniform32(any::<u8>()), "[a-z0-9._-]{1,12}"),
            0..8
        ),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..1_000
    ) {
        let signers: Vec<SignerAuthorization> = signer_specs
            .into_iter()
            .map(|(identity, key, scope)| SignerAuthorization {
                identity,
                verifying_key: key,
                scopes: std::collections::BTreeSet::from([scope]),
            })
            .collect();
        let mut reversed = signers.clone();
        reversed.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let d1 = policy_digest(&signers, freshness);
        let d2 = policy_digest(&reversed, freshness);
        prop_assert_eq!(d1, d2);
    }
}
