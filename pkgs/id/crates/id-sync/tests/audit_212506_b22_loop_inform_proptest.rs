//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`.
//!
//! Covers `Notice::preimage` domain prefixing and field sensitivity, Ed25519
//! signing via `Notice::sign`, `Notice::recipients` origin/sender deduplication,
//! `NoticeKind::{as_str, is_loop}`, and `LoopInformer` identity and duplicate
//! rollback switch invariants.
//!
//! Refs #10230, #9106.

use ed25519_dalek::{Signature, SigningKey};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b22_loop_inform::{
    LoopInformer, NOTICE_DOMAIN, Notice, NoticeKind,
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = NoticeKind> {
    prop_oneof![
        Just(NoticeKind::DuplicateInFlight),
        any::<[u8; 32]>().prop_map(|outcome| NoticeKind::DuplicateCompleted { outcome }),
        Just(NoticeKind::Loop),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Notice::preimage` begins with `NOTICE_DOMAIN`, commits every signed
    /// field, `Notice::sign` produces a valid Ed25519 signature over it, and
    /// `Notice::recipients` deduplicates when `sender == Some(origin)`.
    #[test]
    fn prop_notice_preimage_signature_and_recipients(
        key_bytes in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        sender in proptest::option::of(any::<[u8; 32]>()),
        kind in arb_kind(),
        observed_at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let reporter = key.verifying_key().to_bytes();

        let mut notice = Notice {
            request_id: RequestId(req_bytes),
            origin,
            reporter,
            sender,
            kind,
            observed_at,
            evidence: Vec::new(),
            signature: [0_u8; 64],
        };

        let pre = notice.preimage();
        prop_assert!(pre.starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(pre.clone(), notice.preimage());

        notice.sign(&key);
        let sig = Signature::from_bytes(&notice.signature);
        prop_assert!(key.verifying_key().verify_strict(&pre, &sig).is_ok());

        // Mutating observed_at alters the preimage and invalidates the signature.
        let mut altered = notice.clone();
        altered.observed_at = observed_at.wrapping_add(1);
        prop_assert_ne!(altered.preimage(), pre);
        prop_assert!(key.verifying_key().verify_strict(&altered.preimage(), &sig).is_err());

        // Recipients always start with origin and append sender iff distinct.
        let recipients = notice.recipients();
        prop_assert_eq!(recipients.first().copied(), Some(origin));
        match sender {
            Some(s) if s != origin => prop_assert_eq!(recipients, vec![origin, s]),
            _ => prop_assert_eq!(recipients, vec![origin]),
        }

        // NoticeKind label and loop flag stay consistent.
        match kind {
            NoticeKind::DuplicateInFlight => {
                prop_assert_eq!(kind.as_str(), "duplicate_in_flight");
                prop_assert!(!kind.is_loop());
            }
            NoticeKind::DuplicateCompleted { .. } => {
                prop_assert_eq!(kind.as_str(), "duplicate_completed");
                prop_assert!(!kind.is_loop());
            }
            NoticeKind::Loop => {
                prop_assert_eq!(kind.as_str(), "loop");
                prop_assert!(kind.is_loop());
            }
        }
    }

    /// `LoopInformer` derives its peer identity from its signing key and
    /// defaults to duplicate notices enabled until toggled via rollback switch.
    #[test]
    fn prop_loop_informer_identity_and_rollback_switch(
        key_bytes in any::<[u8; 32]>(),
        capacity in 1_usize..64_usize,
        grace in 0_u64..300_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let expected_peer = key.verifying_key().to_bytes();

        let mut informer = LoopInformer::new(key, capacity, grace);
        prop_assert_eq!(informer.peer(), expected_peer);
        prop_assert!(informer.inform_duplicates());

        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        informer.set_inform_duplicates(true);
        prop_assert!(informer.inform_duplicates());
    }
}
