//! Property-based tests for `id_worlds::world::spill_controller`.

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, CursorAuthenticator, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator,
    SpillController, SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,31}"
}

proptest! {
    #[test]
    fn valid_signed_cursor_proof_authenticates_exact_triple_and_binds_all_fields(
        seed in any::<[u8; 32]>(),
        holder in holder_strategy(),
        other_holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());

        let key = SigningKey::from_bytes(&seed);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        let ctrl = SpillController::new(&auth);

        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(!auth.is_empty());

        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert_eq!(proof.len(), 64);

        let cursor = ctrl
            .authenticate(holder.clone(), epoch, replayed_position, &proof)
            .map_err(|e| TestCaseError::fail(format!("unexpected refusal: {e:?}")))?;
        prop_assert_eq!(cursor.holder(), holder.as_str());
        prop_assert_eq!(cursor.epoch(), epoch);
        prop_assert_eq!(cursor.replayed_position(), replayed_position);

        // Mutating epoch invalidates the proof.
        let alt_epoch = epoch.wrapping_add(1);
        let err_epoch = ctrl.authenticate(holder.clone(), alt_epoch, replayed_position, &proof);
        prop_assert!(matches!(
            err_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { epoch: e, .. }) if e == alt_epoch
        ), "expected SpillDispatchRefusal::UnauthenticatedCursor");

        // Mutating replayed_position invalidates the proof.
        let alt_pos = replayed_position.wrapping_add(1);
        let err_pos = ctrl.authenticate(holder.clone(), epoch, alt_pos, &proof);
        prop_assert!(matches!(
            err_pos,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { replayed_position: p, .. }) if p == alt_pos
        ), "expected SpillDispatchRefusal::UnauthenticatedCursor");

        // Presenting proof under a different holder is refused.
        if other_holder != holder {
            let err_holder = ctrl.authenticate(other_holder, epoch, replayed_position, &proof);
            prop_assert!(matches!(
                err_holder,
                Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
            ), "expected SpillDispatchRefusal::UnauthenticatedCursor");
        }
    }

    #[test]
    fn tampered_proof_or_wrong_signer_is_always_refused(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        flip_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=255_u8,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key_a.verifying_key());

        let mut proof = sign_cursor_proof(&key_a, &holder, epoch, replayed_position);
        if let Some(byte) = proof.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        let tampered = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position,
            &proof,
        );
        prop_assert!(matches!(
            tampered,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected SpillDispatchRefusal::UnauthenticatedCursor");

        if key_a.verifying_key() != key_b.verifying_key() {
            let wrong_key_proof = sign_cursor_proof(&key_b, &holder, epoch, replayed_position);
            let wrong = AuthenticatedReplayCursor::authenticate(
                &auth,
                holder,
                epoch,
                replayed_position,
                &wrong_key_proof,
            );
            prop_assert!(matches!(
                wrong,
                Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
            ), "expected SpillDispatchRefusal::UnauthenticatedCursor");
        }
    }

    #[test]
    fn arbitrary_proof_bytes_never_panic_and_empty_authenticator_refuses_all(
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        raw_proof in proptest::collection::vec(any::<u8>(), 0..96),
    ) {
        let empty = SignedCursorAuthenticator::new();
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.pinned_count(), 0);
        prop_assert!(!empty.authenticate_cursor(&holder, epoch, replayed_position, &raw_proof));

        let res = AuthenticatedReplayCursor::authenticate(
            &empty,
            holder,
            epoch,
            replayed_position,
            &raw_proof,
        );
        if let Err(refusal) = res {
            prop_assert_eq!(refusal.kind(), "unauthenticated_cursor");
            prop_assert!(refusal.is_unauthenticated());
            prop_assert!(!refusal.is_residency());
            prop_assert!(!refusal.is_authority());
        } else {
            return Err(TestCaseError::fail("empty authenticator must refuse all proofs"));
        }
    }

    #[test]
    fn pin_and_unpin_roster_transitions_are_consistent(
        seed in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key();
        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(!auth.is_pinned(&holder));
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &proof));

        auth.pin(holder.clone(), vk);
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &proof));

        let removed = auth.unpin(&holder);
        prop_assert_eq!(removed, Some(vk));
        prop_assert!(!auth.is_pinned(&holder));
        prop_assert!(auth.is_empty());
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &proof));
        prop_assert_eq!(auth.unpin(&holder), None);
    }

    #[test]
    fn refusal_kind_and_predicates_are_mutually_exclusive(
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        authority_msg in "[a-z0-9 _:-]{0,64}",
    ) {
        let unauth = SpillDispatchRefusal::UnauthenticatedCursor {
            holder,
            epoch,
            replayed_position,
        };
        prop_assert_eq!(unauth.kind(), "unauthenticated_cursor");
        prop_assert!(unauth.is_unauthenticated());
        prop_assert!(!unauth.is_residency());
        prop_assert!(!unauth.is_authority());

        let residency = SpillDispatchRefusal::Residency(Vec::new());
        prop_assert_eq!(residency.kind(), "residency");
        prop_assert!(!residency.is_unauthenticated());
        prop_assert!(residency.is_residency());
        prop_assert!(!residency.is_authority());

        let authority = SpillDispatchRefusal::Authority(authority_msg);
        prop_assert_eq!(authority.kind(), "authority");
        prop_assert!(!authority.is_unauthenticated());
        prop_assert!(!authority.is_residency());
        prop_assert!(authority.is_authority());
    }
}
