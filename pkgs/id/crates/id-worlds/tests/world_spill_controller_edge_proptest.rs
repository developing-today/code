//! Edge property-based tests for `id_worlds::world::spill_controller`.

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator, SpillController,
    SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

proptest! {
    #[test]
    fn signed_proof_authenticates_exact_triple_via_controller(
        seed in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        let controller = SpillController::new(&auth);
        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);

        prop_assert_eq!(proof.len(), 64);

        let result = controller.authenticate(holder.clone(), epoch, replayed_position, &proof);
        prop_assert!(result.is_ok());
        if let Ok(cursor) = result {
            prop_assert_eq!(cursor.holder(), holder.as_str());
            prop_assert_eq!(cursor.epoch(), epoch);
            prop_assert_eq!(cursor.replayed_position(), replayed_position);
        }
    }

    #[test]
    fn signed_proof_rejects_mutated_holder_epoch_position_or_signature(
        seed in any::<[u8; 32]>(),
        holder_a in holder_strategy(),
        holder_b in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        flip_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        prop_assume!(holder_a != holder_b);

        let key = SigningKey::from_bytes(&seed);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(holder_a.clone(), key.verifying_key())
            .with_pinned(holder_b.clone(), key.verifying_key());
        let controller = SpillController::new(&auth);
        let proof = sign_cursor_proof(&key, &holder_a, epoch, replayed_position);

        let wrong_epoch = epoch.wrapping_add(1);
        let res_epoch = controller.authenticate(holder_a.clone(), wrong_epoch, replayed_position, &proof);
        prop_assert_eq!(
            res_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder_a.clone(),
                epoch: wrong_epoch,
                replayed_position,
            })
        );

        let wrong_pos = replayed_position.wrapping_add(1);
        let res_pos = controller.authenticate(holder_a.clone(), epoch, wrong_pos, &proof);
        prop_assert_eq!(
            res_pos,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder_a.clone(),
                epoch,
                replayed_position: wrong_pos,
            })
        );

        let res_holder = controller.authenticate(holder_b.clone(), epoch, replayed_position, &proof);
        prop_assert_eq!(
            res_holder,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder_b,
                epoch,
                replayed_position,
            })
        );

        let mut tampered = proof;
        if let Some(byte) = tampered.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        let res_tampered =
            AuthenticatedReplayCursor::authenticate(&auth, holder_a.clone(), epoch, replayed_position, &tampered);
        prop_assert_eq!(
            res_tampered,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder_a,
                epoch,
                replayed_position,
            })
        );
    }

    #[test]
    fn signed_authenticator_pin_unpin_and_stranger_key_refusal(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);
        prop_assert!(!auth.is_pinned(&holder));

        auth.pin(holder.clone(), key_a.verifying_key());
        prop_assert!(!auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(auth.is_pinned(&holder));

        let stranger_proof = sign_cursor_proof(&key_b, &holder, epoch, replayed_position);
        let stranger_res =
            AuthenticatedReplayCursor::authenticate(&auth, holder.clone(), epoch, replayed_position, &stranger_proof);
        prop_assert!(stranger_res.is_err());

        let valid_proof = sign_cursor_proof(&key_a, &holder, epoch, replayed_position);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, holder.clone(), epoch, replayed_position, &valid_proof)
                .is_ok()
        );

        let removed = auth.unpin(&holder);
        prop_assert_eq!(removed, Some(key_a.verifying_key()));
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);
        prop_assert!(!auth.is_pinned(&holder));
        prop_assert!(auth.unpin(&holder).is_none());

        let after_unpin =
            AuthenticatedReplayCursor::authenticate(&auth, holder, epoch, replayed_position, &valid_proof);
        prop_assert!(after_unpin.is_err());
    }

    #[test]
    fn refusal_classifiers_and_domain_constant_are_mutually_exclusive(
        holder in holder_strategy(),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        reason in "[a-zA-Z0-9 _:-]{0,32}",
    ) {
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());
        prop_assert!(SPILL_CURSOR_DOMAIN.is_ascii());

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

        let authority = SpillDispatchRefusal::Authority(reason);
        prop_assert_eq!(authority.kind(), "authority");
        prop_assert!(!authority.is_unauthenticated());
        prop_assert!(!authority.is_residency());
        prop_assert!(authority.is_authority());
    }
}
