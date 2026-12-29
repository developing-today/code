//! Property-based tests for `id_worlds::world::spill_controller` roster pinning, Ed25519 cursor proofs, and refusal labels.

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SignedCursorAuthenticator, SpillController, SpillDispatchRefusal,
    sign_cursor_proof,
};
use proptest::prelude::*;

fn key_from_byte(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

proptest! {
    #[test]
    fn roster_pin_unpin_count_and_empty_invariants(
        holders in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..8),
        seed_byte in any::<u8>(),
    ) {
        let sk = key_from_byte(seed_byte);
        let vk = sk.verifying_key();
        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);

        for h in &holders {
            auth.pin(h.clone(), vk);
            prop_assert!(auth.is_pinned(h));
        }
        prop_assert_eq!(auth.pinned_count(), holders.len());
        prop_assert_eq!(auth.is_empty(), holders.is_empty());

        for h in &holders {
            prop_assert_eq!(auth.unpin(h), Some(vk));
            prop_assert!(!auth.is_pinned(h));
            prop_assert_eq!(auth.unpin(h), None);
        }
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);
    }

    #[test]
    fn signed_cursor_proof_authenticates_exact_triple_and_rejects_mutations(
        holder in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        pos in any::<u64>(),
        seed_byte in any::<u8>(),
        flip_idx in 0_usize..64,
    ) {
        let sk = key_from_byte(seed_byte);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), sk.verifying_key());
        let controller = SpillController::new(&auth);

        let proof = sign_cursor_proof(&sk, &holder, epoch, pos);
        prop_assert_eq!(proof.len(), 64);

        let ok = controller.authenticate(holder.clone(), epoch, pos, &proof);
        prop_assert!(ok.is_ok());
        if let Ok(cursor) = ok {
            prop_assert_eq!(cursor.holder(), holder.as_str());
            prop_assert_eq!(cursor.epoch(), epoch);
            prop_assert_eq!(cursor.replayed_position(), pos);
        }

        // Mutating epoch must fail.
        let wrong_epoch = epoch.wrapping_add(1);
        let err_epoch = controller.authenticate(holder.clone(), wrong_epoch, pos, &proof);
        prop_assert_eq!(
            err_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder.clone(),
                epoch: wrong_epoch,
                replayed_position: pos,
            })
        );

        // Mutating replayed_position must fail.
        let wrong_pos = pos.wrapping_add(1);
        let err_pos = controller.authenticate(holder.clone(), epoch, wrong_pos, &proof);
        prop_assert!(err_pos.is_err());

        // Flipping a bit in the signature proof must fail.
        let mut tampered = proof;
        if let Some(byte) = tampered.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        let err_tampered = controller.authenticate(holder, epoch, pos, &tampered);
        prop_assert!(err_tampered.is_err());
    }

    #[test]
    fn unpinned_or_wrong_key_holder_is_always_refused(
        holder in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        pos in any::<u64>(),
        seed_a in any::<u8>(),
        delta in 1_u8..=255_u8,
    ) {
        let seed_b = seed_a.wrapping_add(delta);
        let sk_a = key_from_byte(seed_a);
        let sk_b = key_from_byte(seed_b);
        let proof_a = sign_cursor_proof(&sk_a, &holder, epoch, pos);

        // Empty authenticator refuses everything.
        let empty = SignedCursorAuthenticator::new();
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&empty, holder.clone(), epoch, pos, &proof_a)
                .is_err()
        );

        // Pinning a different key refuses proof_a.
        let wrong_key_auth =
            SignedCursorAuthenticator::new().with_pinned(holder.clone(), sk_b.verifying_key());
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(
                &wrong_key_auth,
                holder,
                epoch,
                pos,
                &proof_a
            )
            .is_err()
        );
    }

    #[test]
    fn refusal_stage_predicates_and_kind_labels_are_mutually_exclusive(
        holder in "[a-z]{1,8}",
        epoch in any::<u64>(),
        pos in any::<u64>(),
        msg in "[a-z ]{1,16}",
    ) {
        let unauth = SpillDispatchRefusal::UnauthenticatedCursor {
            holder,
            epoch,
            replayed_position: pos,
        };
        let residency = SpillDispatchRefusal::Residency(Vec::new());
        let authority = SpillDispatchRefusal::Authority(msg);

        prop_assert_eq!(unauth.kind(), "unauthenticated_cursor");
        prop_assert!(unauth.is_unauthenticated());
        prop_assert!(!unauth.is_residency());
        prop_assert!(!unauth.is_authority());

        prop_assert_eq!(residency.kind(), "residency");
        prop_assert!(!residency.is_unauthenticated());
        prop_assert!(residency.is_residency());
        prop_assert!(!residency.is_authority());

        prop_assert_eq!(authority.kind(), "authority");
        prop_assert!(!authority.is_unauthenticated());
        prop_assert!(!authority.is_residency());
        prop_assert!(authority.is_authority());
    }
}
