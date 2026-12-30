//! Property-based tests for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Covers `reason_class`/`REASON_CLASSES` exhaustiveness, `RejectionEvent`
//! hash-chain verification and tamper detection (`ChainError::Sequence` and
//! `ChainError::Link`), `policy_digest` order-invariance, and
//! `has_ambiguous_key_bindings`.

use std::collections::BTreeSet;

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, REASON_CLASSES, RejectionEvent, Visibility,
    has_ambiguous_key_bindings, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization,
};
use proptest::prelude::*;

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        Just(RejectReason::SignerMismatch {
            claimed: "alice".to_string(),
            bound_to: "bob".to_string(),
        }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        Just(RejectReason::NotAuthorized {
            scope: "fleet-1".to_string(),
        }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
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

fn make_chain(
    specs: &[(u64, IngressPath, RejectReason, u8)],
) -> Vec<RejectionEvent> {
    let mut events = Vec::with_capacity(specs.len());
    let mut prev = GENESIS;
    for (idx, (observed_at, path, reason, tag)) in specs.iter().enumerate() {
        let ev = RejectionEvent {
            sequence: idx as u64,
            observed_at: *observed_at,
            path: *path,
            reason: reason.clone(),
            claimed_signer: format!("signer-{tag}"),
            verifying_key: [*tag; 32],
            key_status: if tag % 2 == 0 {
                KeyStatus::Unbound
            } else {
                KeyStatus::BoundTo(format!("bound-{tag}"))
            },
            signed: tag % 2 == 1,
            scope: format!("scope-{tag}"),
            event_id: [tag.wrapping_add(1); 32],
            claimed_issued_at: observed_at.saturating_sub(1),
            declared_digest: [tag.wrapping_add(2); 32],
            presented_digest: [tag.wrapping_add(3); 32],
            policy_digest: [tag.wrapping_add(4); 32],
            prev,
            visibility: Visibility::LocalOnly,
        };
        prev = ev.digest();
        events.push(ev);
    }
    events
}

proptest! {
    #[test]
    fn reason_class_is_always_in_reason_classes(reason in arb_reject_reason()) {
        let class = reason_class(&reason);
        prop_assert!(REASON_CLASSES.contains(&class));
        let unique: BTreeSet<&str> = REASON_CLASSES.iter().copied().collect();
        prop_assert_eq!(unique.len(), REASON_CLASSES.len());
    }

    #[test]
    fn verify_chain_accepts_valid_and_detects_sequence_or_link_tampering(
        specs in prop::collection::vec(
            (1u64..=1_000_000u64, arb_ingress_path(), arb_reject_reason(), any::<u8>()),
            1..=8,
        ),
        tamper_selector in 0usize..100usize,
    ) {
        let events = make_chain(&specs);
        prop_assert_eq!(verify_chain(&events), Ok(()));

        let idx = tamper_selector % events.len();

        // 1. Sequence tampering at idx yields ChainError::Sequence(idx).
        let mut bad_seq = events.clone();
        bad_seq[idx].sequence = bad_seq[idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(idx)));

        // 2. Direct prev-link tampering at idx yields ChainError::Link(idx).
        let mut bad_prev = events.clone();
        bad_prev[idx].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_prev), Err(ChainError::Link(idx)));

        // 3. Payload tampering at idx breaks the next event's link when idx + 1 < len.
        if idx + 1 < events.len() {
            let mut bad_body = events;
            bad_body[idx].observed_at = bad_body[idx].observed_at.wrapping_add(1);
            prop_assert_eq!(verify_chain(&bad_body), Err(ChainError::Link(idx + 1)));
        }
    }

    #[test]
    fn policy_digest_is_order_insensitive_and_freshness_sensitive(
        tags in prop::collection::btree_set(1u8..64u8, 1..=6),
        max_age in 1u64..=10_000u64,
        max_future_skew in 0u64..=1_000u64,
    ) {
        let signers: Vec<SignerAuthorization> = tags
            .into_iter()
            .map(|t| SignerAuthorization {
                identity: format!("peer-{t:02}"),
                verifying_key: [t; 32],
                scopes: BTreeSet::from([format!("scope-{}", t % 3)]),
            })
            .collect();
        let mut reversed = signers.clone();
        reversed.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let d1 = policy_digest(&signers, freshness);
        prop_assert_eq!(d1, policy_digest(&reversed, freshness));

        let shifted = FreshnessWindow {
            max_age: max_age + 1,
            max_future_skew,
        };
        prop_assert_ne!(d1, policy_digest(&signers, shifted));
    }

    #[test]
    fn has_ambiguous_key_bindings_detects_cross_identity_reuse(
        k1 in 1u8..100u8,
        k2 in 101u8..200u8,
    ) {
        let clean = vec![
            SignerAuthorization {
                identity: "alice".to_string(),
                verifying_key: [k1; 32],
                scopes: BTreeSet::from(["s1".to_string()]),
            },
            SignerAuthorization {
                identity: "alice".to_string(),
                verifying_key: [k1; 32],
                scopes: BTreeSet::from(["s2".to_string()]),
            },
            SignerAuthorization {
                identity: "bob".to_string(),
                verifying_key: [k2; 32],
                scopes: BTreeSet::from(["s1".to_string()]),
            },
        ];
        prop_assert!(!has_ambiguous_key_bindings(&clean));

        let ambiguous = vec![
            SignerAuthorization {
                identity: "alice".to_string(),
                verifying_key: [k1; 32],
                scopes: BTreeSet::from(["s1".to_string()]),
            },
            SignerAuthorization {
                identity: "bob".to_string(),
                verifying_key: [k1; 32],
                scopes: BTreeSet::from(["s1".to_string()]),
            },
        ];
        prop_assert!(has_ambiguous_key_bindings(&ambiguous));
    }
}
