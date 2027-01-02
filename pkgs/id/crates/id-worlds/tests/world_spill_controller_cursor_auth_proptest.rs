//! Property-based tests for [`id_worlds::world::spill_controller`]
//! (audited in Wave 97, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SignedCursorAuthenticator, SpillController, SpillDispatchRefusal,
    sign_cursor_proof,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

proptest! {
    #[test]
    fn valid_ed25519_proof_authenticates_exact_triple_and_rejects_any_mutation(
        holder in holder_strategy(),
        other_holder in holder_strategy(),
        key_byte in 1_u8..=250_u8,
        epoch in any::<u64>(),
        pos in any::<u64>(),
        flip_idx in 0_usize..64_usize,
    ) {
        prop_assume!(holder != other_holder);
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let auth = SignedCursorAuthenticator::new().with_pinned(&holder, key.verifying_key());
        let controller = SpillController::new(&auth);

        let proof = sign_cursor_proof(&key, &holder, epoch, pos);
        prop_assert_eq!(proof.len(), 64);

        let Ok(cursor) = controller.authenticate(&holder, epoch, pos, &proof) else {
            return Err(TestCaseError::fail("valid cursor proof failed authentication"));
        };
        prop_assert_eq!(cursor.holder(), holder.as_str());
        prop_assert_eq!(cursor.epoch(), epoch);
        prop_assert_eq!(cursor.replayed_position(), pos);

        // Mutating epoch must refuse.
        let wrong_epoch = epoch.wrapping_add(1);
        let err_epoch = controller.authenticate(&holder, wrong_epoch, pos, &proof);
        let epoch_refused = matches!(
            err_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: ref h,
                epoch: e,
                replayed_position: p,
            }) if h == &holder && e == wrong_epoch && p == pos
        );
        prop_assert!(epoch_refused);

        // Mutating replayed_position must refuse.
        let wrong_pos = pos.wrapping_add(1);
        let err_pos = controller.authenticate(&holder, epoch, wrong_pos, &proof);
        let pos_refused = matches!(
            err_pos,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        );
        prop_assert!(pos_refused);

        // Presenting proof under a different holder must refuse.
        let err_holder = controller.authenticate(&other_holder, epoch, pos, &proof);
        let holder_refused = matches!(
            err_holder,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        );
        prop_assert!(holder_refused);

        // Flipping any bit of the 64-byte signature must refuse.
        let mut tampered = proof;
        tampered[flip_idx] ^= 0x01;
        let err_sig = AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &tampered);
        let sig_refused = matches!(
            err_sig,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        );
        prop_assert!(sig_refused);
    }

    #[test]
    fn unpin_revokes_future_authentications_and_wrong_key_always_refuses(
        holder in holder_strategy(),
        key_a_byte in 1_u8..=120_u8,
        key_b_byte in 121_u8..=250_u8,
        epoch in any::<u64>(),
        pos in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&[key_a_byte; 32]);
        let key_b = SigningKey::from_bytes(&[key_b_byte; 32]);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);
        prop_assert!(!auth.is_pinned(&holder));

        auth.pin(&holder, key_a.verifying_key());
        prop_assert!(!auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(auth.is_pinned(&holder));

        let proof_a = sign_cursor_proof(&key_a, &holder, epoch, pos);
        let proof_b = sign_cursor_proof(&key_b, &holder, epoch, pos);

        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &proof_a).is_ok());
        let wrong_key_err = AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &proof_b);
        if let Err(refusal) = wrong_key_err {
            prop_assert!(refusal.is_unauthenticated());
            prop_assert!(!refusal.is_residency());
            prop_assert!(!refusal.is_authority());
            prop_assert!(!refusal.kind().is_empty());
        } else {
            return Err(TestCaseError::fail("wrong signing key unexpectedly authenticated"));
        }

        let removed = auth.unpin(&holder);
        prop_assert_eq!(removed, Some(key_a.verifying_key()));
        prop_assert!(auth.is_empty());
        prop_assert!(!auth.is_pinned(&holder));
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &proof_a).is_err());
    }
}
