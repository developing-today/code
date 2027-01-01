//! Property-based invariant tests for `world::spill_controller` (#20785).
//!
//! Exercises Ed25519 cursor-proof signing, domain binding, non-transferability
//! across holder/epoch/position/key mutations, malformed proof rejection, and
//! `SignedCursorAuthenticator` roster pin/unpin invariants.

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, CursorAuthenticator, SPILL_CURSOR_DOMAIN,
    SignedCursorAuthenticator, SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_map(String::from)
}

proptest! {
    #[test]
    fn signed_cursor_roundtrip_and_domain_binding(
        seed in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());
        prop_assert_eq!(SPILL_CURSOR_DOMAIN.last(), Some(&0_u8));

        let key = SigningKey::from_bytes(&seed);
        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert_eq!(proof.len(), 64);

        let auth = SignedCursorAuthenticator::new().with_pinned(&holder, key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(!auth.is_empty());
        prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &proof));

        let verified = AuthenticatedReplayCursor::authenticate(
            &auth,
            &holder,
            epoch,
            replayed_position,
            &proof,
        );
        match verified {
            Ok(cursor) => {
                prop_assert_eq!(cursor.holder(), holder.as_str());
                prop_assert_eq!(cursor.epoch(), epoch);
                prop_assert_eq!(cursor.replayed_position(), replayed_position);
            }
            Err(err) => prop_assert!(false, "expected valid cursor authentication, got {err:?}"),
        }
    }

    #[test]
    fn cursor_proof_non_transferable_across_mutations(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        flip_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let proof = sign_cursor_proof(&key_a, &holder, epoch, replayed_position);

        let other_holder = format!("{holder}-alt");
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(&holder, key_a.verifying_key())
            .with_pinned(&other_holder, key_a.verifying_key());

        let wrong_holder = AuthenticatedReplayCursor::authenticate(
            &auth,
            &other_holder,
            epoch,
            replayed_position,
            &proof,
        );
        prop_assert_eq!(
            wrong_holder,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: other_holder,
                epoch,
                replayed_position,
            })
        );

        let next_epoch = epoch.wrapping_add(1);
        let wrong_epoch = AuthenticatedReplayCursor::authenticate(
            &auth,
            &holder,
            next_epoch,
            replayed_position,
            &proof,
        );
        match wrong_epoch {
            Err(ref refusal) => {
                prop_assert!(refusal.is_unauthenticated());
                prop_assert!(!refusal.is_residency());
                prop_assert!(!refusal.is_authority());
                prop_assert_eq!(refusal.kind(), "unauthenticated_cursor");
            }
            Ok(cursor) => prop_assert!(false, "wrong epoch must fail, got {cursor:?}"),
        }

        let next_pos = replayed_position.wrapping_add(1);
        let wrong_pos = AuthenticatedReplayCursor::authenticate(
            &auth,
            &holder,
            epoch,
            next_pos,
            &proof,
        );
        prop_assert!(wrong_pos.is_err());

        let mut tampered = proof.clone();
        if let Some(byte) = tampered.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &tampered));

        if key_a.verifying_key() != key_b.verifying_key() {
            let wrong_key_proof = sign_cursor_proof(&key_b, &holder, epoch, replayed_position);
            prop_assert!(!auth.authenticate_cursor(
                &holder,
                epoch,
                replayed_position,
                &wrong_key_proof,
            ));
        }
    }

    #[test]
    fn authenticator_pin_unpin_and_malformed_proof_rejection(
        seed in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        bad_proof in prop::collection::vec(any::<u8>(), 0..128)
            .prop_filter("non-64-byte proof", |v| v.len() != 64),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let valid_proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);
        prop_assert!(!auth.is_pinned(&holder));
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &valid_proof));

        auth.pin(&holder, key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &bad_proof));

        let removed = auth.unpin(&holder);
        prop_assert_eq!(removed, Some(key.verifying_key()));
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.unpin(&holder), None);
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &valid_proof));
    }
}
